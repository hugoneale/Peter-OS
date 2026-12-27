//! The screen for changing a picture. A few plain tools are there at first, and
//! "More tools" has the rest. Everything can be undone, everything can be done
//! without a mouse, and the original always stays as it was.

use crate::{
    app::App,
    paper::{away, ready},
    theme::Look,
    widgets,
};
use companion_picture::{self as picture, Advice, Brush, Changes, Deep, Glow, How, LOOKS, Lamp, Line, MOST_LAMPS, MOST_TILT, Mark, Size, Sort, Spot, WHOLE};
use eframe::egui::{
    self, Color32, ColorImage, Context, CursorIcon, Id, Key, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo,
    containers::scroll_area::{DragScroll, ScrollSource},
    pos2, vec2,
};
use image::RgbaImage;
use std::{path::PathBuf, sync::Arc, sync::mpsc::Receiver};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Quick,
    Turn,
    Cut,
    Words,
    Light,
    Colour,
    Looks,
    Lamp,
    Mend,
    Behind,
    Draw,
    Size,
}

impl Tool {
    pub const PLAIN: [Self; 4] = [Self::Quick, Self::Turn, Self::Cut, Self::Words];
    pub const MORE: [Self; 8] = [Self::Light, Self::Colour, Self::Looks, Self::Lamp, Self::Mend, Self::Behind, Self::Draw, Self::Size];

    fn name(self) -> &'static str {
        match self {
            Self::Quick => "Easy",
            Self::Turn => "Turn",
            Self::Cut => "Cut",
            Self::Words => "Words",
            Self::Light => "Light",
            Self::Colour => "Colour",
            Self::Looks => "Looks",
            Self::Lamp => "Lamps",
            Self::Mend => "Mend",
            Self::Behind => "Background",
            Self::Draw => "Draw",
            Self::Size => "Size",
        }
    }
}

/// Large enough to see well, and small enough to change at once.
const SHOWN: u32 = 1100;

/// Width for each part of the height.
const SHAPES: [(&str, f32); 7] = [("Any shape", 0.0), ("As it is", -1.0), ("Square", 1.0), ("6 by 4", 1.5), ("7 by 5", 1.4), ("10 by 8", 1.25), ("Television", 16.0 / 9.0)];
const INKS: [(&str, [u8; 3]); 6] = [("Red", [214, 30, 38]), ("Yellow", [255, 214, 0]), ("Green", [20, 140, 60]), ("Blue", [25, 90, 210]), ("Black", [15, 15, 15]), ("White", [255, 255, 255])];
const MARKS: [(&str, Mark); 7] = [("Pen", Mark::Pen), ("Highlighter", Mark::Marker), ("Line", Mark::Straight), ("Arrow", Mark::Arrow), ("Two-way arrow", Mark::Arrows), ("Ring", Mark::Ring), ("Box", Mark::Box)];
const WIDTHS: [(&str, f32); 3] = [("Thin", 0.006), ("Medium", 0.014), ("Thick", 0.03)];
const BRUSHES: [(&str, f32); 3] = [("Small", 0.04), ("Medium", 0.09), ("Large", 0.18)];

type Deeper = Option<(Deep, Arc<RgbaImage>)>;

pub struct Touch {
    pub path: PathBuf,
    name: String,
    loading: Option<Receiver<Option<(RgbaImage, Advice, Option<i16>, Option<(u32, u32)>)>>>,
    /// A smaller copy of the picture as it was taken.
    pub small: Option<Arc<RgbaImage>>,
    /// How large the real one is, the right way up.
    real: (u32, u32),
    advice: Advice,
    /// How far to tilt it to make it level.
    level: Option<i16>,
    failed: bool,
    pub changes: Changes,
    /// Earlier versions, for Undo, and those that were undone.
    before: Vec<Changes>,
    after: Vec<Changes>,
    /// The control that is being moved, whose small steps are undone as one.
    moving: Option<String>,
    pub tool: Tool,
    pub more: bool,
    /// Choosing among all the tools, where they do not fit beside the picture.
    picking: bool,
    drawing: Option<Receiver<(Changes, ColorImage, Deeper)>>,
    /// What is on the screen, and what it was made with.
    drawn: Option<(Changes, TextureHandle)>,
    /// The slow part, kept while the rest changes.
    deep: Deeper,
    /// The picture as it was, for looking back.
    first: Option<TextureHandle>,
    comparing: bool,
    /// A small picture of every look.
    sampling: Option<Receiver<(Changes, Vec<ColorImage>)>>,
    samples: Option<(Changes, Vec<TextureHandle>)>,
    /// The part being chosen while cutting, its shape, and whether that stands up.
    pub frame: [f32; 4],
    shape: usize,
    upright: bool,
    zoom: f32,
    /// Where the keyboard's cross is, from 0 to 1 across what is seen.
    cross: Spot,
    /// What a brush has gone over so far, across what is seen.
    stroke: Vec<Spot>,
    lamp: usize,
    mending: Mending,
    /// Brushing over the front, or over what is behind it.
    brushing: Option<bool>,
    brush: usize,
    mark: Mark,
    ink: usize,
    width: usize,
    /// Pressing on a line takes it away.
    unmark: bool,
    saving: Option<Receiver<Option<PathBuf>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mending {
    Gone,
    Eyes,
}

/// What the pointer does on the picture.
#[derive(Clone, Copy, PartialEq)]
enum Aim {
    Nothing,
    Press,
    /// Follows the pointer, and the brush is this wide.
    Brush(f32),
    /// From one place to another.
    Drag,
}

impl Touch {
    /// While cutting, the whole picture is shown with a frame on it.
    fn wanted(&self) -> Changes {
        let mut changes = self.changes.clone();
        if self.tool == Tool::Cut {
            changes.keep = WHOLE;
            changes.words.clear();
        }
        changes
    }

    fn change(&mut self, change: impl FnOnce(&mut Changes)) {
        self.moving = None;
        let old = self.changes.clone();
        change(&mut self.changes);
        if old != self.changes {
            self.before.push(old);
            self.after.clear();
        }
    }

    /// Small steps of the same control, which one Undo takes back.
    fn move_on(&mut self, what: &str, change: impl FnOnce(&mut Changes)) {
        if self.moving.as_deref() == Some(what) {
            change(&mut self.changes);
        } else {
            let before = self.before.len();
            self.change(change);
            if self.before.len() > before {
                self.moving = Some(what.to_owned());
            }
        }
    }

    /// Whether what is on the screen is what was asked for.
    #[cfg(test)]
    pub fn is_shown(&self) -> bool {
        self.drawn.as_ref().is_some_and(|(changes, _)| *changes == self.wanted()) && (self.tool != Tool::Looks || self.samples.is_some())
    }

    fn look_back(&mut self, on: bool) {
        let (from, to) = if on { (&mut self.after, &mut self.before) } else { (&mut self.before, &mut self.after) };
        if let Some(other) = from.pop() {
            to.push(std::mem::replace(&mut self.changes, other));
        }
        self.moving = None;
        self.frame = self.changes.keep;
        self.lamp = self.lamp.min(self.changes.lamps.len().saturating_sub(1));
    }

    fn aim(&self) -> Aim {
        match self.tool {
            Tool::Lamp if !self.changes.lamps.is_empty() => Aim::Press,
            Tool::Mend if self.mending == Mending::Eyes => Aim::Press,
            Tool::Mend => Aim::Brush(BRUSHES[self.brush].1),
            Tool::Behind if self.brushing.is_some() && self.changes.deep.behind.how != How::Leave => Aim::Brush(BRUSHES[self.brush].1),
            Tool::Draw if self.unmark => Aim::Press,
            Tool::Draw if matches!(self.mark, Mark::Pen | Mark::Marker) => Aim::Brush(self.line_width()),
            Tool::Draw => Aim::Drag,
            _ => Aim::Nothing,
        }
    }

    fn line_width(&self) -> f32 {
        WIDTHS[self.width].1 * if self.mark == Mark::Marker { 3.0 } else { 1.0 }
    }

