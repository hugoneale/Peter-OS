//! The map, with journeys, the user's own places and what is near on its left.

use super::dates::month_of_days;
use crate::{
    app::App,
    layout,
    map::{self, NEARBY, Pressing, Purpose, SQUARE, Sight, Tab},
    sheets::Sheet,
    theme::Look,
    widgets::{self, Icon, Style},
};
use chrono::NaiveDate;
use companion_core::{
    intent::today,
    map::{Been, How, Journey, Mark, Sort, Spot, Stop, distance, how_long, short},
};
use companion_feeds::maps;
use companion_map::{Class, DEEPEST, FURTHEST, Key, Name, Subject};
use companion_paper::{Paragraph, Source};
use eframe::egui::{
    self, Align2, Color32, Context, EventFilter, Galley, Id, Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, epaint::TextShape, pos2, vec2,
};
use std::sync::Arc;

/// How far an arrow key moves the map, in points.
const STRIDE: f32 = 90.0;
/// How near to a mark a press has to be.
const REACH: f32 = 24.0;

fn sort_icon(sort: Sort) -> Icon {
    match sort {
        Sort::Home => Icon::Home,
        Sort::Friend => Icon::People,
        Sort::Health => Icon::Medicine,
        Sort::Shop => Icon::Money,
        Sort::Memory => Icon::Photo,
        Sort::Other => Icon::Pin,
    }
}

fn been(day: NaiveDate) -> String {
    if (today() - day).num_days() < 300 { day.format("%A %-d %B").to_string() } else { day.format("%-d %B %Y").to_string() }
}

/// A place on the screen, for a spot on the flat map of the world.
struct Glass {
    area: Rect,
    centre: [f64; 2],
    points: f64,
}

impl Glass {
    fn new(area: Rect, sight: &Sight) -> Self {
        Self { area, centre: sight.centre, points: sight.points() }
    }

    fn at(&self, flat: [f64; 2]) -> Pos2 {
        self.area.center() + vec2(((flat[0] - self.centre[0]) * self.points) as f32, ((flat[1] - self.centre[1]) * self.points) as f32)
    }

    fn under(&self, at: Pos2) -> Spot {
        let away = at - self.area.center();
        Spot::from_flat([self.centre[0] + f64::from(away.x) / self.points, self.centre[1] + f64::from(away.y) / self.points])
    }

    fn square(&self, key: Key) -> Rect {
        let across = f64::from(1u32 << key.z);
        let corner = |x: u32, y: u32| self.at([f64::from(x) / across, f64::from(y) / across]);
        Rect::from_min_max(corner(key.x, key.y), corner(key.x + 1, key.y + 1))
    }

    /// The squares that can be seen, the nearest to the middle first.
    fn squares(&self, z: u8) -> Vec<Key> {
        let across = 1u32 << z;
        let half = [self.area.width(), self.area.height()].map(|side| f64::from(side) / 2.0 / self.points);
        let range = |side: usize| {
            let edge = |at: f64| ((at.clamp(0.0, 1.0) * f64::from(across)) as u32).min(across - 1);
            edge(self.centre[side] - half[side])..=edge(self.centre[side] + half[side])
        };
        let mut keys: Vec<Key> = range(1).flat_map(|y| range(0).map(move |x| Key { z, x, y })).collect();
        keys.sort_by(|a, b| self.square(*a).center().distance_sq(self.area.center()).total_cmp(&self.square(*b).center().distance_sq(self.area.center())));
        keys
    }
}

/// Words with a pale edge, so that they can be read on whatever is under them.
fn written(painter: &Painter, at: Pos2, words: Arc<Galley>, ink: Color32, halo: Color32, angle: f32) {
    let shape = |by: Vec2, colour| TextShape::new(at - words.size() / 2.0 + by, words.clone(), colour).with_override_text_color(colour).with_angle_and_anchor(angle, Align2::CENTER_CENTER);
    for (x, y) in [(-1.6, 0.0), (1.6, 0.0), (0.0, -1.6), (0.0, 1.6), (-1.1, -1.1), (1.1, 1.1), (-1.1, 1.1), (1.1, -1.1)] {
        painter.add(shape(vec2(x, y), halo));
    }
    painter.add(shape(Vec2::ZERO, ink));
}

/// A drop with its point on the place.
fn pin(painter: &Painter, at: Pos2, icon: Icon, fill: Color32, ink: Color32) {
    let head = at - vec2(0.0, 27.0);
    let edge = Stroke::new(2.0, ink);
    painter.add(Shape::convex_polygon(vec![head + vec2(-11.0, 8.0), at, head + vec2(11.0, 8.0)], fill, edge));
    painter.circle(head, 15.0, fill, edge);
    icon.paint(painter, Rect::from_center_size(head, Vec2::splat(17.0)), ink);
}

fn spot_label(painter: &Painter, look: &Look, at: Pos2, text: &str) {
    let font = egui::FontId::new(16.0, look.bold(16.0).family);
    painter.circle(at, 15.0, look.accent, Stroke::new(2.5, look.on_accent));
    painter.text(at, Align2::CENTER_CENTER, text, font, look.on_accent);
}

fn letter(index: usize) -> String {
    char::from(b'A' + (index % 26) as u8).to_string()
}

/// A round number of yards or miles that is this many points long or a little less.
fn scale_bar(metres: f64) -> (f64, String) {
    const YARDS: [f64; 6] = [10.0, 20.0, 50.0, 100.0, 200.0, 500.0];
    let yard = 0.9144;
    let miles = metres / 1609.344;
    if miles >= 1.0 {
        let ten = 10f64.powf(miles.log10().floor());
        let round = [5.0, 2.0, 1.0].into_iter().map(|step| step * ten).find(|step| *step <= miles).unwrap_or(1.0);
        return (round * 1609.344, format!("{round:.0} mile{}", if round == 1.0 { "" } else { "s" }));
    }
    let round = YARDS.into_iter().rfind(|step| step * yard <= metres).unwrap_or(10.0);
    (round * yard, format!("{round:.0} yards"))
}

/// The days somebody went, with a month to press them on.
fn days_gone(ui: &mut Ui, look: &Look, title: &str, went: &mut Vec<NaiveDate>, shown: &mut Option<NaiveDate>) {
    went.sort_unstable();
    let last = went.last().map_or_else(|| "No day is written down yet.".to_owned(), |day| if went.len() == 1 { format!("{}.", been(*day)) } else { format!("{} times, the last on {}.", went.len(), been(*day)) });
    ui.horizontal_wrapped(|ui| {
        ui.set_row_height(44.0);
        ui.label(egui::RichText::new(format!("{title} {last}")).font(look.bold(20.0)).color(look.on_dark));
        if !went.contains(&today()) && widgets::small(ui, look, "I went today", look.navigation, look.on_dark).clicked() {
            went.push(today());
        }
        if widgets::small(ui, look, if shown.is_some() { "Hide the calendar" } else { "Choose the days" }, look.navigation, look.on_dark).clicked() {
            *shown = if shown.is_some() { None } else { Some(today()) };
        }
    });
    if let Some(month) = shown {
        let known = went.clone();
        let chosen = known.last().copied().unwrap_or(NaiveDate::MIN);
        // Pressing a day again takes it out.
        if let Some(day) = month_of_days(ui, look, month, chosen, Some(today()), &|day| known.contains(&day).then_some("I went")) {
            if known.contains(&day) { went.retain(|one| *one != day) } else { went.push(day) }
        }
    }
}

