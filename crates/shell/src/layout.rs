//! Blocks that fill the width before they go down the page, and how big
//! everything is drawn. Every screen uses these, so all of them behave alike
//! at any window size and with any size of writing.

use crate::{
    theme::Look,
    widgets::{self, Icon},
};
use eframe::egui::{
    self, Color32, Galley, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

/// The size every screen is drawn for. Larger screens draw it larger.
const DESIGN: Vec2 = vec2(1280.0, 760.0);
/// Writing is never made smaller than this to fit a small window. The blocks
/// move instead.
const SMALLEST: f32 = 0.85;
/// The least room, in points, that any screen can work in.
const LEAST: Vec2 = vec2(560.0, 520.0);

/// Pixels for each point, for a window of this many pixels.
pub fn pixels_per_point(window: Vec2, native: f32, wanted: f32) -> f32 {
    let fit = (window.x / DESIGN.x).min(window.y / DESIGN.y);
    let size = fit.max(SMALLEST * native).min(6.0) * wanted;
    let most = (window.x / LEAST.x).min(window.y / LEAST.y);
    // Rounded, so tiny changes do not redraw everything.
    ((size.min(most) * 50.0).round() / 50.0).max(0.3)
}

/// Fits everything to the window, and to the size the user likes.
pub fn fit(ctx: &egui::Context, wanted: f32) {
    let Some(native) = ctx.native_pixels_per_point() else { return };
    let pixels = ctx.content_rect().size() * ctx.pixels_per_point();
    if pixels.x < 200.0 || pixels.y < 200.0 {
        return;
    }
    let fit = pixels_per_point(pixels, native, wanted) / native;
    if (ctx.zoom_factor() - fit).abs() > 0.015 {
        ctx.set_zoom_factor(fit);
    }
}

/// How many blocks go side by side.
pub fn columns(width: f32, least: f32, gap: f32, count: usize, most: usize) -> usize {
    let fit = ((width + gap) / (least + gap)).floor().max(1.0) as usize;
    let columns = fit.min(most.max(1)).min(count.max(1));
    // Four blocks look better as two and two than as three and one.
    if columns > 2 && count > columns && count % columns == 1 && count % (columns - 1) == 0 { columns - 1 } else { columns }
}

/// Draws `count` things side by side, each as wide as the others.
pub fn blocks(ui: &mut Ui, look: &Look, count: usize, least: f32, most: usize, mut add: impl FnMut(&mut Ui, usize, f32)) {
    if count == 0 {
        return;
    }
    let gap = ui.spacing().item_spacing.x;
    let columns = columns(ui.available_width(), least * look.scale, gap, count, most);
    let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).floor();
    for row in 0..count.div_ceil(columns) {
        ui.horizontal_top(|ui| {
            for index in row * columns..((row + 1) * columns).min(count) {
                add(ui, index, width);
            }
        });
    }
}

/// Panels side by side when there is room, one above the other when not.
pub fn beside(ui: &mut Ui, look: &Look, least: f32, count: usize, mut add: impl FnMut(&mut Ui, usize)) {
    blocks(ui, look, count, least, count, |ui, index, width| {
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui, index);
        });
    });
}

#[derive(Clone, Copy)]
pub enum Kind<'a> {
    /// Opens something.
    Open,
    /// Opens something, with the word for what it does.
    Action(&'a str),
    /// One of several.
    Choice(bool),
    /// On or off.
    Switch(bool),
    /// Something with an answer that can be changed. This is the answer now.
    Now(&'a str),
}

/// A block that can be pressed anywhere.
#[derive(Clone, Copy)]
pub struct Tile<'a> {
    pub icon: Option<Icon>,
    pub title: &'a str,
    pub about: &'a str,
    pub kind: Kind<'a>,
}

struct Measured {
    title: Arc<Galley>,
    about: Option<Arc<Galley>>,
    foot: Option<Arc<Galley>>,
    height: f32,
}

const PAD: f32 = 16.0;