    /// The shape of the frame, as a part of the width for each part of the height.
    fn frame_shape(&self) -> Option<f32> {
        let (w, h) = self.changes.turned(self.real.0 as f32, self.real.1 as f32);
        let wanted = SHAPES[self.shape].1;
        if wanted == 0.0 || h == 0.0 {
            return None;
        }
        let wanted = if wanted < 0.0 { w / h } else if self.upright { 1.0 / wanted } else { wanted };
        Some(wanted * h / w)
    }

    fn choose_shape(&mut self) {
        if let Some(shape) = self.frame_shape() {
            self.frame = picture::shaped(self.frame, shape);
        }
    }

    /// Something was pressed, brushed or drawn on the picture.
    fn put(&mut self, seen: &[Spot], said: &mut Option<String>) {
        let (Some(small), Some(last)) = (self.small.clone(), seen.last().copied()) else { return };
        let there: Vec<Spot> = seen.iter().map(|(x, y)| self.changes.pressed(*x, *y, &small)).collect();
        let spot = there[there.len() - 1];
        let brush = Brush { spots: there.clone(), width: BRUSHES[self.brush].1 };
        let where_ = place_words(last);
        *said = Some(match self.tool {
            Tool::Lamp => {
                let lamp = self.lamp;
                self.change(|changes| {
                    if let Some(lamp) = changes.lamps.get_mut(lamp) {
                        lamp.at = spot;
                    }
                });
                format!("The lamp is {where_}.")
            }
            Tool::Mend if self.mending == Mending::Eyes => {
                self.change(|changes| changes.deep.eyes.push(spot));
                format!("I have mended the red {where_}. Press Undo if it is the wrong place.")
            }
            Tool::Mend => {
                self.change(|changes| changes.deep.gone.push(brush));
                format!("Rubbed out, {where_}. Press Undo if you would like it back.")
            }
            Tool::Behind => {
                let front = self.brushing == Some(true);
                self.change(|changes| if front { changes.deep.behind.front.push(brush) } else { changes.deep.behind.back.push(brush) });
                format!("{}, {where_}.", if front { "That is in front now" } else { "That is background now" })
            }
            Tool::Draw if self.unmark => {
                let shape = small.width() as f32 / small.height() as f32;
                match self.changes.lines.iter().rposition(|line| line.is_at(spot, shape)) {
                    Some(at) => {
                        self.change(|changes| {
                            changes.lines.remove(at);
                        });
                        "I have taken that line away.".into()
                    }
                    None => format!("There is no line {where_}."),
                }
            }
            Tool::Draw => {
                let name = MARKS.iter().find(|(_, mark)| *mark == self.mark).map_or("Line", |(name, _)| name);
                let line = Line { mark: self.mark, colour: INKS[self.ink].1, width: self.line_width(), spots: there };
                self.change(|changes| changes.lines.push(line));
                format!("{name} drawn, {where_}.")
            }
            _ => return,
        });
    }
}

/// Where something is, for anybody who can't see it.
fn place_words((x, y): Spot) -> String {
    let across = match x {
        x if x < 0.2 => "far left",
        x if x < 0.4 => "left",
        x if x <= 0.6 => "middle",
        x if x <= 0.8 => "right",
        _ => "far right",
    };
    match y {
        y if y < 0.2 => format!("at the top, {across}"),
        y if y < 0.4 => format!("above the middle, {across}"),
        y if y <= 0.6 => if across == "middle" { "in the middle".into() } else { format!("half way down, {across}") },
        y if y <= 0.8 => format!("below the middle, {across}"),
        _ => format!("at the bottom, {across}"),
    }
}

/// One change that everybody can use, however little they know.
fn how_it_looks(advice: Advice, level: bool) -> String {
    let light = match advice {
        Advice::Dark => "This picture is rather dark.",
        Advice::Bright => "This picture is rather pale.",
        Advice::Flat => "This picture is a little dull.",
        Advice::Fine => "The light in this picture is good.",
    };
    format!("{light}{}", if level { " It slopes a little." } else { "" })
}

impl App {
    pub fn touch_up(&mut self, path: PathBuf, ctx: &Context) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let from = path.clone();
        let open = move || {
            let small = picture::read(&from, SHOWN)?;
            let (advice, level) = (picture::advice(&small), picture::level(&small).filter(|tilt| tilt.abs() >= 8));
            let real = picture::facts(&from).map(|facts| (facts.wide, facts.high));
            Some((small, advice, level, real))
        };
        self.touch = Some(Touch {
            path,
            name,
            loading: Some(away(move || std::panic::catch_unwind(open).ok().flatten(), ctx)),
            small: None,
            real: (0, 0),
            advice: Advice::Fine,
            level: None,
            failed: false,
            changes: Changes::default(),
            before: Vec::new(),
            after: Vec::new(),
            moving: None,
            tool: Tool::Quick,
            more: false,
            picking: false,
            drawing: None,
            drawn: None,
            deep: None,
            first: None,
            comparing: false,
            sampling: None,
            samples: None,
            frame: WHOLE,
            shape: 0,
            upright: false,
            zoom: 1.0,
            cross: (0.5, 0.5),
            stroke: Vec::new(),
            lamp: 0,
            mending: Mending::Gone,
            brushing: None,
            brush: 1,
            mark: Mark::Pen,
            ink: 0,
            width: 1,
            unmark: false,
            saving: None,
        });
        self.say("Try anything you like. Your own picture stays as it is, and the new one is saved beside it.");
    }

    fn touch_work(&mut self, ctx: &Context) {
        let Some(touch) = &mut self.touch else { return };
        if let Some(opened) = ready(&mut touch.loading) {
            touch.failed = opened.is_none();
            if let Some((small, advice, level, real)) = opened {
                touch.real = real.unwrap_or(small.dimensions());
                touch.upright = small.height() > small.width();
                (touch.advice, touch.level) = (advice, level);
                let size = [small.width() as usize, small.height() as usize];
                touch.first = Some(ctx.load_texture("first picture", ColorImage::from_rgba_unmultiplied(size, &small), TextureOptions::LINEAR));
                touch.small = Some(Arc::new(small));
            }
        }
        if let Some((changes, image, deep)) = ready(&mut touch.drawing) {
            touch.drawn = Some((changes, ctx.load_texture("changed picture", image, TextureOptions::LINEAR)));
            touch.deep = deep;
        }
        let Some(small) = touch.small.clone() else { return };
        let wanted = touch.wanted();
        if touch.drawing.is_none() && touch.drawn.as_ref().is_none_or(|(changes, _)| *changes != wanted) {
            let (small, deep) = (small.clone(), touch.deep.clone());
            touch.drawing = Some(away(
                move || {
                    let deep = deep.filter(|(made, _)| *made == wanted.deep).or_else(|| Some((wanted.deep.clone(), Arc::new(wanted.deep.apply(&small, &small)?))));
                    let done = wanted.finish(deep.as_ref().map_or(&small, |(_, base)| base));
                    let size = [done.width() as usize, done.height() as usize];
                    (wanted, ColorImage::from_rgba_unmultiplied(size, &done), deep)
                },
                ctx,
            ));
        }
        if let Some((changes, images)) = ready(&mut touch.sampling) {
            let textures = images.into_iter().map(|image| ctx.load_texture("a look", image, TextureOptions::LINEAR)).collect();
            touch.samples = Some((changes, textures));
        }
        if touch.tool == Tool::Looks && touch.sampling.is_none() {
            let plain = Changes { look: 0, look_much: 100, deep: Deep::default(), words: String::new(), lines: Vec::new(), ..touch.changes.clone() };
            if touch.samples.as_ref().is_none_or(|(changes, _)| *changes != plain) {
                touch.sampling = Some(away(
                    move || {
                        let (w, h) = small.dimensions();
                        let by = 180.0 / w.max(h) as f32;
                        let tiny = image::imageops::thumbnail(&*small, ((w as f32 * by) as u32).max(1), ((h as f32 * by) as u32).max(1));
                        let images = (0..LOOKS.len())
                            .map(|look| {
                                let done = Changes { look, ..plain.clone() }.finish(&tiny);
                                ColorImage::from_rgba_unmultiplied([done.width() as usize, done.height() as usize], &done)
                            })
                            .collect();
                        (plain, images)
                    },
                    ctx,
                ));
            }
        }
        if let Some(saved) = ready(&mut touch.saving) {
            let Some(path) = saved else {
                return self.say("I could not save the new picture. The disk may be full, or this folder can't be written to.");
            };
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            self.touch = None;
            self.look_for_files(ctx);
            self.say(format!("Saved as “{name}”, beside the first one."));
        }
    }