fn wrong(ui: &mut Ui, look: &Look, text: &str) {
    egui::Frame::new().fill(look.alert).corner_radius(10).inner_margin(14).show(ui, |ui| {
        ui.label(egui::RichText::new(text).font(look.bold(20.0)).color(look.on_alert));
    });
}

impl App {
    pub fn map_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        self.see_map();
        let about = match self.map.pressing {
            Some(Pressing::Choose(_)) => "Press the place on the map.",
            Some(Pressing::Move) => "Press where it really is.",
            Some(Pressing::Draw) => "Press the map along your way. Each press goes on from the last.",
            None => "Press anywhere on the map to go there or to keep a note.",
        };
        let pressing = self.map.pressing;
        widgets::header(ui, &look, "Map", about, |ui| {
            if let Some(pressing) = pressing {
                if widgets::small(ui, &look, if pressing == Pressing::Draw { "I have finished drawing" } else { "Never mind" }, look.accent, look.on_accent).clicked() {
                    self.stop_pressing(&ctx);
                }
                return;
            }
            if self.map.atlas.marks.iter().any(|mark| mark.sort == Sort::Home) && widgets::small(ui, &look, "Show home", look.navigation, look.on_dark).clicked() {
                self.show_home();
            }
            if widgets::small(ui, &look, "Find a place", look.accent, look.on_accent).clicked() {
                self.look_for_place(Purpose::Look);
            }
        });
        let side = 384.0 * look.scale.clamp(1.0, 1.5);
        let gap = ui.spacing().item_spacing.x;
        if ui.available_width() - side - gap > 380.0 {
            let height = layout::room_left(ui, 6.0).max(330.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(side);
                    // The map stays where it is while the rest is scrolled.
                    egui::ScrollArea::vertical().id_salt(("beside the map", self.map.tab as u8)).max_height(height).auto_shrink(false).show(ui, |ui| {
                        ui.set_width(ui.available_width() - 14.0);
                        self.beside_map(ui);
                    });
                });
                let wide = ui.available_width();
                self.draw_map(ui, vec2(wide, height), true);
            });
        } else {
            let height = (layout::room_left(ui, 0.0) * 0.55).clamp(240.0, 700.0);
            self.draw_map(ui, vec2(ui.available_width(), height), false);
            self.beside_map(ui);
        }
    }

    fn stop_pressing(&mut self, ctx: &Context) {
        match self.map.pressing.take() {
            Some(Pressing::Move) => self.open_sheet(Sheet::MapMark),
            Some(Pressing::Draw) => {
                self.map.fit_plan();
                let said = self.map.atlas.plan.length().map_or_else(|| "Nothing is drawn yet.".to_owned(), |length| format!("Your way is {length}."));
                self.say(said);
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    fn show_home(&mut self) {
        let home = self.map.atlas.marks.iter().find(|mark| mark.sort == Sort::Home).map(|mark| mark.spot);
        if let (Some(home), Some(sight)) = (home, &mut self.map.sight) {
            sight.show(home, 16);
            self.say("This is around your home.");
        }
    }

    // ---- The map itself ---------------------------------------------------

    fn draw_map(&mut self, ui: &mut Ui, size: Vec2, wheel: bool) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let id = Id::unique("the map");
        let response = ui.interact(area, id, Sense::click_and_drag());
        self.move_map(ui, &response, area, wheel);
        let Some(sight) = &mut self.map.sight else { return };
        sight.size = area.size();
        if sight.settle(ctx.input(|i| i.stable_dt).min(0.1)) {
            ctx.request_repaint();
        }
        let glass = Glass::new(area, sight);
        let (zoom, settled) = (sight.zoom, sight.zoom == f64::from(sight.target));
        let z = (zoom.round() as u8).max(FURTHEST);
        let shown = glass.squares(z);
        let mut also = Vec::new();
        // To say what is in the middle, and what is near it.
        if response.has_focus() || self.map.chosen.is_some() && !self.sheets.is_empty() {
            also.push(map::square(self.map.chosen.as_ref().map_or(sight.spot(), |place| place.spot), DEEPEST));
        }
        if self.map.tab == Tab::Near {
            also.extend(around(sight.spot()));
        }
        let pixels = (SQUARE as f32 * ctx.pixels_per_point()).clamp(512.0, 1024.0) as u32;
        let colours = map::colours(&look);
        self.map.pieces.want(&shown, &also, pixels, colours, &ctx);

        let inside = area.shrink(2.0);
        let painter = ui.painter().with_clip_rect(inside.intersect(ui.clip_rect()));
        painter.rect_filled(area, 12.0, Color32::from_rgb(colours.land[0], colours.land[1], colours.land[2]));
        let mut names: Vec<Arc<Vec<Name>>> = Vec::new();
        for key in &shown {
            if let Some((picture, written)) = self.map.pieces.picture(*key) {
                painter.image(picture.id(), glass.square(*key), Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)), Color32::WHITE);
                names.push(written);
            } else {
                self.stand_in(&painter, &glass, *key);
            }
        }
        // The names of streets stay easy to read along the way.
        self.draw_plan(&painter, &glass, z);
        self.write_names(&painter, &glass, &names, z, settled);
        let halo = Color32::from_rgb(colours.land[0], colours.land[1], colours.land[2]);
        for mark in &self.map.atlas.marks {
            let at = glass.at(mark.spot.flat());
            if area.expand(40.0).contains(at) {
                pin(&painter, at, sort_icon(mark.sort), look.surface, look.ink);
                if z > 10 {
                    let words = painter.layout_no_wrap(short(&mark.name).to_owned(), look.bold(17.0), look.ink);
                    written(&painter, at + vec2(0.0, 5.0 + words.size().y / 2.0), words, look.ink, halo, 0.0);
                }
            }
        }
        if response.has_focus() || self.map.pressing.is_some() && response.ctx.input(|i| i.pointer.hover_pos().is_none()) {
            // Where Enter would press.
            let middle = area.center();
            for (width, colour) in [(6.0, halo), (2.5, look.ink)] {
                painter.circle_stroke(middle, 13.0, Stroke::new(width, colour));
                for by in [vec2(26.0, 0.0), vec2(0.0, 26.0)] {
                    painter.line_segment([middle - by, middle - by * 0.5], Stroke::new(width, colour));
                    painter.line_segment([middle + by, middle + by * 0.5], Stroke::new(width, colour));
                }
            }
        }
        ui.painter().rect_stroke(area, 12.0, look.press_edge(), StrokeKind::Inside);
        widgets::focus_ring(ui, &look, &response, 12.0);
        self.over_map(ui, inside, &glass);
        self.tell_of_map(&response, &glass);
    }

    /// Dragging, the wheel, the keys, and pressing.
    fn move_map(&mut self, ui: &Ui, response: &Response, area: Rect, wheel: bool) {
        let ctx = ui.ctx();
        let mut press = None;
        let Some(sight) = &mut self.map.sight else { return };
        if response.dragged() {
            sight.move_by(-response.drag_delta());
        }
        let hovered = ctx.pointer_latest_pos().filter(|_| response.contains_pointer());
        if wheel && let Some(at) = hovered {
            // The page stays still while the map comes closer.
            let (moved, pinched) = ctx.input_mut(|i| (std::mem::take(&mut i.smooth_scroll_delta).y, i.zoom_delta()));
            sight.wheel += moved + (pinched.ln() * 160.0);
            if sight.wheel.abs() > 40.0 {
                sight.step(sight.wheel > 0.0, at - area.center());
                sight.wheel = 0.0;
            } else if moved == 0.0 && pinched == 1.0 {
                sight.wheel = 0.0;
            }
        }
        if response.double_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            sight.step(true, at - area.center());
        } else if response.clicked() {
            response.request_focus();
            press = response.interact_pointer_pos().map(|at| (at, Glass::new(area, sight)));
        }
        if response.has_focus() {
            ctx.memory_mut(|memory| memory.set_focus_lock_filter(response.id, EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            let (moved, closer, further, enter) = ctx.input(|i| {
                let count = |key| i.num_presses(key) as f32;
                let moved = vec2(count(egui::Key::ArrowRight) - count(egui::Key::ArrowLeft), count(egui::Key::ArrowDown) - count(egui::Key::ArrowUp));
                (moved, i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals), i.key_pressed(egui::Key::Minus), i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
            });
            if moved != Vec2::ZERO {
                sight.move_by(moved * STRIDE);
            }
            if closer || further {
                sight.step(closer, Vec2::ZERO);
            }
            if enter {
                press = Some((area.center(), Glass::new(area, sight)));
            }
        }
        if let Some((at, glass)) = press {
            self.press_map(at, &glass, ctx);
        }
    }

    fn press_map(&mut self, at: Pos2, glass: &Glass, ctx: &Context) {
        // A mark or a stop that is under the finger, rather than the street beside it.
        let atlas = &self.map.atlas;
        let known = atlas.marks.iter().map(|mark| (&mark.name, mark.spot, vec2(0.0, 18.0))).chain(atlas.plan.stops.iter().filter(|_| atlas.plan.how != How::Own).map(|stop| (&stop.name, stop.spot, Vec2::ZERO)));
        let near = known.map(|(name, spot, up)| ((glass.at(spot.flat()) - up).distance(at), name, spot)).filter(|(away, ..)| *away < REACH).min_by(|a, b| a.0.total_cmp(&b.0));
        let place = match near {
            Some((_, name, spot)) => Stop { name: name.clone(), spot },
            None => {
                let spot = glass.under(at);
                Stop { name: self.map.name_of(spot), spot }
            }
        };
        match self.map.pressing {
            Some(Pressing::Choose(purpose)) => self.use_place(place, purpose, ctx),
            Some(Pressing::Move) => {
                self.map.form.spot = place.spot;
                self.map.pressing = None;
                self.open_sheet(Sheet::MapMark);
                self.say("Moved. Press Save to keep it there.");
            }
            Some(Pressing::Draw) => {
                let plan = &mut self.map.atlas.plan;
                if plan.stops.len() >= plan.most() {
                    return self.say("That is as long as a way of your own can be.");
                }
                plan.stops.push(place);
                self.map.plan_changed();
                let said = self.map.atlas.plan.length().unwrap_or_else(|| "Your way starts here.".into());
                self.show(said);
            }
            None => {
                self.say(format!("{}.", place.name));
                self.map.chosen = Some(place);
                self.open_sheet(Sheet::MapSpot);
            }
        }
    }

    /// Part of a square that is already here, made larger, until the right one comes.
    fn stand_in(&mut self, painter: &Painter, glass: &Glass, key: Key) {
        for steps in 1..=key.z.min(6) {
            let above = key.above(steps);
            if let Some((picture, _)) = self.map.pieces.picture(above) {
                let part = 1.0 / (1u32 << steps) as f32;
                let from = pos2((key.x - (above.x << steps)) as f32 * part, (key.y - (above.y << steps)) as f32 * part);
                painter.image(picture.id(), glass.square(key), Rect::from_min_size(from, Vec2::splat(part)), Color32::WHITE);
                return;
            }
        }
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let below = Key { z: key.z + 1, x: key.x * 2 + x, y: key.y * 2 + y };
            if let Some((picture, _)) = self.map.pieces.picture(below) {
                painter.image(picture.id(), glass.square(below), Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)), Color32::WHITE);
            }
        }
    }

    /// The most important first. One that would lie on another is left out.
    fn write_names(&self, painter: &Painter, glass: &Glass, all: &[Arc<Vec<Name>>], z: u8, settled: bool) {
        let look = &self.look;
        let land = map::colours(look).land;
        let halo = Color32::from_rgb(land[0], land[1], land[2]);
        let order = |class: Class| match class {
            Class::Country => 0,
            Class::City => 1,
            Class::Town => 2,
            Class::Village => 3,
            Class::Road => 4,
            Class::Quarter => 5,
            Class::Water => 6,
            Class::Thing(_) => 7,
            Class::House => 8,
        };
        let mut names: Vec<&Name> = all.iter().flat_map(|names| names.iter()).filter(|name| settled || order(name.class) < 4).collect();
        names.sort_by(|a, b| order(a.class).cmp(&order(b.class)).then(a.rank.total_cmp(&b.rank)));
        let mut taken: Vec<Rect> = self.map.atlas.marks.iter().map(|mark| Rect::from_center_size(glass.at(mark.spot.flat()) - vec2(0.0, 15.0), vec2(34.0, 60.0))).collect();
        // What is written under the user's own places comes before all of them.
        if z > 10 {
            taken.extend(self.map.atlas.marks.iter().map(|mark| {
                let size = painter.layout_no_wrap(short(&mark.name).to_owned(), look.bold(17.0), look.ink).size();
                Rect::from_center_size(glass.at(mark.spot.flat()) + vec2(0.0, 5.0 + size.y / 2.0), size)
            }));
        }
        if self.map.atlas.plan.how != How::Own {
            taken.extend(self.map.atlas.plan.stops.iter().map(|stop| Rect::from_center_size(glass.at(stop.spot.flat()), Vec2::splat(36.0))));
        }
        let mut said: Vec<(&str, Pos2)> = Vec::new();
        for name in names {
            let at = glass.at(name.at);
            if !glass.area.expand(120.0).contains(at) || matches!(name.class, Class::House) && z < 18 {
                continue;
            }
            let again = if name.class == Class::Road { 330.0 } else { 260.0 };
            if said.iter().any(|(text, there)| *text == name.text && there.distance(at) < again) {
                continue;
            }
            let (font, ink) = match name.class {
                Class::Country | Class::City => (look.bold(23.0), look.ink),
                Class::Town => (look.bold(20.0), look.ink),
                Class::Village => (look.bold(17.0), look.ink),
                Class::Quarter => (look.bold(16.0), look.ink_soft),
                Class::Road => (look.text(16.0), look.ink),
                Class::Water => (look.text(16.0), look.accent_words),
                Class::Thing(_) => (look.text(15.0), look.ink_soft),
                Class::House => (look.text(14.0), look.ink_soft),
            };
            let mut job = egui::text::LayoutJob::simple(name.text.clone(), font, ink, 170.0 * look.scale);
            if name.class == Class::Road {
                job.wrap = Default::default();
            }
            job.halign = egui::Align::Min;
            let words = painter.layout_job(job);
            let size = words.size();
            if name.class == Class::Road && f64::from(size.x) > name.room * glass.points {
                continue;
            }
            let dot = matches!(name.class, Class::Thing(_));
            let middle = if dot { at + vec2(0.0, 7.0 + size.y / 2.0) } else { at };
            let (sin, cos) = name.angle.sin_cos();
            let room = vec2(size.x * cos.abs() + size.y * sin.abs(), size.x * sin.abs() + size.y * cos.abs());
            let mut rect = Rect::from_center_size(middle, room + vec2(8.0, 2.0));
            if dot {
                rect.min.y = at.y - 5.0;
            }
            if taken.iter().any(|other| other.intersects(rect)) {
                continue;
            }
            taken.push(rect);
            said.push((&name.text, at));
            if dot {
                painter.circle(at, 4.0, ink, Stroke::new(1.5, halo));
            }
            written(painter, middle, words, ink, halo, name.angle);
        }
    }

    fn draw_plan(&self, painter: &Painter, glass: &Glass, z: u8) {
        let look = &self.look;
        let plan = &self.map.atlas.plan;
        let straight: Vec<Spot> = plan.stops.iter().map(|stop| stop.spot).collect();
        let near = glass.area.expand(60.0);
        let line = |spots: &[Spot]| {
            let mut points: Vec<Pos2> = Vec::with_capacity(spots.len());
            for spot in spots {
                let at = glass.at(spot.flat());
                // Two points that fall on the same place only cost time.
                if points.last().is_none_or(|last| last.distance_sq(at) > 2.0) {
                    points.push(at);
                }
            }
            points
        };
        match &plan.way {
            Some(way) => {
                let points = line(&way.line.0);
                for (width, colour) in [(10.0, look.on_accent), (6.0, look.accent)] {
                    // Only the parts that can be seen, as a long way has thousands.
                    for part in points.windows(2).filter(|part| near.intersects(Rect::from_two_pos(part[0], part[1]))) {
                        painter.line_segment([part[0], part[1]], Stroke::new(width, colour));
                        painter.circle_filled(part[1], width / 2.0, colour);
                    }
                }
            }
            None if straight.len() > 1 => {
                let points = line(&straight);
                painter.extend(Shape::dashed_line(&points, Stroke::new(8.0, look.on_accent), 14.0, 10.0));
                painter.extend(Shape::dashed_line(&points, Stroke::new(4.0, look.accent), 14.0, 10.0));
            }
            None => {}
        }
        if plan.how == How::Own {
            for (index, spot) in straight.iter().enumerate() {
                let at = glass.at(spot.flat());
                if index == 0 {
                    spot_label(painter, look, at, "A");
                } else if z > 13 || index + 1 == straight.len() {
                    painter.circle(at, 6.0, look.on_accent, Stroke::new(3.0, look.accent));
                }
            }
        } else {
            for (index, spot) in straight.iter().enumerate() {
                spot_label(painter, look, glass.at(spot.flat()), &letter(index));
            }
        }
    }

    /// The buttons for coming closer, how long a mile is, and who made the map.
    fn over_map(&mut self, ui: &mut Ui, inside: Rect, glass: &Glass) {
        let look = self.look;
        let mut over = ui.new_child(UiBuilder::new().max_rect(inside.shrink(8.0)).id_salt("over the map"));
        let ui = &mut over;
        let size = 48.0;
        for (index, (sign, name, closer)) in [("+", "Closer", true), ("−", "Further away", false)].into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(inside.right() - 10.0 - size, inside.top() + 10.0 + index as f32 * (size + 8.0)), Vec2::splat(size));
            let response = ui.interact(rect, Id::unique(("map", name)), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            ui.painter().rect(rect, 10.0, widgets::shade(look.surface, &response), look.press_edge(), StrokeKind::Inside);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, sign, egui::FontId::new(30.0, look.bold(30.0).family), look.ink);
            widgets::focus_ring(ui, &look, &response, 10.0);
            if response.on_hover_text(name).clicked() {
                let moved = self.map.sight.as_mut().is_some_and(|sight| sight.step(closer, Vec2::ZERO));
                self.show(if moved { name } else if closer { "This is as close as the map goes." } else { "This is as far away as the map goes." });
                ui.ctx().request_repaint();
            }
        }
        // Whoever made the map is always named on it.
        let font = egui::FontId::new(14.0, look.text(14.0).family);
        let words = ui.painter().layout(maps::CREDIT.to_owned(), font.clone(), look.accent_words, inside.width() - 30.0);
        let rect = Rect::from_min_size(inside.max - words.size() - vec2(20.0, 14.0), words.size() + vec2(12.0, 6.0));
        let response = ui.interact(rect, Id::unique("who made the map"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("The map is from {}. Read about it", maps::CREDIT)));
        ui.painter().rect_filled(rect, 6.0, widgets::shade(look.surface, &response).gamma_multiply(0.92));
        ui.painter().galley(rect.min + vec2(6.0, 3.0), words, look.accent_words);
        widgets::focus_ring(ui, &look, &response, 6.0);
        if response.clicked() {
            let ctx = ui.ctx().clone();
            return self.visit(maps::ABOUT, &ctx);
        }
        let middle = glass.area.center();
        let metres = glass.under(middle).to(glass.under(middle + vec2(130.0, 0.0)));
        let (long, text) = scale_bar(metres);
        let long = (long / metres * 130.0) as f32;
        let words = ui.painter().layout_no_wrap(text, font, look.ink);
        let at = pos2(inside.left() + 12.0, rect.top() - 12.0);
        let back = Rect::from_min_max(at - vec2(4.0, words.size().y + 10.0), at + vec2(long.max(words.size().x) + 6.0, 5.0));
        ui.painter().rect_filled(back, 6.0, look.surface.gamma_multiply(0.92));
        ui.painter().galley(at - vec2(-2.0, words.size().y + 7.0), words, look.ink);
        ui.painter().line_segment([at, at + vec2(long, 0.0)], Stroke::new(3.0, look.ink));
        for end in [at, at + vec2(long, 0.0)] {
            ui.painter().line_segment([end, end - vec2(0.0, 7.0)], Stroke::new(3.0, look.ink));
        }
        if let Some(trouble) = self.map.pieces.trouble {
            let words = ui.painter().layout(trouble.to_owned(), look.bold(17.0), look.on_alert, inside.width() - size - 60.0);
            let rect = Rect::from_min_size(inside.min + vec2(10.0, 10.0), words.size() + vec2(20.0, 14.0));
            ui.painter().rect_filled(rect, 8.0, look.alert);
            let said = ui.interact(rect, Id::unique("trouble with the map"), Sense::hover());
            said.widget_info(|| WidgetInfo::labeled(Role::Label, true, trouble));
            ui.painter().galley(rect.min + vec2(10.0, 7.0), words, look.on_alert);
        }
    }

    /// What somebody who can't see the map is told of it.
    fn tell_of_map(&mut self, response: &Response, glass: &Glass) {
        let middle = Spot::from_flat(glass.centre);
        let come = self.map.pieces.come;
        let stale = self.map.here.as_ref().is_none_or(|(spot, when, _)| *spot != middle || *when != come);
        // Looking it up takes a moment, so it waits until the map is still.
        if stale && !response.dragged() {
            let name = self.map.name_of(middle);
            self.map.here = Some((middle, come, name));
        }
        // The pop-up may have opened before the streets there had come.
        if let Some(place) = self.map.chosen.as_ref().filter(|place| !self.sheets.is_empty() && place.name.starts_with("A place ")).map(|place| place.spot) {
            let name = self.map.name_of(place);
            if let Some(chosen) = &mut self.map.chosen {
                chosen.name = name;
            }
        }
        let here = self.map.here.as_ref().map_or("", |(_, _, name)| name.as_str());
        let wide = distance(glass.under(glass.area.left_center()).to(glass.under(glass.area.right_center())));
        let label = format!("Map. In the middle: {here}. It shows {wide} from side to side. The arrows move it, plus and minus come closer and go further away, and Enter chooses the middle.");
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &label));
        if response.has_focus() {
            response.ctx.accesskit_node_builder(response.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
    }

    // ---- Beside it --------------------------------------------------------

    fn beside_map(&mut self, ui: &mut Ui) {
        let look = self.look;
        const TABS: [(Tab, &str); 4] = [(Tab::Plan, "Plan"), (Tab::Places, "Saved"), (Tab::Near, "Near"), (Tab::History, "History")];
        let choices = TABS.map(|(tab, name)| (name, self.map.tab == tab));
        if let Some(index) = widgets::segments(ui, &look, Role::Tab, &choices) {
            self.map.tab = TABS[index].0;
            self.list_page = 0;
        }
        match self.map.tab {
            Tab::Plan => self.plan_tab(ui),
            Tab::Places => self.places_tab(ui),
            Tab::Near => self.near_tab(ui),
            Tab::History => self.history_tab(ui),
        }
    }

    fn plan_tab(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let choices = How::ALL.map(|how| (how.name(), self.map.atlas.plan.how == how));
        if let Some(index) = widgets::segments(ui, &look, Role::RadioButton, &choices) {
            let how = How::ALL[index];
            let plan = &mut self.map.atlas.plan;
            if how != plan.how {
                // A line of one's own has many points, which are not places to stop at.
                if plan.how == How::Own && plan.stops.len() > 2 {
                    plan.stops = [plan.stops.first(), plan.stops.last()].into_iter().flatten().cloned().collect();
                }
                plan.how = how;
                self.map.pressing = None;
                self.map.plan_changed();
            }
            if how == How::Own {
                self.map.pressing = Some(Pressing::Draw);
                self.say("Press the map along your way. Each press goes on from the last.");
            }
        }
        let plan = self.map.atlas.plan.clone();
        let mut open = None;
        let mut look_for = None;
        widgets::panel(ui, &look, |ui| {
            ui.set_width(ui.available_width());
            if plan.how == How::Own {
                let count = plan.stops.len();
                widgets::ink(ui, &look, &match count { 0 => "Nothing is drawn yet.".to_owned(), 1 => "It starts where you pressed.".to_owned(), _ => format!("Drawn with {count} presses.") }, 19.0, false);
                ui.horizontal_wrapped(|ui| {
                    if self.map.pressing != Some(Pressing::Draw) && widgets::small(ui, &look, if count == 0 { "Start drawing" } else { "Go on drawing" }, look.accent, look.on_accent).clicked() {
                        self.map.pressing = Some(Pressing::Draw);
                    }
                    if count > 0 && widgets::small(ui, &look, "Undo the last press", look.navigation, look.on_dark).clicked() {
                        self.map.atlas.plan.stops.pop();
                        self.map.plan_changed();
                    }
                });
                return;
            }
            // Room is kept for what is always shown: where from and where to.
            let count = plan.stops.len().max(2);
            let rows = layout::rows_that_fit(ui, 62.0 * look.scale, 2, 120.0 * look.scale).min(count);
            let pages = count.div_ceil(rows);
            self.list_page = self.list_page.min(pages - 1);
            for index in (self.list_page * rows..count).take(rows) {
                let what = if index == 0 { "From" } else if index + 1 == count { "To" } else { "Stopping at" };
                match plan.stops.get(index) {
                    Some(stop) => {
                        if widgets::row(ui, &look, Icon::Pin, &format!("{}. {}", letter(index), short(&stop.name)), what, "Change").clicked() {
                            open = Some(index);
                        }
                    }
                    None => {
                        let (title, about) = if index == 0 { ("Where from?", "Where you set off") } else { ("Where to?", "Where you are going") };
                        if widgets::row(ui, &look, Icon::Add, title, about, "Choose").clicked() {
                            look_for = Some(Purpose::Stop(index));
                        }
                    }
                }
            }
            if pages > 1 && widgets::small(ui, &look, "More of the stops", look.navigation, look.on_dark).clicked() {
                self.list_page = (self.list_page + 1) % pages;
            }
            if plan.is_ready() {
                ui.horizontal_wrapped(|ui| {
                    if plan.stops.len() < plan.most() && widgets::small(ui, &look, "Add a stop", look.navigation, look.on_dark).clicked() {
                        look_for = Some(Purpose::Between);
                    }
                    if widgets::small(ui, &look, "The way back", look.navigation, look.on_dark).clicked() {
                        self.map.atlas.plan.stops.reverse();
                        self.map.plan_changed();
                        self.say("Turned round. This is the way back.");
                    }
                });
            }
        });
        if let Some(index) = open {
            self.open_sheet(Sheet::MapStop(index));
        }
        if let Some(purpose) = look_for {
            self.look_for_place(purpose);
        }
        if plan.is_ready() {
            self.about_plan(ui, &plan, &ctx);
        }
        if !plan.stops.is_empty() && widgets::small(ui, &look, "Start again with a new journey", look.surface, look.ink).clicked() {
            let kept = plan.id != 0;
            self.map.atlas.plan = Journey { how: plan.how, ..Journey::default() };
            self.map.pressing = None;
            self.map.plan_changed();
            self.say(if kept { "Ready for a new journey. The last one is under Saved." } else { "Ready for a new journey." });
        }
    }

    fn about_plan(&mut self, ui: &mut Ui, plan: &Journey, ctx: &Context) {
        let look = self.look;
        widgets::panel(ui, &look, |ui| {
            ui.set_width(ui.available_width());
            match (&plan.way, self.map.trouble) {
                (Some(way), _) => {
                    let (long, time) = (distance(way.metres), how_long(way.seconds));
                    widgets::ink(ui, &look, &long, 26.0, true);
                    widgets::ink(ui, &look, &if plan.how == How::Own { format!("{time} on foot") } else if plan.how == How::Drive { format!("{time}, without traffic") } else { time }, 20.0, false);
                }
                (None, Some(trouble)) => {
                    widgets::ink(ui, &look, trouble, 19.0, true);
                    if widgets::small(ui, &look, "Try again", look.accent, look.on_accent).clicked() {
                        self.map.trouble = None;
                    }
                }
                (None, None) if plan.how == How::Ride => {
                    widgets::ink(ui, &look, "Buses and trains change from day to day, so their times are on a website.", 19.0, false);
                    if widgets::small(ui, &look, "Find the times", look.accent, look.on_accent).clicked() {
                        self.open_sheet(Sheet::MapTimes);
                    }
                }
                (None, None) => widgets::ink(ui, &look, "I am finding the way…", 20.0, true),
            }
            if !plan.note.trim().is_empty() {
                widgets::ink(ui, &look, &format!("Note: {}", plan.note.trim()), 18.0, false);
            }
            ui.horizontal_wrapped(|ui| {
                if plan.way.as_ref().is_some_and(|way| !way.steps.is_empty()) && widgets::small(ui, &look, "Step by step", look.accent, look.on_accent).clicked() {
                    self.open_step(self.map.step);
                    self.open_sheet(Sheet::MapSteps);
                }
                if widgets::small(ui, &look, if plan.id == 0 { "Keep it" } else { "Notes and days" }, look.navigation, look.on_dark).clicked() {
                    self.map.journey = plan.clone();
                    self.map.journey.name = plan.title();
                    self.map.days = None;
                    self.open_sheet(Sheet::MapJourney);
                }
                if widgets::small(ui, &look, "Print", look.navigation, look.on_dark).clicked() {
                    self.print_plan(plan, ctx);
                }
                if widgets::small_with(ui, &look, Some(Icon::Speaker), "Read it to me", look.navigation, look.on_dark).clicked() {
                    let said = plan.said();
                    self.read_aloud(&said);
                    self.show(said);
                }
            });
        });
    }

    fn print_plan(&mut self, plan: &Journey, ctx: &Context) {
        let mut words = vec![Paragraph { text: plan.title(), heading: true, cells: Vec::new() }];
        let plain = |text: String| Paragraph { text, heading: false, cells: Vec::new() };
        words.extend(plan.length().map(plain));
        if plan.how != How::Own {
            words.extend(plan.stops.iter().enumerate().map(|(index, stop)| plain(format!("{}. {}", letter(index), stop.name))));
        }
        words.extend(Some(plan.note.trim()).filter(|note| !note.is_empty()).map(|note| plain(format!("Note: {note}"))));
        let steps = plan.way.iter().flat_map(|way| &way.steps);
        let mut rows: Vec<Paragraph> = steps.enumerate().map(|(index, step)| Paragraph::row(vec![(index + 1).to_string(), step.words.clone(), if step.metres < 10.0 { String::new() } else { distance(step.metres) }], false)).collect();
        if !rows.is_empty() {
            rows.insert(0, Paragraph::row(["Step", "What to do", "Then go on for"].map(String::from).to_vec(), true));
        }
        words.append(&mut rows);
        words.push(plain(format!("The way is from OpenStreetMap. {}. Please follow the signs where they differ.", maps::CREDIT)));
        self.print(Icon::Map, "Map", &plan.title(), Source::Words(words), ctx);
    }

    /// The user's own places, and the journeys that were kept.
    fn places_tab(&mut self, ui: &mut Ui) {
        let look = self.look;
        let mut rows: Vec<(Icon, String, String, Been)> = Vec::new();
        for mark in &self.map.atlas.marks {
            rows.push((sort_icon(mark.sort), mark.name.clone(), if mark.note.trim().is_empty() { mark.sort.name().to_owned() } else { mark.note.replace('\n', " ") }, Been::Mark(mark.id)));
        }
        for journey in &self.map.atlas.journeys {
            rows.push((Icon::Map, journey.title(), journey.length().unwrap_or_else(|| journey.how.name().to_owned()), Been::Journey(journey.id)));
        }
        let open = self.map_rows(ui, "Nothing is saved yet. Press the map, or find a place, to keep it here with a note.", &rows);
        if let Some(open) = open {
            self.open_been(&open);
        }
        if widgets::small(ui, &look, "Keep a new place", look.navigation, look.on_dark).clicked() {
            self.look_for_place(Purpose::Look);
        }
    }

    fn history_tab(&mut self, ui: &mut Ui) {
        let look = self.look;
        let atlas = &self.map.atlas;
        let rows: Vec<_> = atlas.history().into_iter().filter_map(|(day, been_)| {
            let (icon, name) = match &been_ {
                Been::Journey(id) => (Icon::Map, atlas.journey(*id)?.title()),
                Been::Mark(id) => atlas.mark(*id).map(|mark| (sort_icon(mark.sort), mark.name.clone()))?,
            };
            Some((icon, name, been(day), been_))
        }).collect();
        let open = self.map_rows(ui, "Everywhere you have been will be here. Keep a place or a journey, then say which days you went.", &rows);
        if let Some(open) = open {
            self.open_been(&open);
        }
        if widgets::small(ui, &look, "Write down somewhere I have been", look.navigation, look.on_dark).clicked() {
            self.look_for_place(Purpose::Look);
        }
    }

    fn map_rows(&mut self, ui: &mut Ui, empty: &str, all: &[(Icon, String, String, Been)]) -> Option<Been> {
        let look = self.look;
        let mut open = None;
        widgets::panel(ui, &look, |ui| {
            ui.set_width(ui.available_width());
            if all.is_empty() {
                return widgets::ink(ui, &look, empty, 19.0, false);
            }
            let rows = layout::rows_that_fit(ui, 62.0 * look.scale, 3, 140.0 * look.scale);
            let pages = all.len().div_ceil(rows);
            self.list_page = self.list_page.min(pages - 1);
            for (icon, title, about, been) in all.iter().skip(self.list_page * rows).take(rows) {
                if widgets::row_with(ui, &look, *icon, title, about, "Open", false).clicked() {
                    open = Some(been.clone());
                }
            }
            if pages > 1 && widgets::small(ui, &look, &format!("More ({} of {pages})", self.list_page + 1), look.navigation, look.on_dark).clicked() {
                self.list_page = (self.list_page + 1) % pages;
            }
        });
        open
    }

    fn open_been(&mut self, been: &Been) {
        match been {
            Been::Journey(id) => self.open_journey(*id),
            Been::Mark(id) => {
                let Some(mark) = self.map.atlas.mark(*id) else { return };
                let place = Stop { name: mark.name.clone(), spot: mark.spot };
                if let Some(sight) = &mut self.map.sight {
                    sight.show(place.spot, 16);
                }
                self.map.chosen = Some(place);
                self.open_sheet(Sheet::MapSpot);
            }
        }
    }

    fn near_tab(&mut self, ui: &mut Ui) {
        let look = self.look;
        let subject = self.map.subject;
        let choices = Subject::ALL.map(|one| (one.name(), one == subject));
        if let Some(index) = widgets::segments(ui, &look, Role::RadioButton, &choices) {
            self.map.subject = Subject::ALL[index];
            self.list_page = 0;
        }
        let Some(middle) = self.map.sight.as_ref().map(Sight::spot) else { return };
        let (subject, come) = (self.map.subject, self.map.pieces.come);
        let known = self.map.near.as_ref().is_some_and(|(spot, of, when, _)| (*spot, *of, *when) == (middle, subject, come));
        if !known && !ui.input(|i| i.pointer.is_decidedly_dragging()) {
            let around = around(middle);
            let found = companion_map::near(self.map.pieces.all().filter(|(key, _)| around.contains(key)), middle, NEARBY, subject);
            self.map.near = Some((middle, subject, come, found));
        }
        let found = self.map.near.as_ref().map(|near| near.3.clone()).unwrap_or_default();
        let mut open = None;
        widgets::panel(ui, &look, |ui| {
            ui.set_width(ui.available_width());
            if found.is_empty() {
                let text = if self.map.pieces.is_busy() { "I am looking…".to_owned() } else { format!("The map shows none within {} of its middle. Move the map to look somewhere else.", distance(NEARBY)) };
                return widgets::ink(ui, &look, &text, 19.0, false);
            }
            let rows = layout::rows_that_fit(ui, 62.0 * look.scale, 3, 90.0 * look.scale);
            let pages = found.len().div_ceil(rows);
            self.list_page = self.list_page.min(pages - 1);
            for (away, near) in found.iter().skip(self.list_page * rows).take(rows) {
                let (title, what) = if near.name.is_empty() { (near.what.to_owned(), String::new()) } else { (near.name.clone(), format!("{}, ", near.what)) };
                let about = format!("{what}{} {}", distance(*away), middle.way_to(near.spot));
                if widgets::row_with(ui, &look, Icon::Pin, &title, &about, "Show", false).clicked() {
                    open = Some(Stop { name: title, spot: near.spot });
                }
            }
            if pages > 1 && widgets::small(ui, &look, &format!("Further away ({} of {pages})", self.list_page + 1), look.navigation, look.on_dark).clicked() {
                self.list_page = (self.list_page + 1) % pages;
            }
        });
        if let Some(place) = open {
            self.say(format!("{}.", place.name));
            self.map.chosen = Some(place);
            self.open_sheet(Sheet::MapSpot);
        }
    }

    // ---- The pop-ups ------------------------------------------------------

    pub fn map_find_title(&self) -> &'static str {
        match self.map.purpose {
            Purpose::Look => "Find a place",
            Purpose::Stop(0) => "Where do you set off?",
            Purpose::Stop(_) => "Where would you like to go?",
            Purpose::Between => "Where would you like to stop?",
        }
    }

    pub fn map_find_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut typed = std::mem::take(&mut self.map.typed);
        let asked = widgets::ask_line(ui, &look, "A town, a road, a postcode or a name", "Search", &mut typed);
        self.map.typed = typed;
        if asked {
            self.find_on_map(false, &ctx);
        }
        let mut chosen = None;
        for place in self.map.found.iter().take(8) {
            let (title, about) = place.name.split_once(',').unwrap_or((&place.name, ""));
            let own = self.map.atlas.marks.iter().any(|mark| mark.spot == place.spot);
            let about = if own { "Your own place" } else if about.is_empty() { "A town or city" } else { about.trim() };
            if widgets::row(ui, &look, Icon::Pin, title, about, "Choose").clicked() {
                chosen = Some(place.clone());
            }
        }
        if self.map.looking.is_some() {
            widgets::words(ui, &look, "I am looking…");
        }
        if let Some(why) = self.map.not_found {
            wrong(ui, &look, why);
        }
        let purpose = self.map.purpose;
        ui.horizontal_wrapped(|ui| {
            if self.map.looking.is_none() && !self.map.found.is_empty() && !self.map.typed.trim().is_empty() && widgets::button(ui, &look, None, "None of these. Look further", Style::Plain).clicked() {
                self.find_on_map(true, &ctx);
            }
            if purpose != Purpose::Look && widgets::button(ui, &look, Some(Icon::Map), "Show it on the map myself", Style::Plain).clicked() {
                self.close_sheets(&ctx);
                self.map.pressing = Some(Pressing::Choose(purpose));
                self.say("Press the place on the map.");
            }
        });
        // The user's own places, for when nothing is typed yet.
        if self.map.found.is_empty() && self.map.looking.is_none() {
            let mine: Vec<Stop> = self.map.atlas.marks.iter().take(5).map(|mark| Stop { name: mark.name.clone(), spot: mark.spot }).collect();
            if !mine.is_empty() {
                widgets::subheading(ui, &look, "Your own places");
            }
            for place in mine {
                if widgets::row(ui, &look, Icon::Pin, &place.name, "", "Choose").clicked() {
                    chosen = Some(place);
                }
            }
        }
        widgets::words(ui, &look, "What you type is looked up on this computer first, and then sent to OpenStreetMap, without your name.");
        if let Some(place) = chosen {
            self.use_place(place, purpose, &ctx);
        }
    }

    pub fn map_spot_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(place) = self.map.chosen.clone() else { return };
        let mark = self.map.atlas.marks.iter().find(|mark| mark.spot == place.spot).cloned();
        let home = self.map.atlas.marks.iter().find(|mark| mark.sort == Sort::Home && mark.spot != place.spot).map(|mark| mark.spot);
        widgets::panel(ui, &look, |ui| {
            ui.set_width(ui.available_width());
            if place.name.contains(',') {
                widgets::ink(ui, &look, &place.name, 19.0, false);
            }
            if let Some(home) = home {
                widgets::ink(ui, &look, &format!("{} {} of your home, in a straight line.", distance(home.to(place.spot)), home.way_to(place.spot)), 19.0, false);
            }
            if let Some(mark) = &mark {
                if !mark.note.trim().is_empty() {
                    widgets::ink(ui, &look, mark.note.trim(), 21.0, false);
                }
                if let Some(day) = mark.went.last() {
                    widgets::ink(ui, &look, &format!("You were here on {}.", been(*day)), 19.0, false);
                }
            } else if home.is_none() && !place.name.contains(',') {
                widgets::ink(ui, &look, "What would you like to do here?", 20.0, false);
            }
        });
        let count = if self.map.atlas.plan.how == How::Own { 0 } else { self.map.atlas.plan.stops.len() };
        let mut purpose = None;
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Go here", Style::Main).clicked() {
                purpose = Some(Purpose::Stop(count.saturating_sub(1).max(1)));
            }
            if widgets::button(ui, &look, None, "Set off from here", Style::Plain).clicked() {
                purpose = Some(Purpose::Stop(0));
            }
            if count > 1 && count < Journey::MOST_STOPS && widgets::button(ui, &look, None, "Stop here on the way", Style::Plain).clicked() {
                purpose = Some(Purpose::Between);
            }
            if widgets::button(ui, &look, Some(Icon::Pin), if mark.is_some() { "Notes and days" } else { "Keep it with a note" }, Style::Plain).clicked() {
                self.map.form = mark.clone().unwrap_or_else(|| Mark { name: if place.name.starts_with("A place ") { String::new() } else { short(&place.name).to_owned() }, spot: place.spot, ..Mark::default() });
                self.map.wrong = None;
                self.map.days = None;
                self.open_sheet(Sheet::MapMark);
            }
            if widgets::button(ui, &look, None, "What is near here?", Style::Plain).clicked() {
                if let Some(sight) = &mut self.map.sight {
                    sight.show(place.spot, 16);
                }
                self.map.tab = Tab::Near;
                self.list_page = 0;
                self.close_sheets(&ctx);
                self.say("Choose what you are looking for.");
            }
        });
        if let Some(purpose) = purpose {
            self.use_place(place, purpose, &ctx);
        }
    }

    pub fn map_mark_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width() - 4.0;
        if widgets::wording(ui, &look, "What do you call it?", &mut self.map.form.name, width, true).changed() {
            self.map.wrong = None;
        }
        widgets::wording(ui, &look, "Your note, such as where to park or who you met", &mut self.map.form.note, width, true);
        ui.label(egui::RichText::new("What kind of place is it?").font(look.bold(20.0)).color(look.on_dark));
        let choices = Sort::ALL.map(|sort| (sort.name(), self.map.form.sort == sort));
        if let Some(index) = widgets::segments(ui, &look, Role::RadioButton, &choices) {
            self.map.form.sort = Sort::ALL[index];
        }
        days_gone(ui, &look, "Days you went here:", &mut self.map.form.went, &mut self.map.days);
        if let Some(why) = self.map.wrong {
            wrong(ui, &look, why);
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                self.keep_mark(&ctx);
            }
            if widgets::button(ui, &look, None, "It is in the wrong place", Style::Outline).clicked() {
                self.close_sheets(&ctx);
                self.map.pressing = Some(Pressing::Move);
                self.say("Press the map where it really is.");
            }
            if self.map.form.id != 0 && widgets::button(ui, &look, None, "Take it off the map", Style::Outline).clicked() {
                let name = self.map.form.name.clone();
                self.forget_on_map(self.map.form.id, &name, &ctx);
            }
        });
    }

    fn forget_on_map(&mut self, id: u64, name: &str, ctx: &Context) {
        self.map.atlas.forget(id);
        if self.keep_map_or_say() {
            // What was typed stays in the form, so saving it again puts it back.
            (self.map.form.id, self.map.journey.id) = (0, 0);
            self.close_sheets(ctx);
            self.say(format!("{name} is no longer saved."));
        }
    }

    pub fn map_stop_sheet(&mut self, ui: &mut Ui, index: usize) {
        let look = self.look;
        let Some(stop) = self.map.atlas.plan.stops.get(index).cloned() else {
            self.sheets.retain(|sheet| *sheet != Sheet::MapStop(index));
            return;
        };
        widgets::panel(ui, &look, |ui| {
            ui.set_width(ui.available_width());
            widgets::ink(ui, &look, &stop.name, 20.0, false);
        });
        let count = self.map.atlas.plan.stops.len();
        let mut moved = None;
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Choose another place", Style::Main).clicked() {
                self.look_for_place(Purpose::Stop(index));
            }
            if index > 0 && widgets::button(ui, &look, None, "Go there earlier", Style::Plain).clicked() {
                moved = Some(index - 1);
            }
            if index + 1 < count && widgets::button(ui, &look, None, "Go there later", Style::Plain).clicked() {
                moved = Some(index + 1);
            }
            if widgets::button(ui, &look, None, "Show it", Style::Plain).clicked() {
                if let Some(sight) = &mut self.map.sight {
                    sight.show(stop.spot, 16);
                }
                self.sheets.clear();
            }
            if widgets::button(ui, &look, None, "Take it out", Style::Outline).clicked() {
                self.map.atlas.plan.stops.remove(index);
                self.map.plan_changed();
                self.sheets.clear();
                self.say(format!("{} is no longer in the journey.", short(&stop.name)));
            }
        });
        if let Some(to) = moved {
            self.map.atlas.plan.stops.swap(index, to);
            self.map.plan_changed();
            self.sheets.retain(|sheet| *sheet != Sheet::MapStop(index));
            self.open_sheet(Sheet::MapStop(to));
            self.say(format!("{} is now {}.", short(&stop.name), letter(to)));
        }
    }

    pub fn map_journey_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width() - 4.0;
        widgets::wording(ui, &look, "What do you call it?", &mut self.map.journey.name, width, true);
        widgets::wording(ui, &look, "Your note, such as times, tickets or where to stop for tea", &mut self.map.journey.note, width, true);
        days_gone(ui, &look, "Days you went:", &mut self.map.journey.went, &mut self.map.days);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                self.keep_journey(&ctx);
            }
            if self.map.journey.id != 0 && widgets::button(ui, &look, None, "Take it off my list", Style::Outline).clicked() {
                let name = self.map.journey.title();
                self.forget_on_map(self.map.journey.id, &name, &ctx);
            }
        });
    }

    /// Shows the map there as well, for when the pop-up is closed.
    fn open_step(&mut self, step: usize) {
        let Some(way) = &self.map.atlas.plan.way else { return };
        self.map.step = step.min(way.steps.len().saturating_sub(1));
        if let (Some(step), Some(sight)) = (way.steps.get(self.map.step), &mut self.map.sight) {
            sight.show(step.spot, 17);
            let said = step.said();
            self.say(said);
        }
    }

    pub fn map_steps_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let steps = self.map.atlas.plan.way.as_ref().map(|way| way.steps.clone()).unwrap_or_default();
        let Some(step) = steps.get(self.map.step) else { return widgets::words(ui, &look, "There are no steps for this way.") };
        widgets::panel(ui, &look, |ui| {
            ui.set_width(ui.available_width());
            widgets::ink(ui, &look, &format!("Step {} of {}", self.map.step + 1, steps.len()), 19.0, false);
            widgets::ink(ui, &look, &step.words, 30.0, true);
            if step.metres >= 10.0 {
                widgets::ink(ui, &look, &format!("Then go on for {}.", distance(step.metres)), 23.0, false);
            }
        });
        let mut to = None;
        ui.horizontal_wrapped(|ui| {
            if self.map.step + 1 < steps.len() && widgets::button(ui, &look, None, "Next step", Style::Main).clicked() {
                to = Some(self.map.step + 1);
            }
            if self.map.step > 0 && widgets::button(ui, &look, None, "Step before", Style::Plain).clicked() {
                to = Some(self.map.step - 1);
            }
            if widgets::button(ui, &look, Some(Icon::Speaker), "Say it again", Style::Outline).clicked() {
                self.read_aloud(&step.said());
            }
        });
        widgets::words(ui, &look, "This is for planning before you go. This computer does not know where you are, and please never use it while you drive.");
        if let Some(to) = to {
            self.open_step(to);
        }
    }

    pub fn map_times_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(times) = self.map.atlas.plan.times() else { return widgets::words(ui, &look, "Choose where from and where to first.") };
        widgets::words(ui, &look, "These open in SafeSerf. When you know the times, press Keep it and write them in the note.");
        let choices = [
            ("Google Maps", "Shows this journey. Google is told where it starts and ends.", times.as_str()),
            ("Traveline", "Buses and trains in Britain. You type the places yourself.", "https://www.traveline.info/"),
            ("National Rail", "Train times and tickets. You type the stations yourself.", "https://www.nationalrail.co.uk/"),
        ];
        let tiles = choices.map(|(title, about, _)| layout::Tile { icon: Some(Icon::Globe), title, about, kind: layout::Kind::Open });
        if let Some(index) = layout::tiles(ui, &look, 230.0, 3, &tiles) {
            self.visit(choices[index].2, &ctx);
        }
    }
}