impl Tile<'_> {
    fn mark(&self, look: &Look) -> f32 {
        if self.icon.is_some() { 30.0 * look.scale.min(1.4) + 14.0 } else { 0.0 }
    }

    /// The words at the foot. The state is always a word, never only a colour.
    fn foot(&self) -> Option<&str> {
        match self.kind {
            // Most blocks open something, so only other words are shown.
            Kind::Open | Kind::Action("Open") => None,
            Kind::Action(word) => Some(word),
            Kind::Choice(on) => Some(if on { "Chosen" } else { "Choose" }),
            Kind::Switch(on) => Some(if on { "On" } else { "Off" }),
            Kind::Now(now) => Some(now),
        }
    }

    fn measure(&self, ui: &Ui, look: &Look, width: f32) -> Measured {
        let room = (width - 2.0 * PAD - self.mark(look)).max(40.0);
        let lay = |text: &str, font, ink| ui.painter().layout(text.to_owned(), font, ink, room);
        let title = lay(self.title, look.bold(20.0), look.ink);
        let about = (!self.about.is_empty()).then(|| lay(self.about, look.text(17.0), look.ink_soft));
        let (on, tag) = match self.kind {
            Kind::Choice(on) | Kind::Switch(on) => (on, 28.0),
            _ => (false, 0.0),
        };
        let foot = self.foot().map(|text| {
            let ink = if on { look.on_accent } else { look.accent_words };
            ui.painter().layout(text.to_owned(), look.bold(17.0), ink, room - tag)
        });
        let words = title.size().y + about.as_ref().map_or(0.0, |about| about.size().y + 2.0) + foot.as_ref().map_or(0.0, |foot| foot.size().y + 14.0);
        Measured { title, about, foot, height: (words + 2.0 * PAD - 4.0).max(60.0) }
    }

    fn show(&self, ui: &mut Ui, look: &Look, measured: Measured, size: Vec2) -> Response {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let (role, on, name) = match self.kind {
            Kind::Choice(on) => (Role::RadioButton, Some(on), self.title.to_owned()),
            Kind::Switch(on) => (Role::CheckBox, Some(on), self.title.to_owned()),
            Kind::Now(now) => (Role::Button, None, format!("{}. Now {now}. Change", self.title)),
            Kind::Action(word) => (Role::Button, None, format!("{word} {}", self.title)),
            Kind::Open if self.about.is_empty() => (Role::Button, None, self.title.to_owned()),
            Kind::Open => (Role::Button, None, format!("{}{} {}", self.title, if self.title.ends_with('?') { "" } else { "." }, self.about)),
        };
        response.widget_info(|| match on {
            Some(on) => WidgetInfo::selected(role, true, on, &name),
            None => WidgetInfo::labeled(role, true, &name),
        });
        if (on.is_some() || matches!(self.kind, Kind::Action(_))) && !self.about.is_empty() {
            ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(self.about));
        }
        let edge = match on {
            Some(true) => Stroke::new(3.5, look.accent_words),
            _ => look.press_edge(),
        };
        ui.painter().rect(rect, 13.0, widgets::shade(look.surface, &response), edge, StrokeKind::Inside);
        let mark = self.mark(look);
        let left = rect.left() + PAD + mark;
        // Words with nothing beneath them sit in the middle.
        let mut top = if measured.foot.is_none() { rect.center().y - measured.height / 2.0 + PAD - 2.0 } else { rect.top() + PAD - 2.0 };
        let title = measured.title.size().y;
        if let Some(icon) = self.icon {
            let area = Rect::from_min_size(pos2(rect.left() + PAD, top + 1.0), Vec2::splat(mark - 14.0));
            icon.paint(ui.painter(), area, look.accent_words);
        }
        ui.painter().galley(pos2(left, top), measured.title, look.ink);
        top += title + 2.0;
        if let Some(about) = measured.about {
            ui.painter().galley(pos2(left, top), about, look.ink_soft);
        }
        if let Some(foot) = measured.foot {
            let size = foot.size();
            let at = pos2(left, rect.bottom() - PAD - size.y + 2.0);
            match self.kind {
                Kind::Choice(on) | Kind::Switch(on) => {
                    let pill = Rect::from_min_size(at - vec2(0.0, 4.0), size + vec2(if on { 46.0 } else { 24.0 }, 8.0));
                    let fill = if on { look.accent } else { Color32::TRANSPARENT };
                    ui.painter().rect(pill, 7.0, fill, Stroke::new(1.5, if on { look.accent } else { look.accent_soft }), StrokeKind::Inside);
                    let mut words = at + vec2(12.0, 0.0);
                    if on {
                        let tick = Rect::from_center_size(pos2(pill.left() + 20.0, pill.center().y), Vec2::splat(14.0));
                        Icon::Tick.paint(ui.painter(), tick, look.on_accent);
                        words.x += 22.0;
                    }
                    ui.painter().galley(words, foot, look.ink);
                }
                Kind::Now(_) => {
                    ui.painter().galley(at, foot, look.accent_words);
                    let change = ui.painter().layout_no_wrap("Change".into(), look.bold(16.0), look.ink_soft);
                    if size.x + change.size().x + mark + 2.0 * PAD + 12.0 < rect.width() {
                        let at = pos2(rect.right() - PAD - change.size().x, at.y + size.y - change.size().y);
                        ui.painter().galley(at, change, look.ink_soft);
                    }
                }
                _ => {
                    ui.painter().galley(at, foot, look.accent_words);
                }
            }
        }
        widgets::focus_ring(ui, look, &response, 13.0);
        response
    }
}