    /// Returns whether a picture is being changed, and so is on the screen.
    pub fn touch_page(&mut self, ui: &mut Ui) -> bool {
        let look = self.look;
        let ctx = ui.ctx().clone();
        self.touch_work(&ctx);
        let Some(touch) = &mut self.touch else { return false };
        let mut said: Option<String> = None;
        let mut leave = false;
        ui.horizontal_wrapped(|ui| {
            let busy = touch.saving.is_some();
            if widgets::small(ui, &look, if busy { "Saving…" } else { "Save the new picture" }, look.accent, look.on_accent).clicked() && !busy {
                if touch.changes == Changes::default() {
                    said = Some("Nothing has been changed yet.".into());
                } else if let Some(small) = touch.small.clone() {
                    let (from, changes) = (touch.path.clone(), touch.changes.clone());
                    touch.saving = Some(away(move || std::panic::catch_unwind(|| picture::save(&from, &changes, &small)).ok().flatten(), &ctx));
                }
            }
            let quiet = |ui: &mut Ui, on: bool, name: &str| {
                // One that can't be pressed does not start a new row by itself.
                if ui.available_size_before_wrap().x < widgets::small_width(ui, &look, false, name) {
                    ui.end_row();
                }
                ui.add_enabled_ui(on, |ui| widgets::small(ui, &look, name, look.navigation, look.on_dark)).inner.clicked()
            };
            if quiet(ui, !touch.before.is_empty(), "Undo") {
                touch.look_back(false);
                said = Some("I have taken that back.".into());
            }
            if !touch.after.is_empty() && quiet(ui, true, "Redo") {
                touch.look_back(true);
                said = Some("I have put that back in.".into());
            }
            if quiet(ui, touch.changes != Changes::default(), "Start again") {
                touch.change(|changes| *changes = Changes::default());
                touch.frame = WHOLE;
                said = Some("This is your picture as it was. Press Undo to have your changes back.".into());
            }
            if quiet(ui, touch.changes != Changes::default(), if touch.comparing { "See after" } else { "See before" }) {
                touch.comparing ^= true;
                said = Some(if touch.comparing { "This is the picture as it was." } else { "This is the picture with your changes." }.into());
            }
            if quiet(ui, touch.zoom < 6.0, "Closer") {
                touch.zoom = (touch.zoom * 1.5).min(6.0);
            }
            if touch.zoom > 1.0 && quiet(ui, true, "Fit the screen") {
                touch.zoom = 1.0;
            }
            leave = quiet(ui, true, "Stop without saving");
        });
        if touch.changes == Changes::default() {
            touch.comparing = false;
        }
        let old = touch.tool;
        let strip = |ui: &mut Ui, touch: &mut Touch, tools: &[Tool]| {
            let names: Vec<_> = tools.iter().map(|tool| (tool.name(), touch.tool == *tool)).collect();
            if let Some(index) = widgets::segments(ui, &look, Role::RadioButton, &names) {
                touch.tool = tools[index];
                touch.picking = false;
            }
        };
        let small = |ui: &mut Ui, name: &str| widgets::small(ui, &look, name, look.navigation, look.on_dark).clicked();
        // With very large writing, all the tools at once leave no room for the picture.
        let crowded = touch.more && !touch.picking && crate::layout::room_left(ui, 0.0) < 420.0 * look.scale;
        if crowded {
            ui.horizontal_wrapped(|ui| {
                strip(ui, touch, &[touch.tool]);
                if small(ui, "All the tools") {
                    touch.picking = true;
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                strip(ui, touch, &Tool::PLAIN);
                if small(ui, if touch.more { "Fewer tools" } else { "More tools" }) {
                    touch.more ^= true;
                    touch.picking = touch.more;
                    if !touch.more && Tool::MORE.contains(&touch.tool) {
                        touch.tool = Tool::Quick;
                    }
                }
            });
            if touch.more {
                strip(ui, touch, &Tool::MORE);
            }
        }
        if touch.tool != old {
            touch.frame = touch.changes.keep;
            touch.stroke.clear();
            touch.moving = None;
            touch.shape = 0;
        }
        if touch.failed {
            widgets::words(ui, &look, "I can't change this kind of picture.");
        } else {
            // The controls are beside the picture, and move by themselves, so that
            // it is always in sight. On a tall or narrow screen they are under it.
            let (wide, high) = (ui.available_width(), crate::layout::room_left(ui, 6.0).max(260.0));
            if wide < 620.0 || high > wide * 1.1 {
                shown(ui, &look, touch, &mut said, (high * 0.5).max(260.0));
                controls(ui, &look, touch, &mut said);
            } else {
                let side = (340.0 * look.scale).min(wide * 0.5);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(side);
                        ScrollArea::vertical().id_salt(("controls", touch.tool as u8)).max_height(high).auto_shrink(false).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y *= 0.7;
                            controls(ui, &look, touch, &mut said);
                        });
                    });
                    ui.vertical(|ui| shown(ui, &look, touch, &mut said, high));
                });
            }
        }
        if let Some(said) = said {
            self.say(said);
        }
        if leave {
            self.touch = None;
            self.say("Your picture is just as it was.");
        }
        true
    }
}

fn signed(value: i16) -> String {
    match value {
        0 => "0".into(),
        value if value > 0 => format!("+{value}"),
        value => format!("−{}", -value),
    }
}

struct Dial<'a> {
    name: &'a str,
    from: i16,
    to: i16,
    /// How far one press goes, and one arrow key.
    press: i16,
    key: i16,
    words: fn(i16) -> String,
}

impl<'a> Dial<'a> {
    fn both(name: &'a str) -> Self {
        Self { name, from: -100, to: 100, press: 10, key: 1, words: signed }
    }

    fn up(name: &'a str) -> Self {
        Self { from: 0, words: |value| value.to_string(), ..Self::both(name) }
    }

