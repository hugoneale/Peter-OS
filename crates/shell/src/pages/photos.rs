use super::files::day;
use crate::{
    app::{App, Dialog},
    layout::{self, Kind as Press, Tile},
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use companion_platform::portable;
use companion_core::{
    albums::{self, Album, Moved},
    files::{Item, Kind},
};
use chrono::Datelike;
use eframe::egui::{
    self, ColorImage, Context, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbaImage};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
};

type Key = (PathBuf, u32);

enum Picture {
    Loading,
    Ready(TextureHandle),
    /// This kind of picture has to be opened in another app.
    Elsewhere,
}

/// Loads pictures on another thread and keeps only those on the screen.
pub struct Photos {
    page: usize,
    showing: Option<PathBuf>,
    zoom: f32,
    pictures: HashMap<Key, Picture>,
    /// The small ones, oldest first.
    order: VecDeque<Key>,
    view: View,
    /// The folder or year that is open.
    pub place: Option<Place>,
    /// Which page of folders is beside the pictures.
    shelf: usize,
    /// The photographs ticked so far, while choosing some.
    pub choosing: Option<Vec<PathBuf>>,
    pub naming: Option<(Naming, String)>,
    wrong: Option<String>,
    /// Somebody being given a name, and what has been typed.
    pub naming_face: Option<(companion_sense::faces::Face, String)>,
    /// What the last move did, so that it can be put back.
    undo: Option<Moved>,
    lists: Option<(u64, Arc<Vec<Item>>, Arc<Vec<Album>>)>,
    /// The last is for one that is only kept online.
    wanted: Sender<(PathBuf, u32, bool)>,
    loaded: Receiver<(Key, Option<ColorImage>)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    All,
    Favourites,
    Folders,
    Years,
    People,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Place {
    Folder(PathBuf),
    Year(i32),
    Person(String),
}

/// A folder or a year, as it is shown among the others.
struct Cover {
    name: String,
    count: usize,
    photo: Option<Item>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    New,
    /// A new folder for the ticked photographs.
    NewForChosen,
    Rename,
}

/// How many small pictures are kept ready. About 30 megabytes.
const KEPT: usize = 40;
const SMALL: u32 = 480;
const LARGE: u32 = 2400;

impl Photos {
    pub fn new(ctx: &Context) -> Self {
        let (wanted, wants) = channel::<(PathBuf, u32, bool)>();
        let (send, loaded) = channel::<(Key, Option<ColorImage>)>();
        // Several, because one that OneDrive keeps may take a while to come.
        let wants = Arc::new(Mutex::new(wants));
        for _ in 0..3 {
            let (wants, send, ctx) = (wants.clone(), send.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let next = wants.lock().unwrap_or_else(|broken| broken.into_inner()).recv();
                    let Ok((path, size, online)) = next else { return };
                    // A damaged picture must not stop the others from loading.
                    let image = std::panic::catch_unwind(|| read_or_ask(&path, size, online)).ok().flatten();
                    if send.send(((path, size), image)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { page: 0, showing: None, zoom: 1.0, pictures: HashMap::new(),
 order: VecDeque::new(), view: View::All, place: None, shelf: 0, choosing: None, naming: None, naming_face: None, wrong: None, undo: None, lists: None, wanted, loaded }
    }

    pub fn close(&mut self) {
        self.showing = None;
        self.page = 0;
        self.zoom = 1.0;
        self.pictures.clear();
        self.order.clear();
        self.view = View::All;
        self.place = None;
        self.choosing = None;
        self.naming = None;
        self.undo = None;
    }

    fn turn_to(&mut self, page: usize) {
        self.page = page;
        // The pages just looked at are kept, so that turning back shows them at once.
        self.pictures.retain(|(_, size), _| *size == SMALL);
        while self.order.len() > KEPT {
            if let Some(oldest) = self.order.pop_front() {
                self.pictures.remove(&oldest);
            }
        }
    }

    pub fn open_one(&mut self, path: &Path) {
        self.showing = Some(path.into());
        self.zoom = 1.0;
    }

    /// The photograph that is open.
    pub fn open_now(&self) -> Option<PathBuf> {
        self.showing.clone()
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    /// One face, cut out of the photograph that is open, with a little around it.
    pub fn face(&mut self, ui: &mut Ui, path: &Path, place: companion_sense::faces::Place, name: &str) {
        let (rect, response) = ui.allocate_exact_size(vec2(150.0, 150.0), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, name));
        if let Some(Picture::Ready(texture)) = self.pictures.get(&(path.to_owned(), LARGE)) {
            let shape = texture.resolution_vec2();
            let middle = pos2(place.left + place.width / 2.0, place.top + place.height / 2.0);
            let size = (place.width * shape.x).max(place.height * shape.y) * 1.3;
            let part = Rect::from_center_size(middle, vec2(size / shape.x, size / shape.y)).intersect(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
            egui::Image::new(texture).uv(part).corner_radius(12).paint_at(ui, rect);
        }
    }

    /// Ticks and Undo stay while moving between folders and years.
    pub fn look_at(&mut self, view: View, place: Option<Place>) {
        self.turn_to(0);
        (self.view, self.place) = (view, place);
        (self.showing, self.zoom) = (None, 1.0);
    }

    pub fn receive(&mut self, ctx: &Context) {
        while let Ok((key, image)) = self.loaded.try_recv() {
            // Moved on already? Then it is not kept.
            if let Some(slot) = self.pictures.get_mut(&key) {
                *slot = match image {
                    Some(image) => {
                        let name = key.0.to_string_lossy();
                        Picture::Ready(ctx.load_texture(name, image, TextureOptions::LINEAR))
                    }
                    None => Picture::Elsewhere,
                };
            }
        }
    }

    fn get(&mut self, item: &Item, size: u32) -> &Picture {
        let key = (item.path.clone(), size);
        let wanted = &self.wanted;
        // Reading one that is online would download all of it, so for a small
        // version Windows is asked for the one that it has.
        let online = item.online_only && size == SMALL;
        if size == SMALL && !self.pictures.contains_key(&key) {
            self.order.push_back(key.clone());
        }
        self.pictures.entry(key).or_insert_with(|| {
            if wanted.send((item.path.clone(), size, online)).is_err() { Picture::Elsewhere } else { Picture::Loading }
        })
    }
}

/// Kinds that can't be read here, such as an iPhone's, are often known to Windows.
fn read_or_ask(path: &Path, size: u32, online: bool) -> Option<ColorImage> {
    let ask = || {
        let (width, height, dots) = companion_platform::small_picture(path, size)?;
        Some(ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &dots))
    };
    if online { ask() } else { read(path, size).or_else(ask) }
}

pub fn read(path: &Path, size: u32) -> Option<ColorImage> {
    let image = read_whole(path, size)?;
    let shape = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(shape, &image))
}

/// The right way up, and no larger than this.
pub fn read_whole(path: &Path, size: u32) -> Option<RgbaImage> {
    if portable::holds(path) {
        // Only the small one, as the whole picture can take seconds to come.
        return decode(ImageReader::new(std::io::Cursor::new(portable::small_picture(path)?)), size);
    }
    decode(ImageReader::open(path).ok()?, size)
}

fn decode(reader: ImageReader<impl std::io::BufRead + std::io::Seek>, size: u32) -> Option<RgbaImage> {
    let mut reader = reader.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(1024 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if image.width() > size || image.height() > size {
        image = image.thumbnail(size, size);
    }
    image.apply_orientation(turned);
    Some(image.into_rgba8())
}

impl App {
    /// Every photograph, newest first by the day it was taken, and the folders
    /// they are in. Worked out again only when the files have changed.
    fn photo_lists(&mut self) -> (Arc<Vec<Item>>, Arc<Vec<Album>>) {
        if let Some((round, photos, folders)) = &self.photos.lists
            && *round == self.files_round
        {
            return (photos.clone(), folders.clone());
        }
        let mut photos: Vec<Item> = self.files.iter().filter(|item| item.kind == Kind::Photo).cloned().collect();
        photos.sort_by_key(|item| std::cmp::Reverse(item.taken));
        let folders = self.folders.pictures.as_ref().map(|pictures| albums::list(pictures, &photos)).unwrap_or_default();
        let (photos, folders) = (Arc::new(photos), Arc::new(folders));
        self.photos.lists = Some((self.files_round, photos.clone(), folders.clone()));
        (photos, folders)
    }

    pub fn photos_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        // A picture that was being changed is still there when coming back.
        if self.touch_page(ui) {
            return;
        }
        self.photos.receive(&ctx);
        let (every, folders) = self.photo_lists();
        let theirs;
        let place = self.photos.place.clone();
        let photos: Vec<&Item> = match &place {
            Some(Place::Folder(folder)) => every.iter().filter(|item| item.path.parent() == Some(folder)).collect(),
            Some(Place::Year(year)) => every.iter().filter(|item| item.taken.year() == *year).collect(),
            Some(Place::Person(name)) => {
                theirs = self.photos_of_people();
                theirs.get(name).into_iter().flatten().collect()
            }
            None if self.photos.view == View::Favourites => every.iter().filter(|item| self.favourites.has(&item.path)).collect(),
            None => every.iter().collect(),
        };
        if let Some(at) = self.photos.showing.as_ref().and_then(|path| photos.iter().position(|p| p.path == *path)) {
            return self.one_photo(ui, &photos, at);
        }
        self.photo_heading(ui);
        self.copy_panel(ui);
        let listing = place.is_none() && !matches!(self.photos.view, View::All | View::Favourites);
        if every.is_empty() && !listing {
            let text = if self.is_looking_for_files() { "Looking for your photographs…" } else { "I could not find any photographs on this computer. Plug in a camera, a phone or a stick, and I can copy them from it." };
            return widgets::words(ui, &look, text);
        }
        match self.photos.view {
            View::Folders if listing => self.photo_folders(ui, &folders),
            View::Years if listing => self.year_list(ui, &every),
            View::People if listing => self.people_covers(ui),
            _ => self.photos_and_folders(ui, &photos, &folders),
        }
    }

    /// The title, the three ways to look, and what can be done.
    fn photo_heading(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let small = |ui: &mut Ui, words: &str, main: bool| widgets::small(ui, &look, words, if main { look.accent } else { look.navigation }, if main { look.on_accent } else { look.on_dark }).clicked();
        widgets::header(ui, &look, "Pictures", "", |ui| {
            const VIEWS: [(&str, View); 5] = [("All", View::All), ("Favourites", View::Favourites), ("Folders", View::Folders), ("Years", View::Years), ("People", View::People)];
            let views = VIEWS.map(|(name, view)| (name, self.photos.view == view));
            if let Some(index) = widgets::segments(ui, &look, Role::RadioButton, &views) {
                self.photos.look_at(VIEWS[index].1, None);
            }
            match self.photos.choosing.as_ref().map(Vec::len) {
                None => {
                    if small(ui, "Choose some", false) {
                        self.photos.choosing = Some(Vec::new());
                    }
                }
                Some(chosen) => {
                    if chosen > 0 && small(ui, &format!("Move {chosen} to…"), true) {
                        self.open_sheet(Sheet::MovePhotos);
                    }
                    if chosen > 0
                        && let Some(Place::Person(name)) = self.photos.place.clone()
                        && small(ui, &format!("Not {name}"), false)
                    {
                        self.not_this_person(&name);
                    }
                    if chosen > 0 {
                        let these = self.photos.choosing.clone().unwrap_or_default();
                        let on = these.iter().all(|path| self.favourites.has(path));
                        if widgets::favourite(ui, &look, on, look.navigation, look.on_dark).clicked() {
                            self.photos.choosing = None;
                            self.set_favourites(&these, !on, &crate::devices::files(chosen, "photograph", "photographs"));
                        }
                    }
                    if small(ui, "Stop choosing", false) {
                        self.photos.choosing = None;
                    }
                }
            }
            if small(ui, "New folder", false) {
                self.photos.naming = Some((Naming::New, String::new()));
                self.photos.wrong = None;
                self.open_sheet(Sheet::NameFolder);
            }
            if self.photos.undo.is_some() && small(ui, "Undo that", true) {
                self.undo_move(&ctx);
            }
        });
    }

    /// Where these are from, at the top of them.
    fn section(&mut self, ui: &mut Ui, photos: &[&Item]) {
        let look = self.look;
        let count = crate::devices::files(photos.len(), "photograph", "photographs");
        match self.photos.place.clone() {
            Some(Place::Folder(folder)) => {
                let pictures = self.folders.pictures.clone().unwrap_or_default();
                let mut parts = albums::place(&pictures, &folder);
                let name = parts.pop().map_or_else(String::new, |(name, _)| name);
                let inside = parts.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(" › ");
                ui.horizontal_wrapped(|ui| {
                    widgets::subheading(ui, &look, &name);
                    widgets::words(ui, &look, &if inside.is_empty() { count } else { format!("In {inside}. {count}") });
                    if folder != pictures {
                        if widgets::small(ui, &look, "Change its name", look.navigation, look.on_dark).clicked() {
                            self.photos.naming = Some((Naming::Rename, name.clone()));
                            self.photos.wrong = None;
                            self.open_sheet(Sheet::NameFolder);
                        }
                        if widgets::small(ui, &look, "Remove this folder", look.navigation, look.on_dark).clicked() {
                            self.dialog = Some(Dialog::RemoveAlbum(name.clone()));
                        }
                    }
                });
            }
            Some(Place::Person(name)) => {
                ui.horizontal_wrapped(|ui| {
                    widgets::subheading(ui, &look, &name);
                    widgets::words(ui, &look, &format!("{count}. If one is somebody else, press Choose some, tick it, then press Not {name}."));
                });
            }
            Some(Place::Year(year)) => {
                ui.horizontal_wrapped(|ui| {
                    widgets::subheading(ui, &look, &year.to_string());
                    widgets::words(ui, &look, &count);
                });
            }
            None => {}
        }
    }

    /// The pictures, with the folders beside them to drop pictures on.
    fn photos_and_folders(&mut self, ui: &mut Ui, photos: &[&Item], folders: &[Album]) {
        let look = self.look;
        self.section(ui, photos);
        let shelf = 230.0 * look.scale;
        // With large writing or a small window, "Move to" does the same.
        if ui.available_width() < shelf + 560.0 || self.folders.pictures.is_none() {
            return self.photo_grid(ui, photos);
        }
        let gap = ui.spacing().item_spacing.x;
        let wide = ui.available_width() - shelf - gap;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(wide);
                self.photo_grid(ui, photos);
            });
            ui.vertical(|ui| {
                ui.set_width(shelf);
                self.folder_shelf(ui, folders);
            });
        });
    }

    fn folder_shelf(&mut self, ui: &mut Ui, folders: &[Album]) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(pictures) = self.folders.pictures.clone() else { return };
        widgets::subheading(ui, &look, "Folders");
        widgets::words(ui, &look, "Drag a picture onto one.");
        let height = 52.0 * look.scale;
        let shown = layout::rows_that_fit(ui, height, 2, 60.0 * look.scale);
        let mut all = vec![(pictures.clone(), "Not in a folder".to_owned())];
        all.extend(folders.iter().map(|folder| (folder.path.clone(), folder.name.clone())));
        let pages = all.len().div_ceil(shown);
        self.photos.shelf = self.photos.shelf.min(pages - 1);
        for (path, name) in all.iter().skip(self.photos.shelf * shown).take(shown) {
            let here = self.photos.place == Some(Place::Folder(path.clone()));
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, here, format!("Folder {name}")));
            let above = response.dnd_hover_payload::<Vec<PathBuf>>().is_some();
            let (fill, ink) = if above { (look.alert, look.on_alert) } else { (widgets::shade(look.surface, &response), look.ink) };
            let edge = if here || above { Stroke::new(4.0, look.accent_words) } else { look.press_edge() };
            ui.painter().rect(rect, 10.0, fill, edge, StrokeKind::Inside);
            let size = 26.0 * look.scale.min(1.4);
            let icon = Rect::from_center_size(pos2(rect.left() + 14.0 + size / 2.0, rect.center().y), Vec2::splat(size));
            Icon::Folder.paint(ui.painter(), icon, if above { look.on_alert } else { look.accent_words });
            let mut words = egui::text::LayoutJob::simple(name.clone(), look.bold(18.0), ink, rect.right() - icon.right() - 20.0);
            words.wrap.max_rows = 1;
            let words = ui.fonts_mut(|fonts| fonts.layout_job(words));
            ui.painter().galley(pos2(icon.right() + 10.0, rect.center().y - words.size().y / 2.0), words, ink);
            widgets::focus_ring(ui, &look, &response, 10.0);
            if let Some(dropped) = response.dnd_release_payload::<Vec<PathBuf>>() {
                self.move_photos(&dropped, path, name, &ctx);
            } else if response.clicked() {
                self.photos.look_at(View::Folders, Some(Place::Folder(path.clone())));
            }
        }
        if pages > 1 && widgets::small(ui, &look, if self.photos.shelf + 1 < pages { "More folders" } else { "First folders" }, look.navigation, look.on_dark).clicked() {
            self.photos.shelf = (self.photos.shelf + 1) % pages;
        }
    }

    fn photo_grid(&mut self, ui: &mut Ui, photos: &[&Item]) {
        let look = self.look;
        if photos.is_empty() && self.photos.view == View::Favourites {
            return widgets::words(ui, &look, "You have no favourites yet. Open a picture and press Add to favourites, and it will be here too.");
        }
        if photos.is_empty() {
            return widgets::words(ui, &look, "There are no photographs here yet. Press Choose some among all your pictures, or drag them onto this folder.");
        }
        // Measured where the pictures begin, one drawing ago.
        let place = egui::Id::unique("photo grid");
        let (columns, rows, size) = ui.data(|data| data.get_temp(place)).unwrap_or((3, 2, vec2(300.0, 200.0)));
        let many = columns * rows;
        let pages = photos.len().div_ceil(many);
        self.photos.page = self.photos.page.min(pages - 1);
        let page = self.photos.page;
        let shown = &photos[page * many..photos.len().min((page + 1) * many)];
        let mut choosing = self.photos.choosing.clone();
        let when = match (shown.first(), shown.last()) {
            (Some(new), Some(old)) if day(new.taken) != day(old.taken) => format!("From {} back to {}", day(new.taken), day(old.taken)),
            (Some(one), _) => format!("From {}", day(one.taken)),
            _ => String::new(),
        };
        widgets::words(ui, &look, &match &choosing {
            Some(chosen) => format!("Press each photograph you want. {} chosen.", chosen.len()),
            None => format!("{when}. Press one to see it larger."),
        });
        let mut now = layout::pictures(ui, &look, photos.len(), 0.0);
        if photos.len() > now.0 * now.1 {
            // The numbers of the pages go beneath, so each row gives up a little.
            let numbers = 44.0 + ui.spacing().item_spacing.y - 20.0;
            now = layout::pictures(ui, &look, photos.len(), numbers / now.1 as f32);
        }
        if now != (columns, rows, size) {
            ui.data_mut(|data| data.insert_temp(place, now));
            ui.ctx().request_repaint();
        }
        for row in shown.chunks(columns) {
            ui.horizontal(|ui| {
                for item in row {
                    let ticked = choosing.as_ref().map(|chosen| chosen.contains(&item.path));
                    let starred = self.favourites.has(&item.path);
                    let name = format!("Photograph {}, {}{}", item.name, day(item.taken), if starred { ", favourite" } else { "" });
                    let response = self.thumbnail(ui, item, &name, size, ticked).interact(Sense::click_and_drag());
                    if starred {
                        let area = Rect::from_min_size(response.rect.right_top() + vec2(-48.0, 8.0), Vec2::splat(40.0));
                        ui.painter().rect(area, 8.0, look.surface, look.press_edge(), StrokeKind::Inside);
                        Icon::Starred.paint(ui.painter(), area.shrink(7.0), look.accent_words);
                    }
                    if response.dragged() || response.drag_started() {
                        // One that is ticked takes the others with it.
                        let taken = choosing.clone().filter(|_| ticked == Some(true)).unwrap_or_else(|| vec![item.path.clone()]);
                        self.dragging(ui, taken.len());
                        response.dnd_set_drag_payload(taken);
                    }
                    if response.clicked() {
                        match &mut choosing {
                            Some(chosen) if ticked == Some(true) => chosen.retain(|path| *path != item.path),
                            Some(chosen) => chosen.push(item.path.clone()),
                            None => {
                                self.photos.showing = Some(item.path.clone());
                                self.photos.zoom = 1.0;
                            }
                        }
                    }
                }
            });
        }
        self.photos.choosing = choosing;
        let mut turn = page;
        layout::page_turner(ui, &look, &mut turn, pages);
        if turn != page {
            self.photos.turn_to(turn);
        }
    }

    /// Words beside the arrow while pictures are being dragged.
    fn dragging(&self, ui: &Ui, count: usize) {
        let look = self.look;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let Some(at) = ui.ctx().pointer_interact_pos() else { return };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged pictures")));
        let words = painter.layout_no_wrap(format!("Move {}", crate::devices::files(count, "photograph", "photographs")), look.bold(20.0), look.on_alert);
        let rect = Rect::from_min_size(at + vec2(18.0, 18.0), words.size() + vec2(28.0, 18.0));
        painter.rect(rect, 10.0, look.alert, Stroke::new(2.0, look.on_alert), StrokeKind::Inside);
        painter.galley(rect.min + vec2(14.0, 9.0), words, look.on_alert);
    }

    pub fn thumbnail(&mut self, ui: &mut Ui, item: &Item, name: &str, size: Vec2, ticked: Option<bool>) -> egui::Response {
        let look = self.look;
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| match ticked {
            Some(on) => WidgetInfo::selected(Role::CheckBox, true, on, name),
            None => WidgetInfo::labeled(Role::Button, true, name),
        });
        ui.painter().rect_filled(rect, 10.0, look.navigation);
        match self.photos.get(item, SMALL) {
            Picture::Ready(texture) => {
                egui::Image::new(texture).uv(widgets::crop(texture.resolution_vec2(), rect.size())).corner_radius(10).paint_at(ui, rect);
            }
            state => {
                let text = match state {
                    Picture::Loading => "Loading…".to_owned(),
                    // Nothing is wrong with it, and pressing it does show it.
                    _ if item.online_only => format!("{}\n\nKept online. Open it to see it", item.name),
                    _ => item.name.clone(),
                };
                let words = ui.painter().layout(text, look.text(18.0), look.on_dark, size.x - 24.0);
                ui.painter().galley(rect.center() - words.size() / 2.0, words, look.on_dark);
            }
        }
        if let Some(on) = ticked {
            // A box that is there either way, so the tick is not only a colour.
            let area = Rect::from_min_size(rect.left_top() + vec2(10.0, 10.0), vec2(46.0, 46.0));
            ui.painter().rect(area, 8.0, look.surface, Stroke::new(3.0, look.ink), StrokeKind::Inside);
            if on {
                Icon::Tick.paint(ui.painter(), area.shrink(9.0), look.ink);
            }
        }
        let edge = if response.has_focus() || ticked == Some(true) { Stroke::new(5.0, look.warning) } else { Stroke::new(1.5, look.accent_soft) };
        ui.painter().rect_stroke(rect, 10.0, edge, StrokeKind::Outside);
        response
    }

    // ---- Folders and years --------------------------------------------------

    fn photo_folders(&mut self, ui: &mut Ui, folders: &[Album]) {
        let look = self.look;
        if self.folders.pictures.is_none() {
            return widgets::words(ui, &look, "I could not find your Pictures folder.");
        }
        widgets::words(ui, &look, if folders.is_empty() { "You have no folders inside Pictures yet. Press New folder to make one." } else { "These are the folders inside Pictures. Press one to open it." });
        let covers: Vec<Cover> = folders.iter().map(|folder| Cover { name: folder.name.clone(), count: folder.count, photo: folder.cover.clone() }).collect();
        if let Some(index) = self.covers(ui, &covers) {
            self.photos.look_at(View::Folders, Some(Place::Folder(folders[index].path.clone())));
        }
    }

    /// Everybody whose face has a name.
    fn people_covers(&mut self, ui: &mut Ui) {
        let look = self.look;
        let people = self.photos_of_people();
        let left = self.recall.left();
        widgets::words(ui, &look, &match (people.is_empty(), self.settings.know_faces) {
            (true, _) => "Nobody has a name yet. Open a picture of somebody and press Who is this. After that, I can find them in your other pictures.".to_owned(),
            (false, true) if left > 0 => format!("I am still looking through {}, so there may be more later.", crate::devices::files(left, "file", "files")),
            _ => "The people you have told me about. I may get some wrong, and you can put them right.".to_owned(),
        });
        let mut names: Vec<&String> = people.keys().collect();
        names.sort();
        let covers: Vec<Cover> = names.iter().map(|name| Cover { name: (*name).clone(), count: people[*name].len(), photo: people[*name].first().cloned() }).collect();
        if let Some(index) = self.covers(ui, &covers) {
            self.photos.look_at(View::People, Some(Place::Person(names[index].clone())));
        }
    }

    /// The ticked photographs are of somebody else.
    fn not_this_person(&mut self, name: &str) {
        let chosen = self.photos.choosing.take().unwrap_or_default();
        for path in &chosen {
            for face in self.recall.faces(path).unwrap_or_default() {
                if self.recall.names.who(&face).is_some_and(|(who, _)| who == name) {
                    self.recall.names.not(&face, Some(name));
                }
            }
        }
        self.recall.names_changed();
        self.say(format!("Thank you. I have taken {} out of the ones of {name}. The pictures themselves are not changed.", crate::devices::files(chosen.len(), "photograph", "photographs")));
    }

    fn year_list(&mut self, ui: &mut Ui, photos: &[Item]) {
        let look = self.look;
        widgets::words(ui, &look, "By the year each picture was taken, as far as the picture says.");
        let mut covers: Vec<(i32, Cover)> = Vec::new();
        // They are in order, so each year is in one piece.
        for item in photos {
            let year = item.taken.year();
            match covers.last_mut() {
                Some((last, cover)) if *last == year => cover.count += 1,
                _ => covers.push((year, Cover { name: year.to_string(), count: 1, photo: Some(item.clone()) })),
            }
        }
        let (years, covers): (Vec<i32>, Vec<Cover>) = covers.into_iter().unzip();
        if let Some(index) = self.covers(ui, &covers) {
            self.photos.look_at(View::Years, Some(Place::Year(years[index])));
        }
    }

    /// Folders or years, each with its newest picture on the front.
    fn covers(&mut self, ui: &mut Ui, covers: &[Cover]) -> Option<usize> {
        let look = self.look;
        let (columns, rows, size) = layout::pictures(ui, &look, covers.len(), 78.0 * look.scale);
        let many = columns * rows.max(1);
        let pages = covers.len().div_ceil(many).max(1);
        let page = self.photos.page.min(pages - 1);
        let start = page * many;
        let mut picked = None;
        for (row, these) in covers[start..covers.len().min(start + many)].chunks(columns).enumerate() {
            ui.horizontal_top(|ui| {
                for (column, cover) in these.iter().enumerate() {
                    let count = crate::devices::files(cover.count, "photograph", "photographs");
                    let name = format!("{}, {count}", cover.name);
                    ui.vertical(|ui| {
                        ui.set_width(size.x);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let response = match &cover.photo {
                            Some(photo) => self.thumbnail(ui, photo, &name, size, None),
                            None => {
                                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                                ui.painter().rect_filled(rect, 10.0, look.navigation);
                                Icon::Folder.paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(64.0, 64.0)), look.on_dark);
                                let edge = if response.has_focus() { Stroke::new(5.0, look.warning) } else { Stroke::new(1.5, look.accent_soft) };
                                ui.painter().rect_stroke(rect, 10.0, edge, StrokeKind::Outside);
                                response
                            }
                        };
                        ui.label(egui::RichText::new(&cover.name).font(look.bold(20.0)).color(look.on_dark));
                        ui.label(egui::RichText::new(count).font(look.text(18.0)).color(look.on_dark_soft));
                        if response.clicked() {
                            picked = Some(start + row * columns + column);
                        }
                    });
                }
            });
        }
        let mut turn = page;
        layout::page_turner(ui, &look, &mut turn, pages);
        if turn != page {
            self.photos.turn_to(turn);
        }
        picked
    }

    // ---- Moving and naming --------------------------------------------------

    pub fn move_photos_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let chosen = self.photos.choosing.clone().unwrap_or_default();
        let (_, folders) = self.photo_lists();
        widgets::words(ui, &look, &format!("{} chosen. You can undo it afterwards.", crate::devices::files(chosen.len(), "photograph is", "photographs are")));
        if widgets::button(ui, &look, Some(Icon::Folder), "Put them in a new folder", Style::Main).clicked() {
            self.photos.naming = Some((Naming::NewForChosen, String::new()));
            self.photos.wrong = None;
            self.open_sheet(Sheet::NameFolder);
        }
        let page = ui.make_persistent_id("folders to move to");
        let mut at = ui.data(|data| data.get_temp::<usize>(page)).unwrap_or(0);
        const SHOWN: usize = 9;
        let pages = folders.len().div_ceil(SHOWN).max(1);
        at = at.min(pages - 1);
        let these = &folders[at * SHOWN..folders.len().min((at + 1) * SHOWN)];
        let counts: Vec<String> = these.iter().map(|folder| crate::devices::files(folder.count, "photograph", "photographs")).collect();
        let tiles: Vec<Tile> = these.iter().zip(&counts).map(|(folder, count)| Tile { icon: Some(Icon::Folder), title: &folder.name, about: count, kind: Press::Open }).collect();
        if let Some(index) = layout::tiles(ui, &look, 230.0, 3, &tiles) {
            self.close_sheets(&ctx);
            self.move_photos(&chosen, &these[index].path, &these[index].name, &ctx);
        }
        layout::page_turner(ui, &look, &mut at, pages);
        ui.data_mut(|data| data.insert_temp(page, at));
    }

    pub fn folder_title(&self) -> &'static str {
        if matches!(self.photos.naming, Some((Naming::Rename, _))) { "What should it be called?" } else { "Make a new folder" }
    }

    pub fn name_folder_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width() - 4.0;
        let Some((what, name)) = &mut self.photos.naming else { return };
        let what = *what;
        let field = widgets::wording(ui, &look, "Name of the folder, such as Christmas 2025", name, width, true);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if field.changed() {
            self.photos.wrong = None;
        }
        if let Some(wrong) = &self.photos.wrong {
            widgets::subheading(ui, &look, wrong);
        }
        let words = match what {
            Naming::New => "Make the folder",
            Naming::NewForChosen => "Make it and move them",
            Naming::Rename => "Save the name",
        };
        if widgets::button(ui, &look, None, words, Style::Main).clicked() || enter {
            self.name_folder(&ctx);
        }
    }

    fn name_folder(&mut self, ctx: &Context) {
        let (Some((what, name)), Some(pictures)) = (self.photos.naming.clone(), self.folders.pictures.clone()) else { return };
        let old = match &self.photos.place {
            Some(Place::Folder(folder)) => Some(folder.clone()),
            _ => None,
        };
        let result = match (&old, what) {
            (Some(folder), Naming::Rename) => albums::rename(folder, &name),
            _ => albums::create(&pictures, &name),
        };
        let folder = match result {
            Ok(folder) => folder,
            Err(why) => {
                self.photos.wrong = Some(why);
                return;
            }
        };
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.photos.naming = None;
        self.close_sheets(ctx);
        match what {
            Naming::NewForChosen => {
                let chosen = self.photos.choosing.clone().unwrap_or_default();
                return self.move_photos(&chosen, &folder, &name, ctx);
            }
            Naming::New => self.say(format!("I have made the folder “{name}”.")),
            Naming::Rename => {
                // Shown under its new name straight away, before the next look round.
                if let Some(old) = old {
                    self.favourite_moved(&old, &folder);
                    for item in &mut self.files {
                        if let Ok(rest) = item.path.strip_prefix(&old) {
                            item.path = folder.join(rest);
                        }
                    }
                    if let Some(own) = self.settings.own_picture.as_ref().and_then(|path| path.strip_prefix(&old).ok()) {
                        self.settings.own_picture = Some(folder.join(own));
                        self.settings_changed(ctx);
                    }
                }
                self.photos.look_at(View::Folders, Some(Place::Folder(folder)));
                self.say(format!("The folder is called “{name}” now."));
            }
        }
        self.photos.lists = None;
        self.look_for_files(ctx);
    }

    /// Moves them, and stays where the user is so that the next can follow.
    pub fn move_photos(&mut self, photos: &[PathBuf], folder: &Path, name: &str, ctx: &Context) {
        let (moved, failed) = albums::add(photos, folder, true);
        self.photos.choosing = None;
        if moved.0.is_empty() && failed == 0 {
            return self.say("They are in that folder already.");
        }
        let place = if self.folders.pictures.as_deref() == Some(folder) { "in Pictures, and not in a folder,".to_owned() } else { format!("in “{name}”") };
        let count = crate::devices::files(moved.0.len(), "photograph is", "photographs are");
        self.say(match failed {
            0 => format!("{count} {place} now. Press Undo that to put them back."),
            _ => format!("{count} {place} now. {failed} could not be moved."),
        });
        self.moved(&moved, false);
        self.photos.undo = Some(moved).filter(|moved| !moved.0.is_empty());
        self.look_for_files(ctx);
    }

    /// The list on the screen follows at once, before the next look round.
    fn moved(&mut self, moved: &Moved, back: bool) {
        for (now, before) in &moved.0 {
            let (from, to) = if back { (now, before) } else { (before, now) };
            if let Some(item) = self.files.iter_mut().find(|item| item.path == *from) {
                item.path = to.clone();
                item.folder = to.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
            }
            self.recall.moved(from, to);
            self.favourite_moved(from, to);
            if self.settings.own_picture.as_ref() == Some(from) {
                self.settings.own_picture = Some(to.clone());
            }
        }
        self.photos.lists = None;
    }

    pub fn remove_album(&mut self, name: &str, ctx: &Context) {
        let (Some(Place::Folder(folder)), Some(pictures)) = (self.photos.place.clone(), self.folders.pictures.clone()) else { return };
        match albums::remove(&folder, &pictures) {
            Ok(moved) => {
                self.moved(&moved, false);
                self.photos.look_at(View::Folders, None);
                self.say(format!("The folder “{name}” is gone. Its photographs are safe in Pictures."));
                self.photos.undo = Some(moved).filter(|moved| !moved.0.is_empty());
                self.look_for_files(ctx);
            }
            Err(why) => self.say(why),
        }
    }

    /// After photographs were moved from somewhere else than this page.
    pub fn keep_undo(&mut self, moved: Moved, ctx: &Context) {
        self.moved(&moved, false);
        self.photos.undo = Some(moved).filter(|moved| !moved.0.is_empty());
        self.look_for_files(ctx);
    }

    pub fn undo_move(&mut self, ctx: &Context) {
        let Some(moved) = self.photos.undo.take() else { return };
        self.moved(&moved, true);
        let failed = albums::undo(moved);
        self.say(if failed == 0 { "They are back where they were.".to_owned() } else { format!("{failed} could not be put back. They are still in Pictures.") });
        self.look_for_files(ctx);
    }

    fn one_photo(&mut self, ui: &mut Ui, photos: &[&Item], at: usize) {
        let look = self.look;
        let item = photos[at];
        let mut go_to = None;
        let mut change = false;
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, match self.photos.place {
                Some(Place::Folder(_)) => "Back to the folder",
                Some(Place::Year(_)) => "Back to the year",
                Some(Place::Person(_)) => "Back to this person",
                None if self.photos.view == View::Favourites => "Back to your favourites",
                None => "Back to all photographs",
            }, Style::Plain).clicked() {
                self.photos.showing = None;
            }
            // Both buttons always stay in the same place, even at either end.
            ui.add_enabled_ui(at > 0, |ui| {
                if widgets::button(ui, &look, None, "Previous", Style::Main).clicked() {
                    go_to = Some(at - 1);
                }
            });
            ui.add_enabled_ui(at + 1 < photos.len(), |ui| {
                if widgets::button(ui, &look, None, "Next", Style::Main).clicked() {
                    go_to = Some(at + 1);
                }
            });
            let starred = self.favourites.has(&item.path);
            let (sign, words) = if starred { (Icon::Starred, "Take out of favourites") } else { (Icon::Star, "Add to favourites") };
            if widgets::button(ui, &look, Some(sign), words, Style::Plain).clicked() {
                self.set_favourites(&[item.path.clone()], !starred, &format!("“{}”", item.name));
            }
            if widgets::button(ui, &look, Some(Icon::Palette), "Change this picture", Style::Plain).clicked() {
                change = true;
            }
            if widgets::button(ui, &look, Some(Icon::People), "Who is this?", Style::Plain).clicked() {
                if self.settings.know_faces { self.open_sheet(Sheet::Faces) } else { self.dialog = Some(Dialog::KnowFaces) }
            }
            if widgets::button(ui, &look, None, "Closer", Style::Outline).clicked() {
                self.photos.zoom = (self.photos.zoom * 1.5).min(5.0);
            }
            if self.photos.zoom > 1.0 && widgets::button(ui, &look, None, "Whole picture", Style::Outline).clicked() {
                self.photos.zoom = 1.0;
            }
            if widgets::button(ui, &look, None, "Use as my background", Style::Outline).clicked() {
                let ctx = ui.ctx().clone();
                self.settings.own_picture = Some(item.path.clone());
                self.settings.background = companion_core::settings::Background::Own;
                self.settings_changed(&ctx);
                self.say("That is your background now. You can change it in Settings, under Colours and pictures.");
            }
        });
        widgets::words(ui, &look, &format!("{}, {}, in {}", item.name, day(item.taken), item.folder));
        let room = vec2(ui.available_width(), (ui.ctx().content_rect().height() * 0.6).max(300.0));
        let zoom = self.photos.zoom;
        let mut open = false;
        match self.photos.get(item, LARGE) {
            Picture::Ready(texture) => {
                let whole = texture.resolution_vec2();
                let size = whole * (room.x / whole.x).min(room.y / whole.y).min(2.0) * zoom;
                ScrollArea::both().id_salt(&item.path).max_height(room.y).auto_shrink(false).show(ui, |ui| {
                    let area = vec2(size.x.max(ui.available_width()), size.y);
                    let (rect, response) = ui.allocate_exact_size(area, Sense::hover());
                    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &item.name));
                    egui::Image::new(texture).paint_at(ui, Rect::from_center_size(rect.center(), size));
                });
            }
            Picture::Loading => widgets::words(ui, &look, "Loading your photograph…"),
            Picture::Elsewhere => {
                widgets::words(ui, &look, "I can't show this kind of photograph here, but another app can.");
                open = widgets::button(ui, &look, None, "Open it", Style::Main).clicked();
            }
        }
        if open {
            self.open(&item.path, &ui.ctx().clone());
        }
        if change {
            let path = photos[at].path.clone();
            self.touch_up(path, &ui.ctx().clone());
        }
        if let Some(next) = go_to {
            self.photos.showing = Some(photos[next].path.clone());
            self.photos.zoom = 1.0;
            self.photos.pictures.retain(|(_, size), _| *size == SMALL);
        }
    }
}