/// Blocks in rows, all in one row as tall as each other. Returns the one pressed.
pub fn tiles(ui: &mut Ui, look: &Look, least: f32, most: usize, tiles: &[Tile]) -> Option<usize> {
    tiles_of(ui, look, least, most, tiles, 0.0)
}

/// The same, growing to use the height that is left, with some kept for what
/// comes after. None is taller than `tallest` because of that.
pub fn filled(ui: &mut Ui, look: &Look, least: f32, most: usize, tiles: &[Tile], below: f32, tallest: f32) -> Option<usize> {
    let low = height_to_fill(ui, look, least, most, tiles.len(), below, tallest);
    tiles_of(ui, look, least, most, tiles, low)
}

fn height_to_fill(ui: &Ui, look: &Look, least: f32, most: usize, count: usize, below: f32, tallest: f32) -> f32 {
    let gap = ui.spacing().item_spacing;
    let columns = columns(ui.available_width(), least * look.scale, gap.x, count, most);
    let rows = count.div_ceil(columns).max(1) as f32;
    (room_left(ui, below) / rows - gap.y).min(tallest * look.scale)
}

fn tiles_of(ui: &mut Ui, look: &Look, least: f32, most: usize, tiles: &[Tile], low: f32) -> Option<usize> {
    stars_of(ui, look, least, most, tiles, &[], low).map(|(index, _)| index)
}

/// How wide the star beside a block is.
const STAR: f32 = 54.0;

/// The same as `filled`, with a star beside each block that makes it a favourite
/// or not. Returns the one pressed, and whether it was its star.
pub fn starred(ui: &mut Ui, look: &Look, least: f32, most: usize, tiles: &[Tile], stars: &[bool], below: f32, tallest: f32) -> Option<(usize, bool)> {
    let low = height_to_fill(ui, look, least, most, tiles.len(), below, tallest);
    stars_of(ui, look, least, most, tiles, stars, low)
}

fn star(ui: &mut Ui, look: &Look, title: &str, on: bool, height: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(STAR, height), Sense::click());
    let name = if on { format!("Take {title} out of favourites") } else { format!("Add {title} to favourites") };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
    ui.painter().rect(rect, 13.0, widgets::shade(look.surface, &response), look.press_edge(), StrokeKind::Inside);
    let icon = if on { Icon::Starred } else { Icon::Star };
    icon.paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(30.0)), look.accent_words);
    widgets::focus_ring(ui, look, &response, 13.0);
    response.on_hover_text(if on { "Take out of favourites" } else { "Add to favourites" }).clicked()
}

fn stars_of(ui: &mut Ui, look: &Look, least: f32, most: usize, tiles: &[Tile], stars: &[bool], low: f32) -> Option<(usize, bool)> {
    let mut pressed = None;
    let gap = ui.spacing().item_spacing.x;
    let columns = columns(ui.available_width(), least * look.scale, gap, tiles.len(), most);
    let beside = if stars.is_empty() { 0.0 } else { STAR + 4.0 };
    let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).floor() - beside;
    for (row, these) in tiles.chunks(columns).enumerate() {
        let measured: Vec<_> = these.iter().map(|tile| tile.measure(ui, look, width)).collect();
        let height = measured.iter().map(|one| one.height).fold(low, f32::max);
        ui.horizontal_top(|ui| {
            for (index, (tile, measured)) in these.iter().zip(measured).enumerate() {
                let index = row * columns + index;
                if tile.show(ui, look, measured, vec2(width, height)).clicked() {
                    pressed = Some((index, false));
                }
                if let Some(on) = stars.get(index) {
                    ui.add_space(4.0 - gap);
                    if star(ui, look, tile.title, *on, height) {
                        pressed = Some((index, true));
                    }
                }
            }
        });
    }
    pressed
}