    /// A wide bar with its name and value on it, and a button at each end. The
    /// bar can be dragged, or moved with the arrow keys and by a screen reader.
    fn show(&self, ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>, part: impl Fn(&mut Changes) -> &mut i16) {
        let value = *part(&mut touch.changes);
        let wide = ui.available_width().min(520.0 * look.scale);
        let high = widgets::small_height(ui, look).max(50.0);
        let measure = |words: String| ui.painter().layout_no_wrap(words, look.bold(18.0), look.ink);
        let (title, number) = (measure(self.name.to_owned()), measure((self.words)(value)));
        // The number goes under the name when they do not fit beside each other.
        let most = measure((self.words)(self.from)).size().x.max(measure((self.words)(self.to)).size().x);
        let two = title.size().x + most + 40.0 > wide - 2.0 * (high + 4.0);
        let tall = high.max(title.size().y * if two { 2.0 } else { 1.0 } + 27.0);
        let mut to = None;
        let mut steady = false;
        let mut speak = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (index, (sign, by)) in [("−", -self.press), ("", 0), ("+", self.press)].into_iter().enumerate() {
                if index == 1 {
                    let (rect, response) = ui.allocate_exact_size(vec2(wide - 2.0 * (high + 4.0), tall), Sense::click_and_drag());
                    let span = f32::from(self.to - self.from);
                    let track = Rect::from_min_max(pos2(rect.left() + 12.0, rect.bottom() - 15.0), pos2(rect.right() - 12.0, rect.bottom() - 9.0));
                    let along = |value: i16| track.left() + track.width() * f32::from(value - self.from) / span;
                    let (start, now) = (along(self.from.max(0)), along(value));
                    ui.painter().rect(rect, 9.0, look.surface, look.press_edge(), StrokeKind::Inside);
                    ui.painter().rect(track, 3.0, look.surface, Stroke::new(1.5, look.ink_soft), StrokeKind::Outside);
                    ui.painter().rect_filled(Rect::from_x_y_ranges(start.min(now)..=start.max(now), track.y_range()), 3.0, look.accent);
                    ui.painter().vline(start, (track.top() - 3.0)..=(track.bottom() + 3.0), Stroke::new(2.0, look.ink));
                    ui.painter().circle(pos2(now, track.center().y), 8.0, look.accent, Stroke::new(2.0, look.ink));
                    let first = rect.top() + 5.0;
                    ui.painter().galley(pos2(rect.left() + 12.0, first), title.clone(), look.ink);
                    ui.painter().galley(pos2(rect.right() - 12.0 - number.size().x, first + if two { title.size().y } else { 0.0 }), number.clone(), look.ink);
                    response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), f64::from(value), self.name));
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        use egui::accesskit::Action;
                        node.set_min_numeric_value(f64::from(self.from));
                        node.set_max_numeric_value(f64::from(self.to));
                        node.set_numeric_value_step(f64::from(self.key));
                        node.set_value((self.words)(value));
                        [Action::Increment, Action::Decrement, Action::SetValue].into_iter().for_each(|action| node.add_action(action));
                    });
                    widgets::focus_ring(ui, look, &response, 9.0);
                    if response.drag_started() || response.clicked() {
                        touch.moving = None;
                    }
                    if let Some(at) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
                        let spot = f32::from(self.from) + (at.x - track.left()) / track.width() * span;
                        // The middle is easy to find again.
                        let spot = if spot.abs() < span * 0.02 { 0.0 } else { spot };
                        (to, steady) = (Some(spot.round() as i16), true);
                    }
                    speak |= response.drag_stopped() || response.clicked();
                    if response.has_focus() {
                        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
                    }
                    let focused = response.has_focus();
                    let by = ui.input(|input| {
                        use egui::accesskit::Action;
                        let asked = |action| input.num_accesskit_action_requests(response.id, action) as i16;
                        let pressed = |key| if focused { input.num_presses(key) as i16 } else { 0 };
                        (asked(Action::Increment) - asked(Action::Decrement) + pressed(Key::PageUp) - pressed(Key::PageDown)) * self.press + (pressed(Key::ArrowRight) - pressed(Key::ArrowLeft)) * self.key
                    });
                    if by != 0 {
                        (to, steady, speak) = (Some(value.saturating_add(by)), true, true);
                    }
                    // A screen reader may ask for a number at once.
                    let number = ui.input(|input| {
                        use egui::accesskit::{Action, ActionData};
                        input.accesskit_action_requests(response.id, Action::SetValue).filter_map(|request| match request.data {
                            Some(ActionData::NumericValue(value)) => Some(value as i16),
                            _ => None,
                        }).last()
                    });
                    if number.is_some() {
                        (to, steady, speak) = (number, true, true);
                    }
                    if response.has_focus() && ui.input(|input| input.key_pressed(Key::Home)) {
                        (to, steady, speak) = (Some(self.from.max(0)), true, true);
                    }
                    continue;
                }
                let end = if by < 0 { value <= self.from } else { value >= self.to };
                let label = format!("{} {}", if by < 0 { "Less" } else { "More" }, self.name.to_lowercase());
                let pressed = ui.add_enabled_ui(!end, |ui| {
                    let (rect, response) = ui.allocate_exact_size(vec2(high, tall), Sense::click());
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &label));
                    let ink = if ui.is_enabled() { look.on_dark } else { look.on_dark.gamma_multiply(0.45) };
                    ui.painter().rect(rect, 9.0, widgets::shade(look.navigation, &response), look.press_edge(), StrokeKind::Inside);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, sign, look.bold(26.0), ink);
                    widgets::focus_ring(ui, look, &response, 9.0);
                    response.clicked()
                });
                if pressed.inner {
                    (to, steady, speak) = (Some(value + by), false, true);
                }
            }
        });
        let now = to.map_or(value, |to: i16| to.clamp(self.from, self.to));
        if now != value {
            if steady {
                touch.move_on(self.name, |changes| *part(changes) = now);
            } else {
                touch.change(|changes| *part(changes) = now);
            }
        }
        if speak {
            *said = Some(format!("{} {}", self.name, (self.words)(now).replace('−', "minus ").replace('+', "")));
        }
    }
}

/// A row of choices, of which one is on.
fn choose(ui: &mut Ui, look: &Look, title: &str, choices: &[(&str, bool)]) -> Option<usize> {
    if !title.is_empty() {
        widgets::ink(ui, look, title, 18.0, true);
    }
    widgets::segments(ui, look, Role::RadioButton, choices)
}

/// Colours to choose from. Each has its name as well.
fn swatches(ui: &mut Ui, look: &Look, title: &str, colours: &[(&str, [u8; 3])], on: Option<usize>) -> Option<usize> {
    widgets::ink(ui, look, title, 18.0, true);
    let mut pressed = None;
    ui.horizontal_wrapped(|ui| {
        for (index, (name, [r, g, b])) in colours.iter().enumerate() {
            let on = on == Some(index);
            let (fill, ink) = look.accent_if(on);
            let words = ui.painter().layout_no_wrap((*name).to_owned(), look.bold(18.0), ink);
            let chip = 24.0 * look.scale;
            let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + chip + 30.0, (words.size().y + 18.0).max(44.0)), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *name));
            ui.painter().rect(rect, 9.0, widgets::shade(fill, &response), look.press_edge(), StrokeKind::Inside);
            let at = Rect::from_center_size(pos2(rect.left() + 10.0 + chip / 2.0, rect.center().y), Vec2::splat(chip));
            ui.painter().rect(at, 5.0, Color32::from_rgb(*r, *g, *b), Stroke::new(2.0, ink), StrokeKind::Inside);
            ui.painter().galley(pos2(at.right() + 8.0, rect.center().y - words.size().y / 2.0), words, ink);
            widgets::focus_ring(ui, look, &response, 9.0);
            if response.clicked() {
                pressed = Some(index);
            }
        }
    });
    pressed
}