/// The pieces that hold everything near a spot.
fn around(spot: Spot) -> Vec<Key> {
    let across = f64::from(1u32 << DEEPEST);
    let [x, y] = spot.flat();
    let reach = NEARBY / (40_075_017.0 * spot.north.to_radians().cos());
    let mut keys = vec![map::square(spot, DEEPEST)];
    for (left, up) in [(-reach, -reach), (reach, -reach), (-reach, reach), (reach, reach)] {
        let edge = |at: f64| ((at.clamp(0.0, 1.0) * across) as u32).min((1 << DEEPEST) - 1);
        let key = Key { z: DEEPEST, x: edge(x + left), y: edge(y + up) };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_a_round_number() {
        for (metres, said) in [(5.0, "10 yards"), (100.0, "100 yards"), (900.0, "500 yards"), (1700.0, "1 mile"), (9000.0, "5 miles"), (70_000.0, "20 miles"), (900_000.0, "500 miles")] {
            assert_eq!(scale_bar(metres).1, said, "{metres}");
        }
    }

    #[test]
    fn the_map_is_covered_and_presses_come_back() {
        let mut sight = Sight { centre: [0.5; 2], zoom: 0.0, target: FURTHEST, hold: Vec2::ZERO, size: vec2(700.0, 500.0), wheel: 0.0 };
        let york = Spot::new(53.9583, -1.0803);
        sight.show(york, 15);
        let area = Rect::from_min_size(pos2(300.0, 100.0), sight.size);
        let glass = Glass::new(area, &sight);
        let keys = glass.squares(15);
        assert!(keys.len() <= 6 && keys[0] == map::square(york, 15), "{keys:?}");
        for corner in [area.min, area.max, area.right_top(), area.left_bottom()] {
            assert!(keys.iter().any(|key| glass.square(*key).expand(0.01).contains(corner)));
        }
        let under = glass.under(pos2(410.0, 180.0));
        assert!((glass.at(under.flat()) - pos2(410.0, 180.0)).length() < 0.01);
        assert!((2..=4).contains(&around(york).len()));
    }
}