/// The things on Home, with the picture above the words: four across, or
/// ordinary blocks when the writing is too large for that.
pub fn apps(ui: &mut Ui, look: &Look, tiles_: &[Tile], tallest: f32) -> Option<usize> {
    let gap = ui.spacing().item_spacing.x.min(12.0);
    let width = ((ui.available_width() - gap * 3.0) / 4.0).floor();
    let icon = 30.0 * look.scale.min(1.3);
    let widest = tiles_.iter().map(|tile| ui.painter().layout_no_wrap(tile.title.to_owned(), look.bold(18.0), look.ink).size().x).fold(1.0, f32::max);
    let size = (18.0 * (width - 22.0) / widest).min(18.0);
    if size < 16.0 {
        return tiles(ui, look, 150.0, 4, tiles_);
    }
    let mut pressed = None;
    for (row, these) in tiles_.chunks(4).enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (index, tile) in these.iter().enumerate() {
                let title = ui.painter().layout_no_wrap(tile.title.to_owned(), look.bold(size), look.ink);
                let mut job = egui::text::LayoutJob::simple_singleline(tile.about.to_owned(), look.text(16.0), look.ink_soft);
                job.wrap = egui::text::TextWrapping::truncate_at_width(width - 22.0);
                let about = ui.painter().layout_job(job);
                let words = title.size().y + about.size().y;
                let height = (icon + words + 26.0).max(tallest);
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}{} {}", tile.title, if tile.title.ends_with('?') { "" } else { "." }, tile.about)));
                ui.painter().rect(rect, 13.0, widgets::shade(look.surface, &response), look.press_edge(), StrokeKind::Inside);
                if let Some(sign) = tile.icon {
                    sign.paint(ui.painter(), Rect::from_min_size(rect.min + vec2(12.0, 11.0), Vec2::splat(icon)), look.accent_words);
                }
                let top = rect.bottom() - 10.0 - words;
                let under = top + title.size().y;
                ui.painter().galley(pos2(rect.left() + 12.0, top), title, look.ink);
                ui.painter().galley(pos2(rect.left() + 12.0, under), about, look.ink_soft);
                // What does not fit is there for anybody who rests the mouse on it.
                let response = response.on_hover_text(tile.about);
                widgets::focus_ring(ui, look, &response, 13.0);
                if response.clicked() {
                    pressed = Some(row * 4 + index);
                }
            }
        });
    }
    pressed
}

/// How many rows of this height fit in what is left of the screen, so a long
/// list can be turned like pages of a book.
pub fn rows_that_fit(ui: &Ui, height: f32, least: usize, below: f32) -> usize {
    ((room_left(ui, below) / (height + ui.spacing().item_spacing.y)).floor().max(0.0) as usize).max(least)
}

/// The height between here and the end of the page, leaving some for what comes after.
pub fn room_left(ui: &Ui, below: f32) -> f32 {
    // Counted from the top of the page, so that scrolling changes nothing.
    let (height, top) = ui.ctx().data(|data| data.get_temp::<(f32, f32)>(page_place())).unwrap_or((600.0, 0.0));
    height - (ui.cursor().top() - top) - below
}

/// How many lines a box for writing in can have, so that what comes after it is
/// still on the screen.
pub fn lines_that_fit(ui: &Ui, look: &Look, below: f32) -> usize {
    let line = 22.0 * look.scale * 1.27;
    ((room_left(ui, below + 44.0) / line).floor().max(0.0) as usize).max(4)
}

/// Columns, rows and the size of each, for pictures that fill what is left of the page.
pub fn pictures(ui: &Ui, look: &Look, count: usize, words: f32) -> (usize, usize, Vec2) {
    let gap = ui.spacing().item_spacing;
    let columns = columns(ui.available_width(), 230.0 * look.scale.min(1.3), gap.x, count.max(3), 5).max(1);
    let columns = if columns == 4 && ui.available_width() < 1000.0 { 3 } else { columns };
    let width = ((ui.available_width() + gap.x) / columns as f32 - gap.x).floor();
    let left = room_left(ui, 20.0);
    let rows = (left / (width * 0.56 + words + gap.y)).floor().max(1.0);
    let height = (left / rows - gap.y - words).clamp(width * 0.5, width * 0.66);
    (columns, rows as usize, vec2(width, height))
}

fn page_place() -> egui::Id {
    egui::Id::unique("place of the page")
}

/// Called first inside a page that can scroll, with the height that can be seen.
pub fn page_starts(ui: &Ui, height: f32) {
    let place = (height, ui.cursor().top());
    ui.ctx().data_mut(|data| data.insert_temp(page_place(), place));
}