fn controls(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    let press = |ui: &mut Ui, name: &str| widgets::small(ui, look, name, look.navigation, look.on_dark).clicked();
    let note = |ui: &mut Ui, text: &str| widgets::ink(ui, look, text, 18.0, false);
    match touch.tool {
        Tool::Quick => {
            if touch.small.is_some() {
                note(ui, &how_it_looks(touch.advice, touch.level.is_some()));
            }
            ui.horizontal_wrapped(|ui| {
                better(ui, look, touch, said);
                straighten(ui, look, touch, said);
                if press(ui, "Turn right") {
                    touch.change(|changes| changes.turn(1));
                    *said = Some("Turned to the right.".into());
                }
                type Part = fn(&mut Changes) -> &mut i16;
                let steps: [(&str, Part, i16, &str); 4] = [("Brighter", |c| &mut c.light, 15, "Brightness"), ("Darker", |c| &mut c.light, -15, "Brightness"), ("More colour", |c| &mut c.colour, 15, "Colour"), ("Less colour", |c| &mut c.colour, -15, "Colour")];
                for (name, part, by, about) in steps {
                    if press(ui, name) {
                        touch.change(|changes| *part(changes) = (*part(changes) + by).clamp(-100, 100));
                        *said = Some(format!("{about} {}", signed(*part(&mut touch.changes)).replace('−', "minus ").replace('+', "")));
                    }
                }
                greys(ui, look, touch, said);
            });
        }
        Tool::Turn => {
            ui.horizontal_wrapped(|ui| {
                for (name, turn, about) in [
                    ("Turn left", (|c| c.turn(3)) as fn(&mut Changes), "Turned to the left."),
                    ("Turn right", |c| c.turn(1), "Turned to the right."),
                    ("Mirror", Changes::flip_across, "Left and right have changed places."),
                    ("Upside down mirror", Changes::flip_over, "Top and bottom have changed places."),
                ] {
                    if press(ui, name) {
                        touch.change(turn);
                        *said = Some(about.into());
                    }
                }
                straighten(ui, look, touch, said);
            });
            let words = |tenths: i16| format!("{}°", f32::from(tenths) / 10.0).replace('-', "−");
            Dial { from: -MOST_TILT, to: MOST_TILT, press: 10, key: 1, words, name: "Tilt" }.show(ui, look, touch, said, |c| &mut c.tilt);
        }
        Tool::Cut => cutting(ui, look, touch, said),
        Tool::Light => {
            better(ui, look, touch, said);
            if touch.changes.better > 0 {
                Dial::up("How much").show(ui, look, touch, said, |c| &mut c.better);
            }
            Dial::both("Brightness").show(ui, look, touch, said, |c| &mut c.light);
            Dial::both("Exposure").show(ui, look, touch, said, |c| &mut c.exposure);
            Dial::both("Contrast").show(ui, look, touch, said, |c| &mut c.contrast);
            Dial::both("Bright parts").show(ui, look, touch, said, |c| &mut c.bright_parts);
            Dial::both("Dark parts").show(ui, look, touch, said, |c| &mut c.dark_parts);
            Dial::both("Dark edges").show(ui, look, touch, said, |c| &mut c.edges);
        }
        Tool::Colour => {
            greys(ui, look, touch, said);
            Dial::both("Colour").show(ui, look, touch, said, |c| &mut c.colour);
            Dial::both("Warmth").show(ui, look, touch, said, |c| &mut c.warmth);
            Dial::both("Green to pink").show(ui, look, touch, said, |c| &mut c.tint);
            Dial::up("Sharpness").show(ui, look, touch, said, |c| &mut c.sharp);
        }
        Tool::Looks => looks(ui, look, touch, said),
        Tool::Lamp => lamps(ui, look, touch, said),
        Tool::Mend => {
            if let Some(index) = choose(ui, look, "", &[("Rub something out", touch.mending == Mending::Gone), ("Red eyes", touch.mending == Mending::Eyes)]) {
                touch.mending = [Mending::Gone, Mending::Eyes][index];
            }
            if touch.mending == Mending::Eyes {
                note(ui, "Press on each red eye in the picture.");
            } else {
                note(ui, "Brush over what should go. What is around it fills the space. Go a little past its edges, and take its shadow too.");
                brush_size(ui, look, touch);
            }
        }
        Tool::Behind => background(ui, look, touch, said),
        Tool::Words => {
            let mut words = touch.changes.words.clone();
            let width = ui.available_width().min(620.0 * look.scale) - 4.0;
            ui.vertical(|ui| {
                ui.set_width(width);
                widgets::wording(ui, look, "Words to put on the picture", &mut words, width - 4.0, true);
            });
            let words: String = words.chars().take(80).collect();
            if words != touch.changes.words {
                // Each letter is not a step to undo.
                touch.move_on("words", |changes| changes.words = words);
            }
            let changes = touch.changes.clone();
            if let Some(index) = choose(ui, look, "Where", &[("At the bottom", !changes.words_at_top), ("At the top", changes.words_at_top)]) {
                touch.change(|changes| changes.words_at_top = index == 1);
            }
            if let Some(index) = choose(ui, look, "How large", &[("Small", changes.words_size == 0), ("Medium", changes.words_size == 1), ("Large", changes.words_size == 2)]) {
                touch.change(|changes| changes.words_size = index as u8);
            }
            if let Some(index) = choose(ui, look, "Behind the words", &[("A dark band", !changes.words_plain), ("Only the picture", changes.words_plain)]) {
                touch.change(|changes| changes.words_plain = index == 1);
            }
        }
        Tool::Draw => {
            let marks = MARKS.map(|(name, mark)| (name, mark == touch.mark && !touch.unmark));
            if let Some(index) = choose(ui, look, "", &marks) {
                (touch.mark, touch.unmark) = (MARKS[index].1, false);
            }
            if let Some(index) = swatches(ui, look, "Colour", &INKS, Some(touch.ink)) {
                (touch.ink, touch.unmark) = (index, false);
            }
            if let Some(index) = choose(ui, look, "How thick", &[0, 1, 2].map(|index| (WIDTHS[index].0, touch.width == index))) {
                touch.width = index;
            }
            if !touch.changes.lines.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if press(ui, if touch.unmark { "Go on drawing" } else { "Take one line away" }) {
                        touch.unmark ^= true;
                        *said = Some(if touch.unmark { "Press on the line that should go." } else { "Draw on the picture." }.into());
                    }
                    if press(ui, "Clear the drawing") {
                        touch.change(|changes| changes.lines.clear());
                        touch.unmark = false;
                        *said = Some("The drawing is gone. Press Undo to have it back.".into());
                    }
                });
            }
        }
        Tool::Size => sizes(ui, look, touch),
    }
    // Only where the pointer has to go to the picture is there more to say.
    if ui.ctx().memory(|memory| memory.focused()) == Some(picture_id()) && touch.aim() != Aim::Nothing {
        note(ui, "The arrow keys move the cross. Hold Shift for larger steps. Enter presses there.");
    }
}

fn better(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    let on = touch.changes.better > 0;
    if widgets::small(ui, look, if on { "As it was" } else { "Make it better for me" }, look.accent, look.on_accent).clicked() {
        touch.change(|changes| changes.better = if on { 0 } else { 100 });
        *said = Some(if on { "The light is as it was." } else { "I have put the light and colours right. Press Undo if you liked it more before." }.into());
    }
}

fn straighten(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    // Found on the picture as it was taken, so it is offered until it is tilted.
    let Some(level) = touch.level.filter(|_| touch.changes.tilt == 0) else { return };
    if widgets::small(ui, look, "Make it level for me", look.navigation, look.on_dark).clicked() {
        touch.change(|changes| changes.tilt = if changes.mirror { -level } else { level });
        *said = Some("It is level now. Press Undo if it is not right.".into());
    }
}

fn greys(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    let grey = touch.changes.grey;
    if widgets::small(ui, look, if grey { "In colour" } else { "Black and white" }, look.navigation, look.on_dark).clicked() {
        touch.change(|changes| changes.grey ^= true);
        *said = Some(if grey { "It is in colour again." } else { "It is black and white now." }.into());
    }
}

fn brush_size(ui: &mut Ui, look: &Look, touch: &mut Touch) {
    if let Some(index) = choose(ui, look, "Size of the brush", &[0, 1, 2].map(|index| (BRUSHES[index].0, touch.brush == index))) {
        touch.brush = index;
    }
}

