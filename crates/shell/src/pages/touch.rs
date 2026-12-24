//! The screen for changing a picture. Everything can be undone, and the
//! original always stays as it was.

use super::photos::read_whole;
use crate::{
    app::App,
    paper::{away, ready},
    touch::{self, Changes, LEAST, WHOLE},
    widgets::{self, Style},
};
use eframe::egui::{self, Color32, ColorImage, Context, CursorIcon, Id, Rect, Role, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2};
use image::RgbaImage;
use std::{path::PathBuf, sync::Arc, sync::mpsc::Receiver};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Turn,
    Cut,
    Light,
    Colour,
    Words,
    Eyes,
}

impl Tool {
    const ALL: [Self; 6] = [Self::Turn, Self::Cut, Self::Light, Self::Colour, Self::Words, Self::Eyes];

    fn name(self) -> &'static str {
        match self {
            Self::Turn => "Turn",
            Self::Cut => "Cut",
            Self::Light => "Light",
            Self::Colour => "Colour",
            Self::Words => "Words",
            Self::Eyes => "Red eyes",
        }
    }
}

/// Large enough to see well, and small enough to change at once.
const SHOWN: u32 = 1100;

pub struct Touch {
    pub path: PathBuf,
    name: String,
    loading: Option<Receiver<Option<RgbaImage>>>,
    /// A smaller copy of the picture as it was taken.
    small: Option<Arc<RgbaImage>>,
    failed: bool,
    pub changes: Changes,
    /// Earlier versions, for Undo.
    before: Vec<Changes>,
    pub tool: Tool,
    drawing: Option<Receiver<(Changes, ColorImage)>>,
    /// What is on the screen, and what it was made with.
    drawn: Option<(Changes, TextureHandle)>,
    /// The part being chosen while cutting.
    frame: [f32; 4],
    saving: Option<Receiver<Option<PathBuf>>>,
}

impl Touch {
    /// While cutting, the whole picture is shown with a frame on it.
    fn wanted(&self) -> Changes {
        if self.tool == Tool::Cut { Changes { keep: WHOLE, words: String::new(), ..self.changes.clone() } } else { self.changes.clone() }
    }

    fn change(&mut self, change: impl FnOnce(&mut Changes)) {
        let old = self.changes.clone();
        change(&mut self.changes);
        if old != self.changes {
            self.before.push(old);
        }
    }
}

