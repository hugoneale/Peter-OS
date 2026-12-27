//! Music and films: what there is, and what is on. Every control has a sign and
//! a word, and nothing has to be pressed quickly or held down.

use crate::{
    app::App,
    layout::{self, Tile},
    pages::money::pick,
    player::{BACK, ON, Rest, Tab, about, mix},
    sheets::Sheet,
    theme::Look,
    typing::{self, Line},
    widgets::{self, Icon, Style},
};
use companion_core::{
    files::{Item, Kind},
    player::{clock, said},
};
use companion_platform::DeviceKind;
use eframe::egui::{self, Align2, Color32, Context, Id, Key, Painter, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Sign {
    Play,
    Pause,
    Back,
    On,
    Before,
    Next,
    Larger,
    Smaller,
    None,
}

impl Sign {
    fn paint(self, painter: &Painter, area: Rect, ink: Color32) {
        let area = Rect::from_center_size(area.center(), Vec2::splat(area.height().min(area.width())));
        let arrow = |from: f32, to: f32| {
            let across = |part: f32| area.left() + area.width() * part;
            painter.add(egui::Shape::convex_polygon(vec![pos2(across(from), area.top()), pos2(across(to), area.center().y), pos2(across(from), area.bottom())], ink, Stroke::NONE));
        };
        let bar = |at: f32, wide: f32| painter.rect_filled(Rect::from_min_size(pos2(area.left() + area.width() * at, area.top()), vec2(area.width() * wide, area.height())), 2.0, ink);
        match self {
            Self::Play => arrow(0.12, 0.95),
            Self::Pause => {
                bar(0.12, 0.28);
                bar(0.6, 0.28);
            }
            Self::Back => {
                arrow(0.5, 0.0);
                arrow(1.0, 0.5);
            }
            Self::On => {
                arrow(0.0, 0.5);
                arrow(0.5, 1.0);
            }
            Self::Before => {
                bar(0.05, 0.16);
                arrow(0.95, 0.25);
            }
            Self::Next => {
                arrow(0.05, 0.75);
                bar(0.79, 0.16);
            }
            Self::Larger | Self::Smaller => {
                let area = if self == Self::Larger { area } else { area.shrink(area.width() * 0.2) };
                painter.rect_stroke(area, 3.0, Stroke::new(3.5, ink), StrokeKind::Inside);
            }
            Self::None => {}
        }
    }
}

/// A large control with a sign above its word. `on` is for one that is either on or off.
pub fn knob(ui: &mut Ui, look: &Look, sign: Sign, label: &str, size: Vec2, main: bool, on: Option<bool>) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| match on {
        Some(on) => WidgetInfo::selected(Role::CheckBox, enabled, on, label),
        None => WidgetInfo::labeled(Role::Button, enabled, label),
    });
    let fill = if main || on == Some(true) { look.accent } else { look.surface };
    let ink = if main || on == Some(true) { look.on_accent } else { look.ink };
    let ink = if enabled { ink } else { ink.gamma_multiply(0.45) };
    let fill = if enabled { widgets::shade(fill, &response) } else { fill.gamma_multiply(0.6) };
    ui.painter().rect(rect, 14.0, fill, look.press_edge(), StrokeKind::Inside);
    let words = on.map_or_else(|| label.to_owned(), |on| format!("{label}: {}", if on { "On" } else { "Off" }));
    // Very large writing gives way a little, so that all of the word is there.
    let tall = sign != Sign::None && size.y >= 76.0;
    let room = if tall { size - vec2(12.0, size.y * 0.45 + 12.0) } else { size - vec2(if sign == Sign::None { 16.0 } else { 58.0 }, 8.0) };
    let mut letters = 20.0;
    let galley = loop {
        let galley = ui.painter().layout(words.clone(), look.bold(letters), ink, room.x);
        if letters * look.scale < 13.0 || galley.size().y <= room.y && galley.size().x <= room.x && galley.rows.iter().all(|row| row.ends_with_newline || !row.text().is_empty()) && !broken(&galley) {
            break galley;
        }
        letters -= 1.5;
    };
    if tall {
        let height = size.y * if main { 0.42 } else { 0.32 };
        let top = rect.top() + (size.y - height - galley.size().y - 8.0) / 2.0;
        sign.paint(ui.painter(), Rect::from_center_size(pos2(rect.center().x, top + height / 2.0), Vec2::splat(height)), ink);
        ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, top + height + 8.0), galley, ink);
    } else if sign == Sign::None {
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    } else {
        sign.paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 28.0, rect.center().y), Vec2::splat(22.0)), ink);
        ui.painter().galley(pos2(rect.left() + 48.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    widgets::focus_ring(ui, look, &response, 14.0);
    response
}

/// Whether a line ends in the middle of a word.
fn broken(galley: &egui::Galley) -> bool {
    galley.rows.iter().take(galley.rows.len().saturating_sub(1)).any(|row| !row.text().ends_with([' ', '-']))
}

/// Words over a picture, on a dark strip so they can be read on any film.
fn caption(painter: &Painter, look: &Look, area: Rect, text: &str, size: f32) {
    if text.is_empty() {
        return;
    }
    let mut letters = 28.0 * size * (area.width() / 900.0).clamp(0.7, 1.5);
    let galley = loop {
        let galley = painter.layout(text.to_owned(), look.bold(letters / look.scale.sqrt()), Color32::WHITE, area.width() * 0.88);
        if galley.size().y < area.height() * 0.5 || letters < 16.0 {
            break galley;
        }
        letters *= 0.9;
    };
    let box_ = Rect::from_center_size(pos2(area.center().x, area.bottom() - 14.0 - galley.size().y / 2.0), galley.size() + vec2(28.0, 12.0));
    painter.rect_filled(box_, 6.0, Color32::from_black_alpha(215));
    // Each line is in the middle, under the one before.
    let mut top = box_.top() + 6.0;
    for line in galley.rows.iter() {
        let words = painter.layout_no_wrap(line.text().trim().to_owned(), look.bold(letters / look.scale.sqrt()), Color32::WHITE);
        painter.galley(pos2(area.center().x - words.size().x / 2.0, top), words, Color32::WHITE);
        top += line.height();
    }
}

fn fitted(area: Rect, picture: Vec2) -> Rect {
    Rect::from_center_size(area.center(), picture * (area.width() / picture.x).min(area.height() / picture.y))
}

fn all_of_it() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

struct Album {
    name: String,
    songs: Vec<PathBuf>,
}

fn albums(items: &[&Item]) -> Vec<Album> {
    let mut all: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for item in items {
        all.entry(item.path.parent().unwrap_or(Path::new("")).into()).or_default().push(item.path.clone());
    }
    all.into_iter()
        .map(|(folder, mut songs)| {
            songs.sort();
            Album { name: folder.file_name().unwrap_or_default().to_string_lossy().into_owned(), songs }
        })
        .collect()
}

impl App {
    pub fn player_page(&mut self, ui: &mut Ui) {
        if self.player.open && self.player.on.is_some() { self.now_playing(ui) } else { self.player_list(ui) }
    }

    // ---- What there is --------------------------------------------------------

    fn player_list(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::heading(ui, &look, "Music and films");
        let films = self.files.iter().filter(|item| item.kind == Kind::Film).count();
        let music = self.files.iter().filter(|item| item.kind == Kind::Music).count();
        let unfinished: Vec<PathBuf> = self.player.kept.unfinished().into_iter().map(|(path, _)| path.clone()).collect();
        let discs: Vec<_> = self.devices.list.iter().filter(|device| matches!(device.kind, DeviceKind::MusicDisc | DeviceKind::Disc)).cloned().collect();
        let tiles: Vec<Tile> = discs.iter().map(|disc| Tile { icon: Some(Icon::Disc), title: &disc.name, about: if disc.kind == DeviceKind::MusicDisc { "Music disc in the computer" } else { "Disc in the computer" }, kind: layout::Kind::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 280.0, 3, &tiles) {
            let ctx = ui.ctx().clone();
            self.open_device(&discs[index], &ctx);
        }
        self.copy_panel(ui);
        if films + music + unfinished.len() == 0 {
            widgets::words(ui, &look, if self.is_looking_for_files() { "Looking for your music and films…" } else if !discs.is_empty() { "Press the disc to see what is on it. Music and films on this computer show here as well, once there are some." } else { "Nothing is here yet. Music and films show here by themselves when they are in your Music, Videos or Downloads folder. They can also be played straight from a stick or a disc, in My Files." });
            return;
        }
        if films == 0 && self.player.tab == Tab::Films || self.player.tab == Tab::Unfinished && unfinished.is_empty() {
            self.player.tab = if films == 0 { Tab::Music } else { Tab::Films };
        }
        let mut show = false;
        ui.horizontal_wrapped(|ui| {
            let tabs: Vec<(Tab, String)> = [(Tab::Films, "Films", films), (Tab::Music, "Music", music), (Tab::Unfinished, "Carry on with", unfinished.len())]
                .into_iter()
                .filter(|(_, _, count)| *count > 0)
                .map(|(tab, name, count)| (tab, format!("{name} ({count})")))
                .collect();
            let shown: Vec<_> = tabs.iter().map(|(tab, name)| (name.as_str(), self.player.tab == *tab)).collect();
            if let Some(index) = widgets::segments(ui, &look, Role::Tab, &shown) {
                self.player.tab = tabs[index].0;
                self.player.album = None;
                self.player.sought.clear();
                self.list_page = 0;
            }
            if self.player.on.is_some() {
                show = widgets::button(ui, &look, None, "Back to what is on", Style::Plain).clicked();
            }
        });
        if show {
            self.player.open = true;
            return;
        }
        if self.player.tab != Tab::Unfinished && if self.player.tab == Tab::Films { films } else { music } > 12 && self.player.album.is_none() {
            let width = ui.available_width();
            let box_ = Line { words: true, done: "Search", ..Line::new("Look for one. Type a word from its name", width) };
            if typing::line(ui, &look, &box_, &mut self.player.sought).changed() {
                self.list_page = 0;
            }
        }
        let sought = self.player.sought.to_lowercase();
        let fits = |item: &&Item| sought.split_whitespace().all(|word| item.name.to_lowercase().contains(word) || item.folder.to_lowercase().contains(word));
        match self.player.tab {
            Tab::Films => {
                let items: Vec<Item> = self.files.iter().filter(|item| item.kind == Kind::Film).filter(fits).cloned().collect();
                self.film_list(ui, &items);
            }
            Tab::Unfinished => {
                let items: Vec<Item> = unfinished.iter().map(|path| item_for(path)).collect();
                self.film_list(ui, &items);
            }
            Tab::Music => {
                let items: Vec<Item> = self.files.iter().filter(|item| item.kind == Kind::Music).filter(fits).cloned().collect();
                self.music_list(ui, &albums(&items.iter().collect::<Vec<_>>()), !sought.is_empty());
            }
        }
    }

    fn film_list(&mut self, ui: &mut Ui, items: &[Item]) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if items.is_empty() {
            return widgets::words(ui, &look, "Nothing has that in its name. Try one word.");
        }
        let words = 56.0 * look.scale;
        let turner = 54.0;
        let (columns, rows, size) = layout::pictures(ui, &look, items.len(), words + turner / 2.0);
        let many = columns * rows;
        let pages = items.len().div_ceil(many);
        self.list_page = self.list_page.min(pages - 1);
        let mut chosen = None;
        let here: Vec<Item> = items.iter().skip(self.list_page * many).take(many).cloned().collect();
        for row in here.chunks(columns) {
            ui.horizontal_top(|ui| {
                for item in row {
                    ui.vertical(|ui| {
                        ui.set_width(size.x);
                        let about = about(item, &self.player.kept);
                        let name = format!("{}. {about}", item.name);
                        let still = (item.kind == Kind::Film).then(|| self.player.still(item, &ctx)).flatten();
                        let pressed = match still {
                            Some(path) => {
                                let picture = Item { path, kind: Kind::Photo, online_only: false, ..item.clone() };
                                self.thumbnail(ui, &picture, &name, size, None)
                            }
                            None => {
                                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                                ui.painter().rect(rect, 10.0, widgets::shade(look.surface, &response), Stroke::new(1.5, look.ink_soft), StrokeKind::Inside);
                                let icon = if item.kind == Kind::Film { Icon::Film } else { Icon::Music };
                                icon.paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(size.y * 0.4)), look.ink);
                                widgets::focus_ring(ui, &look, &response, 10.0);
                                response
                            }
                        };
                        let line = |text: &str, font, ink| egui::Label::new(egui::RichText::new(text).font(font).color(ink)).truncate();
                        ui.add(line(&item.name, look.bold(19.0), look.on_dark));
                        ui.add(line(&about, look.text(17.0), look.on_dark_soft));
                        if pressed.clicked() {
                            chosen = Some(item.path.clone());
                        }
                    });
                }
            });
        }
        layout::page_turner(ui, &look, &mut self.list_page, pages);
        if let Some(path) = chosen {
            self.play(vec![path], 0, &ctx);
        }
    }

    fn music_list(&mut self, ui: &mut Ui, albums: &[Album], sought: bool) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let open = self.player.album.as_ref().and_then(|name| albums.iter().find(|album| album.name == *name)).or_else(|| albums.first().filter(|_| albums.len() == 1));
        let songs: Vec<PathBuf> = match open {
            Some(album) => album.songs.clone(),
            None if sought => albums.iter().flat_map(|album| album.songs.clone()).collect(),
            None => Vec::new(),
        };
        let mut start = None;
        if let Some(album) = open.filter(|_| albums.len() > 1) {
            if widgets::heading_with_back(ui, &look, &album.name, 26.0, "All albums") {
                self.player.album = None;
                self.list_page = 0;
                return;
            }
        }
        let every: Vec<PathBuf> = if songs.is_empty() { albums.iter().flat_map(|album| album.songs.clone()).collect() } else { songs.clone() };
        if every.is_empty() {
            return widgets::words(ui, &look, "Nothing has that in its name. Try one word.");
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Music), "Play them all", Style::Main).clicked() {
                start = Some((every.clone(), 0));
            }
            if every.len() > 2 && widgets::button(ui, &look, None, "Play them mixed up", Style::Outline).clicked() {
                let mut mixed = every.clone();
                mix(&mut mixed);
                start = Some((mixed, 0));
            }
        });
        let names: Vec<(String, String)> = if songs.is_empty() {
            albums.iter().map(|album| (album.name.clone(), crate::devices::files(album.songs.len(), "song", "songs"))).collect()
        } else {
            songs.iter().map(|path| (path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned())).collect()
        };
        let icon = if songs.is_empty() { Icon::Disc } else { Icon::Music };
        let least = 280.0;
        let columns = layout::columns(ui.available_width(), least * look.scale, ui.spacing().item_spacing.x, names.len(), 3).max(1);
        let many = columns * layout::rows_that_fit(ui, 84.0 * look.scale, 2, 60.0);
        let pages = names.len().div_ceil(many);
        self.list_page = self.list_page.min(pages - 1);
        let first = self.list_page * many;
        let tiles: Vec<Tile> = names.iter().skip(first).take(many).map(|(name, about)| Tile { icon: Some(icon), title: name, about, kind: layout::Kind::Open }).collect();
        let pressed = layout::tiles(ui, &look, least, 3, &tiles).map(|index| first + index);
        layout::page_turner(ui, &look, &mut self.list_page, pages);
        match pressed {
            Some(index) if songs.is_empty() => {
                self.player.album = Some(albums[index].name.clone());
                self.list_page = 0;
            }
            Some(index) => start = Some((songs, index)),
            None => {}
        }
        if let Some((queue, place)) = start {
            self.play(queue, place, &ctx);
        }
    }

    // ---- What is on -------------------------------------------------------------

    fn now_playing(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(on) = &self.player.on else { return };
        let (title, film, trouble) = (on.title.clone(), on.film, on.trouble.clone());
        if widgets::heading_with_back(ui, &look, &title, 28.0, "All music and films") {
            self.leave_player();
            self.player.open = false;
            self.list_page = 0;
            return;
        }
        if let Some(trouble) = trouble {
            widgets::words(ui, &look, &trouble);
            if widgets::button(ui, &look, None, "Try again", Style::Main).clicked() {
                self.play_or_wait(true, &ctx);
            }
            return;
        }
        let gap = ui.spacing().item_spacing;
        let knobs = (92.0 * look.scale.sqrt()).min(120.0);
        let line = 46.0;
        let room = (layout::room_left(ui, knobs + line + 2.0 * gap.y + 34.0)).max(150.0);
        let side = 236.0 * look.scale.min(1.25);
        let beside = ui.available_width() > side * 2.6;
        let width = if beside { ui.available_width() - side - gap.x } else { ui.available_width() };
        ui.horizontal_top(|ui| {
            let (area, pressed) = ui.allocate_exact_size(vec2(width, room), Sense::click());
            self.paint_what_is_on(ui, area, &pressed);
            if pressed.clicked() {
                let play = !self.player.is_playing();
                self.play_or_wait(play, &ctx);
            }
            if film {
                self.say_size(area, &ctx);
            }
            if beside {
                ui.vertical(|ui| self.player_side(ui, vec2(side, room), film));
            }
        });
        self.time_line(ui, &look, line);
        self.knobs(ui, knobs, !beside, film);
        // The keys work too, when nothing else has them.
        if ctx.memory(|memory| memory.focused().is_none()) && self.sheets.is_empty() && self.dialog.is_none() {
            self.player_keys(&ctx);
        }
    }

    fn player_keys(&mut self, ctx: &Context) {
        let key = |key| ctx.input(|input| input.key_pressed(key));
        let at = self.player.on.as_ref().map_or(0.0, |on| on.at);
        if key(Key::Space) {
            let play = !self.player.is_playing();
            self.play_or_wait(play, ctx);
        } else if key(Key::ArrowLeft) {
            self.play_from(at - BACK);
        } else if key(Key::ArrowRight) {
            self.play_from(at + ON);
        }
    }

    /// The film is made no larger than it is shown, which is less work.
    fn say_size(&mut self, area: Rect, ctx: &Context) {
        let pixels = area.size() * ctx.pixels_per_point();
        // In steps, so that it does not change with every small move.
        let step = |size: f32| ((size / 160.0).ceil() * 160.0) as u32;
        let now = (step(pixels.x), step(pixels.y));
        let id = Id::unique("size of the film");
        let before = ctx.data(|data| data.get_temp::<(u32, u32, u64)>(id));
        let round = self.player.on.as_ref().map_or(0, |on| crate::typing::sum((&on.path, on.opened)));
        if before != Some((now.0, now.1, round)) {
            ctx.data_mut(|data| data.insert_temp(id, (now.0, now.1, round)));
            self.player.tell(&companion_core::player::Command::Room(now.0, now.1));
        }
    }

    fn paint_what_is_on(&self, ui: &Ui, area: Rect, pressed: &Response) {
        let look = &self.look;
        let Some(on) = &self.player.on else { return };
        let name = format!("{} “{}”. {}. Press to {}.", if on.film { "The film" } else { "The music" }, on.title, if on.playing { "It is playing" } else { "It is waiting" }, if on.playing { "pause" } else { "play" });
        pressed.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let painter = ui.painter().with_clip_rect(area.expand(3.0));
        if on.film {
            painter.rect_filled(area, 10.0, Color32::BLACK);
            match &self.player.picture {
                Some(picture) => {
                    painter.image(picture.id(), fitted(area, picture.resolution_vec2()), all_of_it(), Color32::WHITE);
                }
                None => {
                    painter.text(area.center(), Align2::CENTER_CENTER, "Getting ready…", look.bold(22.0), Color32::WHITE);
                }
            }
            if self.player.kept.words {
                caption(&painter, look, area, &on.saying.0, f32::from(self.player.kept.words_size) / 100.0);
            }
        } else {
            painter.rect_filled(area, 14.0, look.surface);
            let side = (area.height() - 32.0).min(area.width() * 0.42);
            let cover = Rect::from_min_size(area.min + vec2(16.0, 16.0), Vec2::splat(side));
            match &self.player.cover {
                Some(picture) => {
                    painter.image(picture.id(), fitted(cover, picture.resolution_vec2()), all_of_it(), Color32::WHITE);
                }
                None => {
                    painter.rect_filled(cover, 10.0, look.accent);
                    Icon::Music.paint(&painter, cover.shrink(side * 0.28), look.on_accent);
                }
            }
            let left = cover.right() + 22.0;
            let mut top = area.top() + 22.0;
            let next = self.player.queue.get(self.player.place + 1).map(|path| format!("Next: {}", self.player.title_of(path)));
            let place = (self.player.queue.len() > 1).then(|| format!("{} of {}", self.player.place + 1, self.player.queue.len()));
            let rest = match self.player.rest {
                Rest::At(when, _) => Some(format!("It stops in {}", said(when.saturating_duration_since(Instant::now()).as_secs_f64().max(60.0)))),
                Rest::AfterThis => Some("It stops after this one".into()),
                Rest::Never => None,
            };
            for (text, letters, bold) in [(Some(on.title.clone()), 28.0, true), (Some(on.by.clone()), 22.0, false), (Some(on.album.clone()), 20.0, false), (place, 20.0, false), (next, 20.0, false), (rest, 20.0, false)] {
                let Some(text) = text.filter(|text| !text.is_empty()) else { continue };
                let words = painter.layout(text, if bold { look.bold(letters) } else { look.text(letters) }, look.ink, area.right() - left - 18.0);
                if top + words.size().y > area.bottom() - 8.0 {
                    break;
                }
                let height = words.size().y;
                painter.galley(pos2(left, top), words, look.ink);
                top += height + 8.0;
            }
        }
        widgets::focus_ring(ui, look, pressed, 10.0);
    }

    /// What is wanted most often, beside the picture. The rest is in the pop-up.
    fn player_side(&mut self, ui: &mut Ui, size: Vec2, film: bool) {
        let look = self.look;
        let gap = ui.spacing().item_spacing.y.min(10.0);
        ui.spacing_mut().item_spacing.y = gap;
        let wanted = if film { 5.0 } else { 3.0 };
        let height = ((size.y - gap * (wanted - 1.0)) / wanted).clamp(48.0, 76.0);
        let mut left = ((size.y + gap) / (height + gap)).floor() as i32 - 1;
        let one = vec2(size.x, height);
        if film && left > 0 {
            left -= 1;
            if knob(ui, &look, Sign::Larger, "Fill the screen", one, false, None).clicked() {
                self.player.whole = true;
                self.player.moved = Instant::now();
            }
        }
        if left > 0 {
            left -= 1;
            self.loudness_knobs(ui, one);
        }
        if film && left > 0 {
            left -= 1;
            self.words_knob(ui, one);
        }
        if left > 0 {
            self.clear_knob(ui, one);
        }
        if knob(ui, &look, Sign::None, "More choices", one, false, None).clicked() {
            self.open_sheet(Sheet::PlayerMore);
        }
    }

    fn loudness_knobs(&mut self, ui: &mut Ui, size: Vec2) {
        let look = self.look;
        ui.horizontal(|ui| {
            let half = vec2((size.x - ui.spacing().item_spacing.x) / 2.0, size.y);
            for (name, by) in [("Quieter", -10), ("Louder", 10)] {
                if knob(ui, &look, Sign::None, name, half, false, None).clicked() {
                    self.player_louder(by);
                    self.show(format!("The sound is at {} out of 100.", self.player.kept.loud));
                }
            }
        });
    }

    fn words_knob(&mut self, ui: &mut Ui, size: Vec2) {
        let look = self.look;
        let any = self.player.on.as_ref().is_some_and(|on| !on.words.is_empty());
        let on = self.player.kept.words;
        let shown = ui.add_enabled_ui(any, |ui| if any { knob(ui, &look, Sign::None, "Words", size, false, Some(on)) } else { knob(ui, &look, Sign::None, "This has no words to show", size, false, None) });
        if shown.inner.clicked() {
            self.show_film_words(!on);
        }
    }

    fn show_film_words(&mut self, on: bool) {
        self.player.kept.words = on;
        self.keep_player();
        let which = self.player.on.as_ref().map_or(0, |on| on.word);
        self.player.tell(&companion_core::player::Command::Words(on.then_some(which)));
        self.show(if on { "What is said is written under the picture." } else { "The words are off." });
    }

    fn clear_knob(&mut self, ui: &mut Ui, size: Vec2) {
        let look = self.look;
        let on = self.player.kept.clear;
        if knob(ui, &look, Sign::None, "Clearer voices", size, false, Some(on)).clicked() {
            self.player.kept.clear = !on;
            self.player.tell(&companion_core::player::Command::Clear(!on));
            self.keep_player();
            self.show(if on { "It sounds as it was made." } else { "Voices are brought forward, and rumbling and bangs are held back." });
        }
    }

    /// How far it is, which can be pressed or moved to go somewhere else.
    fn time_line(&mut self, ui: &mut Ui, look: &Look, height: f32) {
        let Some(on) = &self.player.on else { return };
        let (at, length, opened) = (on.at, on.length.max(0.1), on.opened);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let painter = ui.painter();
        let ink = look.on_dark;
        let shape = if length >= 3600.0 { "0:00:00" } else { "00:00" };
        let side = painter.layout_no_wrap(shape.into(), look.bold(19.0), ink).size().x + 18.0;
        let track = Rect::from_center_size(rect.center(), vec2((rect.width() - 2.0 * side - 16.0).max(40.0), 18.0));
        let id = response.id.with("held");
        let mut to = None;
        let under = response.interact_pointer_pos().map(|place| f64::from(((place.x - track.left()) / track.width()).clamp(0.0, 1.0)) * length);
        if response.dragged() {
            if let Some(under) = under {
                ui.data_mut(|data| data.insert_temp(id, under));
            }
        } else if response.drag_stopped() || response.clicked() && under.is_some() {
            to = under.or_else(|| ui.data(|data| data.get_temp(id)));
            ui.data_mut(|data| data.remove::<f64>(id));
        }
        if response.has_focus() {
            ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            if ui.input(|input| input.key_pressed(Key::ArrowLeft)) {
                to = Some(at - BACK);
            } else if ui.input(|input| input.key_pressed(Key::ArrowRight)) {
                to = Some(at + ON);
            }
        }
        let shown = ui.data(|data| data.get_temp::<f64>(id)).unwrap_or(at);
        let part = (shown / length).clamp(0.0, 1.0) as f32;
        let spot = pos2(track.left() + track.width() * part, track.center().y);
        painter.rect(track, 9.0, look.surface, Stroke::new(1.5, look.ink_soft), StrokeKind::Outside);
        painter.rect_filled(Rect::from_min_max(track.min, pos2(spot.x, track.bottom())), 9.0, look.accent);
        painter.circle(spot, 15.0, look.accent, Stroke::new(3.0, look.ink));
        painter.text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, clock(shown), look.bold(19.0), ink);
        painter.text(pos2(rect.right(), rect.center().y), Align2::RIGHT_CENTER, clock(length), look.bold(19.0), ink);
        response.widget_info(|| WidgetInfo::slider(opened, at, "How far it is"));
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_value(format!("{} of {}", said(at), said(length))));
        widgets::focus_ring(ui, look, &response, 10.0);
        if let Some(to) = to.filter(|_| opened) {
            self.play_from(to);
        }
    }

    /// The five that work it, with the one in the middle largest.
    fn knobs(&mut self, ui: &mut Ui, height: f32, more: bool, film: bool) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(on) = &self.player.on else { return };
        let (at, playing, ended) = (on.at, on.playing, on.ended);
        let many = self.player.queue.len() > 1;
        let extra = if more { 1 + usize::from(film) } else { 0 };
        let parts = 3.6 + if many { 2.0 } else { 1.0 } + extra as f32;
        let count = 3 + if many { 2 } else { 1 } + extra;
        let gap = ui.spacing().item_spacing.x.min(10.0);
        let one = (ui.available_width() - gap * (count as f32 - 1.0)) / parts;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let size = vec2(one, height);
            if knob(ui, &look, Sign::Before, if many && at < 5.0 { "Before" } else { "Start again" }, size, false, None).clicked() {
                if many { self.play_next(-1, &ctx) } else { self.play_from(0.0) }
            }
            if knob(ui, &look, Sign::Back, "Back 10", size, false, None).on_hover_text("Back 10 seconds").clicked() {
                self.play_from(at - BACK);
            }
            let (sign, name) = if playing { (Sign::Pause, "Pause") } else { (Sign::Play, if ended { "Play again" } else { "Play" }) };
            if knob(ui, &look, sign, name, vec2(one * 1.6, height), true, None).clicked() {
                self.play_or_wait(!playing, &ctx);
            }
            if knob(ui, &look, Sign::On, "On 30", size, false, None).on_hover_text("On 30 seconds").clicked() {
                self.play_from(at + ON);
            }
            if many {
                let last = self.player.place + 1 >= self.player.queue.len();
                if ui.add_enabled_ui(!last, |ui| knob(ui, &look, Sign::Next, "Next", size, false, None)).inner.clicked() {
                    self.play_next(1, &ctx);
                }
            }
            if more {
                if film && !self.player.whole && knob(ui, &look, Sign::Larger, "Fill the screen", size, false, None).clicked() {
                    self.player.whole = true;
                    self.player.moved = Instant::now();
                }
                if knob(ui, &look, Sign::None, "More choices", size, false, None).clicked() {
                    self.open_sheet(Sheet::PlayerMore);
                }
            }
        });
    }

    /// A film on the whole screen. The controls go when nothing is touched for a
    /// while, and any key, touch or move of the mouse brings them back.
    pub fn whole_film(&mut self, ctx: &Context) {
        if !self.player.whole || !self.sheets.is_empty() || self.dialog.is_some() {
            return;
        }
        let Some(on) = self.player.on.as_ref().filter(|on| on.film && on.trouble.is_none()) else {
            self.player.whole = false;
            return;
        };
        let look = self.look;
        let (playing, title) = (on.playing, on.title.clone());
        let was = self.player.moved.elapsed() < Duration::from_secs(5) || !playing;
        if ctx.input(|input| input.pointer.delta() != Vec2::ZERO || input.pointer.any_down() || input.events.iter().any(|event| matches!(event, egui::Event::Key { .. } | egui::Event::Touch { .. } | egui::Event::AccessKitActionRequest(_)))) {
            self.player.moved = Instant::now();
        }
        let shown = was || self.player.moved.elapsed() < Duration::from_secs(5);
        let screen = ctx.content_rect();
        let mut smaller = ctx.input(|input| input.key_pressed(Key::Escape));
        egui::Modal::new(Id::unique("whole film")).frame(egui::Frame::new().fill(Color32::BLACK)).backdrop_color(Color32::BLACK).show(ctx, |ui| {
            Self::is_the_page(ui);
            ui.set_min_size(screen.size());
            ui.set_max_size(screen.size());
            let area = Rect::from_min_size(ui.min_rect().min, screen.size());
            let pressed = ui.interact(area, Id::unique("the film"), Sense::click());
            pressed.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("The film “{title}”. Press to {}.", if playing { "pause" } else { "play" })));
            if let Some(picture) = &self.player.picture {
                ui.painter().image(picture.id(), fitted(area, picture.resolution_vec2()), all_of_it(), Color32::WHITE);
            }
            self.say_size(area, ctx);
            let (knobs, line) = (84.0 * look.scale.sqrt().min(1.2), 46.0);
            let bar = Rect::from_min_max(pos2(area.left(), area.bottom() - knobs - line - 48.0), area.max);
            let over = if shown { Rect::from_min_max(area.min, pos2(area.right(), bar.top())) } else { area };
            if let Some(on) = self.player.on.as_ref().filter(|_| self.player.kept.words) {
                caption(ui.painter(), &look, over, &on.saying.0, f32::from(self.player.kept.words_size) / 100.0);
            }
            if pressed.clicked() && was {
                self.play_or_wait(!playing, ctx);
            }
            if shown {
                ui.painter().rect_filled(bar, 0.0, Color32::from_black_alpha(225));
                let inside = bar.shrink2(vec2(24.0, 12.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    self.time_line(ui, &look, line);
                    ui.horizontal_top(|ui| {
                        let side = 170.0 * look.scale.min(1.2);
                        let rest = ui.available_width() - side - ui.spacing().item_spacing.x;
                        ui.allocate_ui(vec2(rest, knobs), |ui| self.knobs(ui, knobs, true, false));
                        smaller |= knob(ui, &look, Sign::Smaller, "Make it smaller", vec2(side, knobs), false, None).clicked();
                    });
                });
            }
            if ctx.memory(|memory| memory.focused().is_none()) {
                self.player_keys(ctx);
            }
        });
        if smaller {
            self.player.whole = false;
        } else if playing && shown {
            ctx.request_repaint_after(Duration::from_secs(5).saturating_sub(self.player.moved.elapsed()) + Duration::from_millis(50));
        }
        if !shown {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    }

    pub fn player_sheet(&mut self, ui: &mut Ui) {
        use companion_core::player::Command;
        let look = self.look;
        let Some(on) = &self.player.on else { return widgets::ink(ui, &look, "Nothing is on now.", 20.0, false) };
        let (film, sounds, sound, words, word) = (on.film, on.sounds.clone(), on.sound, on.words.clone(), on.word);
        let size = vec2(236.0 * look.scale.min(1.25), 60.0);
        ui.horizontal_wrapped(|ui| {
            self.loudness_knobs(ui, size);
            self.clear_knob(ui, size);
            if film {
                self.words_knob(ui, size);
            }
        });
        ui.add_space(6.0);
        widgets::panel(ui, &look, |ui| layout::beside(ui, &look, 380.0, if film { 6 } else { 3 }, |ui, index| match index {
            0 => {
                let speed = self.player.kept.speed;
                let all = [100, 90, 80, 65];
                if let Some(chosen) = pick(ui, &look, "How fast people speak", &[("As it was made", speed == 100), ("A little slower", speed == 90), ("Slower", speed == 80), ("Very slowly", speed == 65)]) {
                    self.player.kept.speed = all[chosen];
                    self.player.tell(&Command::Speed(f64::from(all[chosen]) / 100.0));
                    self.keep_player();
                }
            }
            1 => {
                let rest = self.player.rest;
                let minutes = |wanted: u16| matches!(rest, Rest::At(_, chosen) if chosen == wanted);
                if let Some(chosen) = pick(ui, &look, "Stop by itself", &[("No", rest == Rest::Never), ("After this one", rest == Rest::AfterThis), ("In 15 minutes", minutes(15)), ("In 30 minutes", minutes(30)), ("In an hour", minutes(60))]) {
                    let after = |minutes: u16| Rest::At(Instant::now() + Duration::from_secs(u64::from(minutes) * 60), minutes);
                    self.player.rest = [Rest::Never, Rest::AfterThis, after(15), after(30), after(60)][chosen];
                }
            }
            2 => {
                let again = self.player.kept.again;
                if let Some(chosen) = pick(ui, &look, "When it is finished", &[("Stop", !again), ("Begin again", again)]) {
                    self.player.kept.again = chosen == 1;
                    self.keep_player();
                }
            }
            3 => {
                let now = self.player.kept.words_size;
                let all = [100, 140, 190];
                if let Some(chosen) = pick(ui, &look, "Size of the words", &[("Large", now == 100), ("Larger", now == 140), ("Largest", now == 190)]) {
                    self.player.kept.words_size = all[chosen];
                    self.keep_player();
                }
            }
            4 => {
                let now = self.player.kept.bright;
                let all = [0, 40, 90];
                if let Some(chosen) = pick(ui, &look, "The picture", &[("As it was made", now == 0), ("Brighter", now == 40), ("Brightest", now == 90)]) {
                    self.player.kept.bright = all[chosen];
                    self.player.tell(&Command::Bright(f64::from(all[chosen]) / 100.0));
                    self.keep_player();
                }
            }
            _ => {
                if sounds.len() > 1 {
                    let names: Vec<(&str, bool)> = sounds.iter().enumerate().take(6).map(|(index, name)| (name.as_str(), index == sound)).collect();
                    if let Some(chosen) = pick(ui, &look, "Which sound", &names) {
                        self.player.tell(&Command::Sound(chosen));
                        if let Some(on) = &mut self.player.on {
                            on.sound = chosen;
                        }
                    }
                }
                if words.len() > 1 {
                    let names: Vec<(&str, bool)> = words.iter().enumerate().take(6).map(|(index, name)| (name.as_str(), index == word)).collect();
                    if let Some(chosen) = pick(ui, &look, "Which words", &names) {
                        if let Some(on) = &mut self.player.on {
                            on.word = chosen;
                        }
                        self.show_film_words(true);
                    }
                }
            }
        }));
    }
}

/// Something that may not be in the usual folders, such as a film on a stick.
fn item_for(path: &Path) -> Item {
    let meta = std::fs::metadata(path).ok();
    let changed = meta.and_then(|meta| meta.modified().ok()).map(Into::into).unwrap_or_default();
    Item {
        name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        folder: path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned(),
        kind: Kind::of(path).unwrap_or(Kind::Film),
        changed,
        taken: changed,
        online_only: false,
        path: path.into(),
    }
}