fn cutting(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    let press = |ui: &mut Ui, name: &str| widgets::small(ui, look, name, look.navigation, look.on_dark).clicked();
    if touch.more {
        if let Some(index) = choose(ui, look, "Shape", &std::array::from_fn::<_, 7, _>(|index| (SHAPES[index].0, touch.shape == index))) {
            touch.shape = index;
            touch.choose_shape();
        }
        if SHAPES[touch.shape].1 > 1.0 && press(ui, if touch.upright { "Lay the frame down" } else { "Stand the frame up" }) {
            touch.upright ^= true;
            touch.choose_shape();
        }
    }
    let shape = touch.frame_shape();
    ui.horizontal_wrapped(|ui| {
        if touch.frame != touch.changes.keep && widgets::small(ui, look, "Cut it here", look.accent, look.on_accent).clicked() {
            let frame = touch.frame;
            touch.change(|changes| changes.keep = frame);
            touch.tool = Tool::Quick;
            *said = Some("I have cut it. Press Undo if you would like it back.".into());
        }
        if touch.frame != WHOLE && press(ui, "The whole picture") {
            touch.frame = WHOLE;
            touch.shape = 0;
        }
    });
    let mut moved = false;
    ui.horizontal_wrapped(|ui| {
        if shape.is_none() {
            for (less, by) in [("Less", 0.05), ("More", -0.05)] {
                for (side, name) in ["left", "top", "right", "bottom"].into_iter().enumerate() {
                    // There is only more to have where some was cut.
                    let some = by > 0.0 || touch.frame[side] != WHOLE[side];
                    if some && press(ui, &format!("{less} at the {name}")) {
                        let to = touch.frame[side] + if side < 2 { by } else { -by };
                        picture::move_side(&mut touch.frame, side, to);
                        moved = true;
                    }
                }
            }
        } else {
            for (name, by) in [("Smaller frame", 0.9f32), ("Larger frame", 1.0 / 0.9)] {
                if press(ui, name) {
                    let [left, top, right, bottom] = touch.frame;
                    let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
                    let by = by.min(1.0 / (right - left)).min(1.0 / (bottom - top)).max(picture::LEAST / (right - left)).max(picture::LEAST / (bottom - top));
                    let (wide, high) = ((right - left) / 2.0 * by, (bottom - top) / 2.0 * by);
                    let (x, y) = (x.clamp(wide, (1.0 - wide).max(wide)), y.clamp(high, (1.0 - high).max(high)));
                    touch.frame = [x - wide, y - high, x + wide, y + high];
                    moved = true;
                }
            }
            for (name, by) in [("Frame left", (-0.05, 0.0)), ("Frame right", (0.05, 0.0)), ("Frame up", (0.0, -0.05)), ("Frame down", (0.0, 0.05))] {
                if press(ui, name) {
                    picture::move_frame(&mut touch.frame, by);
                    moved = true;
                }
            }
        }
    });
    if moved {
        let [left, top, right, bottom] = touch.frame.map(|side| (side * 100.0).round());
        *said = Some(format!("Cut off: left {left} percent, top {top}, right {}, bottom {}. Press Cut it here when it is right.", 100.0 - right, 100.0 - bottom));
    }
}

fn looks(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    if touch.changes.look > 0 {
        Dial::up("How much").show(ui, look, touch, said, |c| &mut c.look_much);
    }
    let gap = ui.spacing().item_spacing;
    let columns = ((ui.available_width() / (155.0 * look.scale)) as usize).clamp(1, 8);
    let wide = ((ui.available_width() - gap.x * (columns - 1) as f32) / columns as f32).floor();
    let line = 18.0 * look.scale * 1.3;
    let high = (wide * 0.6).min(110.0);
    // Names are as long as "Strong black and white".
    let tile = high + 2.0 * line + 14.0;
    for row in (0..LOOKS.len()).collect::<Vec<_>>().chunks(columns) {
        ui.horizontal_top(|ui| {
            for index in row {
                let on = touch.changes.look == *index;
                let (fill, ink) = look.accent_if(on);
                let (rect, response) = ui.allocate_exact_size(vec2(wide, tile), Sense::click());
                response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, LOOKS[*index].name));
                ui.painter().rect(rect, 9.0, widgets::shade(fill, &response), look.press_edge(), StrokeKind::Inside);
                let area = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(wide - 10.0, high));
                if let Some(texture) = touch.samples.as_ref().and_then(|(_, all)| all.get(*index)) {
                    ui.painter().image(texture.id(), area, widgets::crop(texture.resolution_vec2(), area.size()), Color32::WHITE);
                }
                let words = ui.painter().layout(LOOKS[*index].name.to_owned(), look.bold(18.0), ink, wide - 12.0);
                let at = pos2(rect.left() + 6.0, area.bottom() + 3.0 + (2.0 * line - words.size().y).max(0.0) / 2.0);
                ui.painter().with_clip_rect(rect).galley(at, words, ink);
                widgets::focus_ring(ui, look, &response, 9.0);
                if response.clicked() {
                    touch.change(|changes| (changes.look, changes.look_much) = (*index, 100));
                    *said = Some(format!("{}.", LOOKS[*index].name));
                }
            }
        });
    }
}

fn lamps(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    let press = |ui: &mut Ui, name: &str| widgets::small(ui, look, name, look.navigation, look.on_dark).clicked();
    let count = touch.changes.lamps.len();
    if count == 0 {
        widgets::ink(ui, look, "Light up one part of the picture, as if with a lamp.", 18.0, false);
    }
    ui.horizontal_wrapped(|ui| {
        if count < MOST_LAMPS && widgets::small(ui, look, if count == 0 { "Put a lamp in the picture" } else { "Another lamp" }, look.accent, look.on_accent).clicked() {
            let at = touch.small.as_ref().map_or((0.5, 0.5), |small| touch.changes.pressed([0.5, 0.25, 0.75][count], 0.4, small));
            touch.change(|changes| changes.lamps.push(Lamp { at, bright: 50, wide: 35, glow: Glow::White, on: true }));
            touch.lamp = count;
            *said = Some("The lamp is on. Press on the picture to put it somewhere else.".into());
        }
        if count == 0 {
            let ready: [(&str, &[(f32, f32, i16, i16, Glow)], i16); 4] = [
                ("Window light", &[(0.1, 0.3, 45, 70, Glow::White)], 25),
                ("Sunset", &[(0.85, 0.35, 60, 80, Glow::Gold)], 30),
                ("Theatre", &[(0.5, 0.4, 55, 25, Glow::White)], 80),
                ("Party", &[(0.15, 0.4, 55, 45, Glow::Rose), (0.85, 0.4, 55, 45, Glow::Blue)], 45),
            ];
            for (name, all, dusk) in ready {
                if press(ui, name)
                    && let Some(small) = touch.small.clone()
                {
                    touch.change(|changes| {
                        changes.lamps = all.iter().map(|(x, y, bright, wide, glow)| Lamp { at: changes.pressed(*x, *y, &small), bright: *bright, wide: *wide, glow: *glow, on: true }).collect();
                        changes.dusk = dusk;
                    });
                    touch.lamp = 0;
                    *said = Some(format!("{name}."));
                }
            }
        }
    });
    if count == 0 {
        return;
    }
    let at = touch.lamp.min(count - 1);
    if count > 1 {
        let names = ["Lamp 1", "Lamp 2", "Lamp 3"];
        if let Some(index) = choose(ui, look, "", &(0..count).map(|index| (names[index], index == at)).collect::<Vec<_>>()) {
            touch.lamp = index;
        }
    }
    widgets::ink(ui, look, "Press on the picture where this lamp should be.", 18.0, false);
    // An undo can take lamps away, so each control asks for this one again.
    if touch.changes.lamps.get(at).is_none() {
        return;
    }
    Dial::up("How bright").show(ui, look, touch, said, |c| &mut c.lamps[at].bright);
    Dial::up("How wide").show(ui, look, touch, said, |c| &mut c.lamps[at].wide);
    Dial::up("Darker around").show(ui, look, touch, said, |c| &mut c.dusk);
    let glows = Glow::ALL.map(|(glow, name)| (name, glow.colour().map(|part| (part / 1.35 * 255.0).min(255.0) as u8)));
    let on = Glow::ALL.iter().position(|(glow, _)| *glow == touch.changes.lamps[at].glow);
    if let Some(index) = swatches(ui, look, "Colour of the light", &glows, on) {
        touch.change(|changes| changes.lamps[at].glow = Glow::ALL[index].0);
    }
    ui.horizontal_wrapped(|ui| {
        let lit = touch.changes.lamps[at].on;
        if press(ui, if lit { "Lamp off" } else { "Lamp on" }) {
            touch.change(|changes| changes.lamps[at].on = !lit);
        }
        if press(ui, "Take the lamp away") {
            touch.change(|changes| {
                changes.lamps.remove(at);
                if changes.lamps.is_empty() {
                    changes.dusk = 0;
                }
            });
            touch.lamp = 0;
        }
    });
}