impl App {
    pub fn touch_up(&mut self, path: PathBuf, ctx: &Context) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let from = path.clone();
        self.touch = Some(Touch {
            path,
            name,
            loading: Some(away(move || std::panic::catch_unwind(|| read_whole(&from, SHOWN)).ok().flatten(), ctx)),
            small: None,
            failed: false,
            changes: Changes::default(),
            before: Vec::new(),
            tool: Tool::Light,
            drawing: None,
            drawn: None,
            frame: WHOLE,
            saving: None,
        });
        self.say("Try anything you like. Your own picture stays as it is, and the new one is saved beside it.");
    }

    fn touch_work(&mut self, ctx: &Context) {
        let Some(touch) = &mut self.touch else { return };
        if let Some(picture) = ready(&mut touch.loading) {
            touch.failed = picture.is_none();
            touch.small = picture.map(Arc::new);
        }
        if let Some((changes, image)) = ready(&mut touch.drawing) {
            touch.drawn = Some((changes, ctx.load_texture("changed picture", image, TextureOptions::LINEAR)));
        }
        let wanted = touch.wanted();
        if let Some(small) = touch.small.clone()
            && touch.drawing.is_none()
            && touch.drawn.as_ref().is_none_or(|(changes, _)| *changes != wanted)
        {
            touch.drawing = Some(away(
                move || {
                    let done = wanted.apply(&small);
                    let size = [done.width() as usize, done.height() as usize];
                    (wanted, ColorImage::from_rgba_unmultiplied(size, &done))
                },
                ctx,
            ));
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
        let mut said = None;
        let mut leave = false;
        ui.horizontal_wrapped(|ui| {
            let busy = touch.saving.is_some();
            if widgets::button(ui, &look, None, if busy { "Saving…" } else { "Save the new picture" }, Style::Main).clicked() && !busy {
                if touch.changes == Changes::default() {
                    said = Some("Nothing has been changed yet.");
                } else {
                    let (from, changes) = (touch.path.clone(), touch.changes.clone());
                    touch.saving = Some(away(move || std::panic::catch_unwind(|| touch::save(&from, &changes)).ok().flatten(), &ctx));
                }
            }
            if ui.add_enabled_ui(!touch.before.is_empty(), |ui| widgets::button(ui, &look, None, "Undo", Style::Plain)).inner.clicked()
                && let Some(before) = touch.before.pop()
            {
                touch.changes = before;
                touch.frame = touch.changes.keep;
            }
            if ui.add_enabled_ui(!touch.before.is_empty(), |ui| widgets::button(ui, &look, None, "Start again", Style::Outline)).inner.clicked() {
                touch.change(|changes| *changes = Changes::default());
                touch.frame = WHOLE;
            }
            leave = widgets::button(ui, &look, None, "Stop without saving", Style::Outline).clicked();
        });
        ui.horizontal_wrapped(|ui| {
            for tool in Tool::ALL {
                let on = touch.tool == tool;
                let words = if on { format!("• {}", tool.name()) } else { tool.name().to_owned() };
                let shown = widgets::small(ui, &look, &words, if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
                shown.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, tool.name()));
                if shown.clicked() {
                    touch.tool = tool;
                    touch.frame = touch.changes.keep;
                }
            }
        });
        controls(ui, &look, touch, &mut said);
        if touch.failed {
            widgets::words(ui, &look, "I can't change this kind of picture.");
        } else {
            picture(ui, &look, touch);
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

fn controls(ui: &mut Ui, look: &crate::theme::Look, touch: &mut Touch, said: &mut Option<&'static str>) {
    let press = |ui: &mut Ui, name: &str| widgets::small(ui, look, name, look.navigation, look.on_dark).clicked();
    let more = |value: i8, by: i8, most: i8| (value + by).clamp(-most, most);
    ui.horizontal_wrapped(|ui| match touch.tool {
        Tool::Turn => {
            if press(ui, "Turn left") {
                touch.change(|changes| (changes.turns, changes.keep) = ((changes.turns + 3) % 4, WHOLE));
            }
            if press(ui, "Turn right") {
                touch.change(|changes| (changes.turns, changes.keep) = ((changes.turns + 1) % 4, WHOLE));
            }
            if press(ui, "Mirror") {
                touch.change(|changes| {
                    changes.mirror ^= true;
                    changes.keep = [1.0 - changes.keep[2], changes.keep[1], 1.0 - changes.keep[0], changes.keep[3]];
                });
            }
            if press(ui, "Tilt a little left") {
                touch.change(|changes| changes.tilt = more(changes.tilt, -1, 15));
            }
            if press(ui, "Tilt a little right") {
                touch.change(|changes| changes.tilt = more(changes.tilt, 1, 15));
            }
        }
        Tool::Cut => {
            for (side, name) in ["Less at the left", "Less at the top", "Less at the right", "Less at the bottom"].into_iter().enumerate() {
                if press(ui, name) {
                    let by = if side < 2 { 0.05 } else { -0.05 };
                    let to = touch.frame[side] + by;
                    move_side(&mut touch.frame, side, to);
                }
            }
            if touch.frame != touch.changes.keep && widgets::small(ui, look, "Cut it here", look.accent, look.ink).clicked() {
                let frame = touch.frame;
                touch.change(|changes| changes.keep = frame);
                touch.tool = Tool::Light;
                *said = Some("I have cut it. Press Undo if you would like it back.");
            }
            if touch.frame != WHOLE && press(ui, "The whole picture") {
                touch.frame = WHOLE;
            }
        }
        Tool::Light => {
            let on = touch.changes.better;
            if widgets::small(ui, look, if on { "As it was" } else { "Make it better for me" }, look.accent, look.ink).clicked() {
                touch.change(|changes| changes.better ^= true);
            }
            for (name, by) in [("Brighter", 1), ("Darker", -1)] {
                if press(ui, name) {
                    touch.change(|changes| changes.light = more(changes.light, by, 6));
                }
            }
            for (name, by) in [("Stronger", 1), ("Softer", -1)] {
                if press(ui, name) {
                    touch.change(|changes| changes.contrast = more(changes.contrast, by, 6));
                }
            }
            if press(ui, if touch.changes.sharper { "Not so sharp" } else { "Sharper" }) {
                touch.change(|changes| changes.sharper ^= true);
            }
        }
        Tool::Colour => {
            for (name, by) in [("More colour", 1), ("Less colour", -1)] {
                if press(ui, name) {
                    touch.change(|changes| changes.colour = more(changes.colour, by, 6));
                }
            }
            for (name, by) in [("Warmer", 1), ("Cooler", -1)] {
                if press(ui, name) {
                    touch.change(|changes| changes.warmth = more(changes.warmth, by, 6));
                }
            }
            if press(ui, if touch.changes.grey { "In colour" } else { "Black and white" }) {
                touch.change(|changes| changes.grey ^= true);
            }
        }
        Tool::Words => {
            let mut words = touch.changes.words.clone();
            let width = (ui.available_width() - 220.0 * look.scale).max(260.0).min(ui.available_width() - 4.0);
            ui.vertical(|ui| {
                ui.set_width(width);
                widgets::wording(ui, look, "Words to put on the picture", &mut words, width - 4.0, true);
            });
            // Each letter is not a step to undo.
            touch.changes.words = words.chars().take(80).collect();
            if press(ui, if touch.changes.words_at_top { "Put them at the bottom" } else { "Put them at the top" }) {
                touch.change(|changes| changes.words_at_top ^= true);
            }
        }
        Tool::Eyes => widgets::words(ui, look, "Press on each red eye in the picture. Press Undo if it changes the wrong place."),
    });
}

/// Moves one side of the frame, always leaving some of the picture.
fn move_side(frame: &mut [f32; 4], side: usize, to: f32) {
    frame[side] = if side < 2 { to.clamp(0.0, frame[side + 2] - LEAST) } else { to.clamp(frame[side - 2] + LEAST, 1.0) };
}

fn picture(ui: &mut Ui, look: &crate::theme::Look, touch: &mut Touch) {
    let Some((_, texture)) = &touch.drawn else { return widgets::words(ui, look, "Opening your picture…") };
    let room = vec2(ui.available_width(), crate::layout::room_left(ui, 34.0).max(260.0));
    let whole = texture.resolution_vec2();
    let size = whole * (room.x / whole.x).min(room.y / whole.y).min(2.0);
    let (area, response) = ui.allocate_exact_size(vec2(room.x, size.y), if touch.tool == Tool::Eyes { Sense::click() } else { Sense::hover() });
    let place = Rect::from_center_size(area.center(), size);
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &touch.name));
    egui::Image::new(texture).paint_at(ui, place);
    match touch.tool {
        Tool::Eyes => {
            if let (true, Some(at), Some(small)) = (response.clicked(), response.interact_pointer_pos().filter(|at| place.contains(*at)), touch.small.clone()) {
                let at = (at - place.min) / size;
                touch.change(|changes| {
                    let eye = changes.pressed(at.x, at.y, &small);
                    changes.eyes.push(eye);
                });
            }
        }
        Tool::Cut => {
            let kept = |frame: &[f32; 4]| Rect::from_min_max(place.min + vec2(frame[0], frame[1]) * size, place.min + vec2(frame[2], frame[3]) * size);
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
                    move_side(&mut touch.frame, across, at.x);
                    move_side(&mut touch.frame, down, at.y);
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
            ui.painter().rect_stroke(now, 0.0, Stroke::new(7.0, Color32::BLACK), StrokeKind::Middle);
            ui.painter().rect_stroke(now, 0.0, Stroke::new(4.0, Color32::WHITE), StrokeKind::Middle);
            for corner in [now.left_top(), now.right_top(), now.left_bottom(), now.right_bottom()] {
                ui.painter().rect(Rect::from_center_size(corner, Vec2::splat(26.0)), 5.0, look.accent, Stroke::new(3.0, Color32::BLACK), StrokeKind::Outside);
            }
        }
        _ => {}
    }
}