/// How wide the buttons for turning a page are.
pub fn turner_width(ui: &Ui, look: &Look, words: &str) -> f32 {
    let text = ui.painter().layout_no_wrap(words.to_owned(), look.text(18.0), look.ink).size().x;
    widgets::small_width(ui, look, false, "‹ Newer") + widgets::small_width(ui, look, false, "Older ›") + text + 20.0
}

/// Newer and Older, with where this is between them. Both are always there, so
/// that they never move. Returns which way to go.
pub fn turner(ui: &mut Ui, look: &Look, words: &str, newer: bool, older: bool) -> Option<bool> {
    let mut way = None;
    ui.spacing_mut().item_spacing.x = 10.0;
    let mut press = |ui: &mut Ui, on: bool, label: &str, name: &str, older: bool| {
        let shown = ui
            .scope(|ui| {
                if !on {
                    ui.disable();
                }
                widgets::small(ui, look, label, look.surface, look.ink)
            })
            .inner;
        ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(name));
        if shown.clicked() {
            way = Some(older);
        }
    };
    press(ui, newer, "‹ Newer", "Newer", false);
    ui.label(egui::RichText::new(words).font(look.text(18.0)).color(look.ink));
    press(ui, older, "Older ›", "Older", true);
    way
}

/// Page 2 of 5, with a button each way. Nothing is shown when there is one page.
pub fn page_turner(ui: &mut Ui, look: &Look, page: &mut usize, pages: usize) {
    *page = (*page).min(pages.max(1) - 1);
    if pages < 2 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.set_row_height(44.0);
        if ui.add_enabled_ui(*page > 0, |ui| widgets::small(ui, look, "‹ Page before", look.navigation, look.on_dark)).inner.clicked() {
            *page -= 1;
        }
        // Each number is a button where there is room, and words where there is not.
        let numbers = pages.min(7) as f32;
        if ui.available_width() > (260.0 + numbers * 60.0).max(620.0) * look.scale {
            let now = *page;
            let mut last = None;
            for number in (0..pages).filter(|number| *number == 0 || *number + 1 == pages || number.abs_diff(now) <= if pages <= 7 { 7 } else { 1 }) {
                if last.is_some_and(|last| last + 1 < number) {
                    ui.label(egui::RichText::new("…").font(look.bold(19.0)).color(look.on_dark));
                }
                last = Some(number);
                let on = number == now;
                let shown = widgets::small(ui, look, &(number + 1).to_string(), look.accent_if(on).0, look.accent_if(on).1);
                shown.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, on, format!("Page {}", number + 1)));
                if shown.clicked() {
                    *page = number;
                }
            }
            ui.label(egui::RichText::new(format!("of {pages}")).font(look.text(18.0)).color(look.on_dark));
        } else {
            ui.label(egui::RichText::new(format!("Page {} of {pages}", *page + 1)).font(look.bold(19.0)).color(look.on_dark));
        }
        if ui.add_enabled_ui(*page + 1 < pages, |ui| widgets::small(ui, look, "Next page ›", look.navigation, look.on_dark)).inner.clicked() {
            *page += 1;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_windows_move_things_and_large_ones_grow_them() {
        let size = |w, h, wanted| pixels_per_point(vec2(w, h), 1.0, wanted);
        assert_eq!(size(1280.0, 760.0, 1.0), 1.0);
        assert!((size(3840.0, 2160.0, 1.0) - 2.84).abs() < 0.01);
        assert_eq!(size(800.0, 600.0, 1.0), 0.86);
        // However large it is asked to be, there is always room to work.
        for (w, h) in [(800.0, 600.0), (1024.0, 768.0), (1920.0, 1080.0), (1080.0, 1920.0)] {
            let points = vec2(w, h) / size(w, h, 2.0);
            assert!(points.x > LEAST.x * 0.98 && points.y > LEAST.y * 0.98, "{points}");
        }
    }

    #[test]
    fn blocks_use_the_width_first() {
        assert_eq!(columns(960.0, 300.0, 14.0, 7, 4), 3);
        assert_eq!(columns(960.0, 300.0, 14.0, 4, 4), 2);
        assert_eq!(columns(960.0, 200.0, 14.0, 4, 4), 4);
        assert_eq!(columns(250.0, 300.0, 14.0, 4, 4), 1);
        assert_eq!(columns(1800.0, 300.0, 14.0, 2, 4), 2);
    }
}