fn background(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>) {
    let how = touch.changes.deep.behind.how;
    let ways = [("As it is", how == How::Leave), ("Blurred", how == How::Blur), ("One colour", matches!(how, How::Colour(_))), ("Taken away", how == How::Away)];
    if let Some(index) = choose(ui, look, "Behind the person or thing", &ways) {
        let (how, about) = [
            (How::Leave, "The background is as it was."),
            (How::Blur, "The background is blurred. If I took the wrong part, brush over it."),
            (How::Colour(INKS[5].1), "The background is one colour. If I took the wrong part, brush over it."),
            (How::Away, "The background is gone. It is saved as a PNG picture, which can have empty parts."),
        ][index];
        touch.change(|changes| changes.deep.behind.how = how);
        *said = Some(about.into());
    }
    match how {
        How::Leave => return,
        How::Blur => Dial::up("How much").show(ui, look, touch, said, |c| &mut c.deep.behind.much),
        How::Colour(colour) => {
            if let Some(index) = swatches(ui, look, "Colour", &INKS, INKS.iter().position(|(_, ink)| *ink == colour)) {
                touch.change(|changes| changes.deep.behind.how = How::Colour(INKS[index].1));
            }
        }
        How::Away => {}
    }
    if let Some(index) = choose(ui, look, "Did I take the wrong part?", &[("No", touch.brushing.is_none()), ("Brush what is in front", touch.brushing == Some(true)), ("Brush what is behind", touch.brushing == Some(false))]) {
        touch.brushing = [None, Some(true), Some(false)][index];
    }
    if touch.brushing.is_some() {
        brush_size(ui, look, touch);
    }
}

fn sizes(ui: &mut Ui, look: &Look, touch: &mut Touch) {
    const SIZES: [(&str, Size); 5] = [("As it is", Size::AsItIs), ("Small, for email", Size::Email), ("Half", Size::Half), ("Twice as large", Size::Twice), ("Four times", Size::FourTimes)];
    if let Some(index) = choose(ui, look, "How large", &SIZES.map(|(name, size)| (name, size == touch.changes.size))) {
        touch.change(|changes| changes.size = SIZES[index].1);
    }
    let kept = touch.changes.kept_size(touch.real.0, touch.real.1);
    let (w, h) = touch.changes.saved_size(kept.0, kept.1);
    widgets::ink(ui, look, &format!("It will be {w} points wide and {h} high."), 18.0, false);
    const SORTS: [(&str, Sort); 3] = [("Same as before", Sort::Same), ("Photograph (JPG)", Sort::Jpg), ("Exact copy (PNG)", Sort::Png)];
    if let Some(index) = choose(ui, look, "Kind of file", &SORTS.map(|(name, sort)| (name, sort == touch.changes.sort))) {
        touch.change(|changes| changes.sort = SORTS[index].1);
    }
    if touch.changes.sort == Sort::Png {
        return;
    }
    let light = touch.changes.light_file;
    if let Some(index) = choose(ui, look, "", &[("Best quality", !light), ("Smaller file", light)]) {
        touch.change(|changes| changes.light_file = index == 1);
    }
}

fn picture_id() -> Id {
    Id::unique("the picture being changed")
}

fn shown(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>, high: f32) {
    let Some((made, texture)) = &touch.drawn else { return widgets::words(ui, look, "Opening your picture…") };
    let (made, texture) = (made.clone(), texture.clone());
    let texture = touch.first.clone().filter(|_| touch.comparing).unwrap_or(texture);
    let slow = touch.drawing.is_some() && made.deep != touch.changes.deep;
    let room = vec2(ui.available_width(), high);
    let whole = texture.resolution_vec2();
    // The corners of the frame reach past the picture, and need room there.
    let edge = if touch.tool == Tool::Cut { 56.0 } else { 0.0 };
    let size = whole * ((room.x - edge) / whole.x).min((room.y - edge) / whole.y).min(2.0) * touch.zoom;
    if touch.zoom > 1.0 {
        // Dragging draws or cuts, so only the bars and the wheel move it.
        let source = ScrollSource { drag: DragScroll::Never, ..ScrollSource::default() };
        ScrollArea::both().id_salt("closer").scroll_source(source).max_height(room.y).auto_shrink(false).show(ui, |ui| on_picture(ui, look, touch, said, &texture, size, vec2((size.x + edge).max(room.x), size.y + edge), slow));
    } else {
        on_picture(ui, look, touch, said, &texture, size, vec2(room.x, size.y + edge), slow);
    }
}

#[allow(clippy::too_many_arguments)]
fn on_picture(ui: &mut Ui, look: &Look, touch: &mut Touch, said: &mut Option<String>, texture: &TextureHandle, size: Vec2, room: Vec2, slow: bool) {
    let (_, area) = ui.allocate_space(room);
    let place = Rect::from_center_size(area.center(), size);
    let aim = if touch.comparing { Aim::Nothing } else { touch.aim() };
    let sense = match aim {
        Aim::Nothing => Sense::hover(),
        Aim::Press => Sense::click(),
        _ => Sense::click_and_drag(),
    };
    let response = ui.interact(place, picture_id(), sense);
    response.widget_info(|| WidgetInfo::labeled(if aim == Aim::Nothing { Role::Image } else { Role::Button }, true, if aim == Aim::Nothing { touch.name.clone() } else { format!("{}: press on the picture", touch.name) }));
    if touch.changes.deep.behind.how == How::Away {
        squares(ui, place);
    }
    egui::Image::new(texture).paint_at(ui, place);
    let on_screen = |(x, y): Spot| place.min + vec2(x, y) * size;
    let across = |at: egui::Pos2| (((at.x - place.left()) / size.x).clamp(0.0, 1.0), ((at.y - place.top()) / size.y).clamp(0.0, 1.0));
    if touch.tool == Tool::Cut && !touch.comparing {
        frame(ui, look, touch, place);
    }
    if touch.tool == Tool::Lamp
        && !touch.comparing
        && let Some(small) = touch.small.clone()
    {
        for (index, lamp) in touch.changes.lamps.iter().enumerate() {
            let at = on_screen(touch.changes.seen(lamp.at, &small));
            if place.contains(at) {
                let fill = if index == touch.lamp { look.accent } else { look.surface };
                ui.painter().circle(at, 15.0, fill, Stroke::new(3.0, Color32::BLACK));
                ui.painter().text(at, egui::Align2::CENTER_CENTER, (index + 1).to_string(), look.bold(18.0), if index == touch.lamp { look.on_accent } else { look.ink });
            }
        }
    }
    if aim != Aim::Nothing {
        pointing(ui, touch, said, aim, &response, &on_screen, &across, size);
    }
    if slow {
        let at = Rect::from_center_size(place.intersect(ui.clip_rect()).center(), vec2(230.0, 54.0) * look.scale);
        ui.painter().rect(at, 10.0, look.surface, look.press_edge(), StrokeKind::Inside);
        ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, "Working it out…", look.bold(20.0), look.ink);
    }
    widgets::focus_ring(ui, look, &response, 2.0);
}

/// Shows that there is nothing behind the picture.
fn squares(ui: &Ui, place: Rect) {
    let side = 16.0;
    let painter = ui.painter().with_clip_rect(place.intersect(ui.clip_rect()));
    painter.rect_filled(place, 0.0, Color32::from_gray(245));
    for down in 0..(place.height() / side).ceil() as usize {
        for across in (down % 2..(place.width() / side).ceil() as usize).step_by(2) {
            painter.rect_filled(Rect::from_min_size(place.min + vec2(across as f32, down as f32) * side, Vec2::splat(side)), 0.0, Color32::from_gray(205));
        }
    }
}

/// Pressing and drawing on the picture, with the pointer or the keyboard.
#[allow(clippy::too_many_arguments)]
fn pointing(ui: &Ui, touch: &mut Touch, said: &mut Option<String>, aim: Aim, response: &egui::Response, on_screen: &dyn Fn(Spot) -> egui::Pos2, across: &dyn Fn(egui::Pos2) -> Spot, size: Vec2) {
    // How wide the brush is here. It belongs to the picture, so it grows with it.
    let wide = match aim {
        Aim::Brush(width) => {
            let [left, top, right, bottom] = touch.changes.keep;
            let (w, h) = touch.changes.turned(touch.real.0 as f32, touch.real.1 as f32);
            let shown = (size.x / ((right - left) * w)).min(size.y / ((bottom - top) * h));
            (width * w.min(h) * shown).max(3.0)
        }
        Aim::Drag => (touch.line_width() * size.min_elem()).max(3.0),
        _ => 0.0,
    };
    let mut done: Option<Vec<Spot>> = None;
    let pointer = response.interact_pointer_pos();
    let keyed = response.clicked() && (pointer.is_none() || response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space)));
    if keyed {
        // A line starts with one press and ends with the next.
        if aim == Aim::Press {
            done = Some(vec![touch.cross]);
        } else if touch.stroke.is_empty() {
            touch.stroke.push(touch.cross);
            *said = Some(format!("Started {}. Move with the arrow keys, and press Enter again to finish.", place_words(touch.cross)));
        } else {
            touch.stroke.push(touch.cross);
            done = Some(std::mem::take(&mut touch.stroke));
        }
    } else if response.clicked() {
        let at = across(pointer.unwrap_or_default());
        touch.cross = at;
        touch.stroke.clear();
        // One press with something that needs two ends draws nothing.
        done = (aim != Aim::Drag).then(|| vec![at]);
    } else if response.dragged()
        && let Some(at) = pointer.map(across)
    {
        if response.drag_started() {
            touch.stroke = ui.input(|input| input.pointer.press_origin()).map(across).into_iter().collect();
        }
        if aim == Aim::Drag {
            touch.stroke.truncate(1);
            touch.stroke.push(at);
        } else if touch.stroke.last().is_none_or(|last| (on_screen(*last) - on_screen(at)).length() > 2.0) {
            touch.stroke.push(at);
        }
        touch.cross = at;
    } else if response.drag_stopped() {
        done = Some(std::mem::take(&mut touch.stroke)).filter(|stroke| !stroke.is_empty());
    }
    if response.has_focus() {
        let filter = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, escape: !touch.stroke.is_empty(), ..Default::default() };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
        let (by, stop) = ui.input(|input| {
            let step = if input.modifiers.shift { 0.1 } else { 0.02 };
            let way = |more, less| (input.num_presses(more) as f32 - input.num_presses(less) as f32) * step;
            (vec2(way(Key::ArrowRight, Key::ArrowLeft), way(Key::ArrowDown, Key::ArrowUp)), input.key_pressed(Key::Escape))
        });
        if stop && !touch.stroke.is_empty() {
            touch.stroke.clear();
            *said = Some("I have stopped that.".into());
        }
        if by != Vec2::ZERO {
            touch.cross = ((touch.cross.0 + by.x).clamp(0.0, 1.0), (touch.cross.1 + by.y).clamp(0.0, 1.0));
            if matches!(aim, Aim::Brush(_)) && !touch.stroke.is_empty() {
                touch.stroke.push(touch.cross);
            }
            *said = Some(format!("The cross is {}.", place_words(touch.cross)));
            ui.scroll_to_rect(Rect::from_center_size(on_screen(touch.cross), Vec2::splat(120.0)), None);
        }
        let at = on_screen(touch.cross);
        for (width, colour) in [(7.0, Color32::BLACK), (3.0, Color32::WHITE)] {
            ui.painter().hline(at.x - 20.0..=at.x + 20.0, at.y, Stroke::new(width, colour));
            ui.painter().vline(at.x, at.y - 20.0..=at.y + 20.0, Stroke::new(width, colour));
        }
    }
    // What has been brushed so far, until the picture itself shows it.
    let [r, g, b] = if touch.tool == Tool::Draw { INKS[touch.ink].1 } else { [255, 60, 160] };
    let colour = Color32::from_rgba_unmultiplied(r, g, b, if touch.tool == Tool::Draw && touch.mark != Mark::Marker { 255 } else { 120 });
    let mut points: Vec<egui::Pos2> = touch.stroke.iter().map(|spot| on_screen(*spot)).collect();
    if aim == Aim::Drag && points.len() == 1 {
        points.push(on_screen(touch.cross));
    }
    if points.len() > 1 {
        let pen = Stroke::new(wide, colour);
        let area = Rect::from_two_pos(points[0], points[points.len() - 1]);
        match (aim, touch.mark) {
            (Aim::Drag, Mark::Box) => {
                ui.painter().rect_stroke(area, 0.0, pen, StrokeKind::Middle);
            }
            (Aim::Drag, Mark::Ring) => {
                ui.painter().add(egui::Shape::ellipse_stroke(area.center(), area.size() / 2.0, pen));
            }
            _ => {
                ui.painter().add(egui::Shape::line(points, pen));
            }
        }
    }
    if let (Aim::Brush(_), Some(at)) = (aim, response.hover_pos()) {
        ui.painter().circle_stroke(at, wide / 2.0, Stroke::new(4.0, Color32::BLACK));
        ui.painter().circle_stroke(at, wide / 2.0, Stroke::new(2.0, Color32::WHITE));
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    if let Some(stroke) = done {
        touch.put(&stroke, said);
    }
}

fn frame(ui: &mut Ui, look: &Look, touch: &mut Touch, place: Rect) {
    let size = place.size();
    let shape = touch.frame_shape();
    let kept = |frame: &[f32; 4]| Rect::from_min_max(place.min + vec2(frame[0], frame[1]) * size, place.min + vec2(frame[2], frame[3]) * size);
    // Anywhere inside moves all of it.
    let inside = ui.interact(kept(&touch.frame), Id::unique("cut inside"), Sense::drag());
    if inside.hovered() || inside.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Move);
    }
    if inside.dragged() {
        let by = inside.drag_delta() / size;
        picture::move_frame(&mut touch.frame, (by.x, by.y));
    }
    // Square handles, large enough for an unsteady hand.
    for (index, (across, down)) in [(0, 1), (2, 1), (0, 3), (2, 3)].into_iter().enumerate() {
        let now = kept(&touch.frame);
        let corner = pos2(if across == 0 { now.left() } else { now.right() }, if down == 1 { now.top() } else { now.bottom() });
        let handle = ui.interact(Rect::from_center_size(corner, Vec2::splat(56.0)), Id::unique(("cut corner", index)), Sense::drag());
        if handle.hovered() || handle.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if let Some(at) = handle.interact_pointer_pos().filter(|_| handle.dragged()) {
            let at = (at - place.min) / size;
            picture::move_corner(&mut touch.frame, across, down, (at.x, at.y), shape);
        }
    }
    let now = kept(&touch.frame);
    let shade = Color32::from_black_alpha(165);
    for part in [
        Rect::from_min_max(place.min, pos2(place.right(), now.top())),
        Rect::from_min_max(pos2(place.left(), now.bottom()), place.max),
        Rect::from_min_max(pos2(place.left(), now.top()), pos2(now.left(), now.bottom())),
        Rect::from_min_max(pos2(now.right(), now.top()), pos2(place.right(), now.bottom())),
    ] {
        ui.painter().rect_filled(part, 0.0, shade);
    }
    for part in [1.0 / 3.0, 2.0 / 3.0] {
        for (width, colour) in [(3.0, Color32::from_black_alpha(90)), (1.0, Color32::from_white_alpha(200))] {
            ui.painter().vline(now.left() + now.width() * part, now.y_range(), Stroke::new(width, colour));
            ui.painter().hline(now.x_range(), now.top() + now.height() * part, Stroke::new(width, colour));
        }
    }
    ui.painter().rect_stroke(now, 0.0, Stroke::new(7.0, Color32::BLACK), StrokeKind::Middle);
    ui.painter().rect_stroke(now, 0.0, Stroke::new(4.0, Color32::WHITE), StrokeKind::Middle);
    for corner in [now.left_top(), now.right_top(), now.left_bottom(), now.right_bottom()] {
        ui.painter().rect(Rect::from_center_size(corner, Vec2::splat(26.0)), 5.0, look.accent, Stroke::new(3.0, Color32::BLACK), StrokeKind::Outside);
    }
}
