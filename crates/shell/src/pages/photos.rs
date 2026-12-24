use super::files::day;
use crate::{
    app::{App, Dialog},
    layout,
    widgets::{self, Icon, Style},
};
use companion_core::{
    albums::{self, Album, Moved},
    files::{Item, Kind},
};
use eframe::egui::{
    self, ColorImage, Context, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
    WidgetInfo, vec2,
};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbaImage};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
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
    /// Showing the albums, instead of every photograph.
    pub albums: bool,
    pub album: Option<PathBuf>,
    /// The photographs ticked so far, while choosing some.
    pub choosing: Option<Vec<PathBuf>>,
    /// Picking the album that the ticked ones go into.
    placing: bool,
    naming: Option<(Naming, String)>,
    /// What the last move did, so that it can be put back.
    undo: Option<Moved>,
    wanted: Sender<Key>,
    loaded: Receiver<(Key, Option<ColorImage>)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Naming {
    New,
    /// A new album for the ticked photographs.
    NewForChosen,
    Rename,
}

/// How many small pictures are kept ready. About 30 megabytes.
const KEPT: usize = 40;
const SMALL: u32 = 480;
const LARGE: u32 = 2400;

impl Photos {
    pub fn new(ctx: &Context) -> Self {
        let (wanted, wants) = channel::<Key>();
        let (send, loaded) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for key in wants {
                // A damaged picture must not stop the others from loading.
                let image = std::panic::catch_unwind(|| read(&key.0, key.1)).ok().flatten();
                if send.send((key, image)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { page: 0, showing: None, zoom: 1.0, pictures: HashMap::new(),
 order: VecDeque::new(), albums: false, album: None, choosing: None, placing: false, naming: None, undo: None, wanted, loaded }
    }

    pub fn close(&mut self) {
        self.showing = None;
        self.page = 0;
        self.zoom = 1.0;
        self.pictures.clear();
        self.order.clear();
        self.album = None;
        self.choosing = None;
        self.placing = false;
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

    pub fn open_album(&mut self, album: Option<PathBuf>) {
        self.close();
        self.albums = true;
        self.album = album;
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
        // Small versions of online-only pictures would each start a download.
        let skip = item.online_only && size == SMALL;
        if size == SMALL && !self.pictures.contains_key(&key) {
            self.order.push_back(key.clone());
        }
        self.pictures.entry(key.clone()).or_insert_with(|| {
            if skip || wanted.send(key).is_err() { Picture::Elsewhere } else { Picture::Loading }
        })
    }
}

pub fn read(path: &Path, size: u32) -> Option<ColorImage> {
    let image = read_whole(path, size)?;
    let shape = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(shape, &image))
}

/// The right way up, and no larger than this.
pub fn read_whole(path: &Path, size: u32) -> Option<RgbaImage> {
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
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
    pub fn photos_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        // A picture that was being changed is still there when coming back.
        if self.touch_page(ui) {
            return;
        }
        self.photos.receive(&ctx);
        let every: Vec<Item> = self.files.iter().filter(|item| item.kind == Kind::Photo).cloned().collect();
        let photos: Vec<Item> = match &self.photos.album {
            Some(album) => every.iter().filter(|item| item.path.parent() == Some(album)).cloned().collect(),
            None => every.clone(),
        };
        if let Some(at) = self.photos.showing.as_ref().and_then(|path| photos.iter().position(|p| p.path == *path)) {
            return self.one_photo(ui, &photos, at);
        }
        widgets::heading(ui, &look, "Pictures");
        ui.horizontal_wrapped(|ui| {
            for (name, icon, albums) in [("All pictures", Icon::Photo, false), ("Albums", Icon::Album, true)] {
                let here = self.photos.albums == albums;
                let shown = widgets::button(ui, &look, Some(icon), name, if here { Style::Main } else { Style::Outline });
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_selected(here));
                if shown.clicked() {
                    self.photos.open_album(None);
                    self.photos.albums = albums;
                }
            }
        });
        self.copy_panel(ui);
        if self.photos.undo.is_some() && widgets::button(ui, &look, None, "Undo that", Style::Main).clicked() {
            self.undo_move(&ctx);
        }
        if self.photos.placing {
            return self.choose_album(ui, &every);
        }
        if self.photos.albums {
            if let (Some(pictures), Some(album)) = (self.folders.pictures.clone(), self.photos.album.clone()) {
                if let Some(folder) = widgets::place(ui, &look, &albums::place(&pictures, &album)) {
                    let top = folder == pictures;
                    return self.photos.open_album((!top).then_some(folder));
                }
                self.album_buttons(ui);
            } else {
                return self.album_list(ui, &every);
            }
        }
        if photos.is_empty() {
            let text = match (self.is_looking_for_files(), &self.photos.album) {
                (true, _) => "Looking for your photographs…",
                (_, Some(_)) => "This album is empty. Go to All pictures, press Choose photographs, and add some.",
                _ => "I could not find any photographs on this computer.",
            };
            return widgets::words(ui, &look, text);
        }
        self.photo_grid(ui, &photos);
    }

    fn photo_grid(&mut self, ui: &mut Ui, photos: &[Item]) {
        let look = self.look;
        // Measured where the pictures begin, one drawing ago.
        let place = egui::Id::unique("photo grid");
        let (columns, rows, size) = ui.data(|data| data.get_temp(place)).unwrap_or((3, 2, vec2(300.0, 200.0)));
        let many = columns * rows;
        let pages = photos.len().div_ceil(many);
        self.photos.page = self.photos.page.min(pages - 1);
        let page = self.photos.page;
        let mut turn = page;
        let mut choosing = self.photos.choosing.clone();
        let press = match &choosing {
            Some(chosen) => format!("Press each photograph you want. {} chosen.", chosen.len()),
            None => "Press a photograph to see it larger.".into(),
        };
        widgets::words(ui, &look, &format!("{press} Page {} of {pages}.", page + 1));
        ui.horizontal_wrapped(|ui| {
            if page > 0 && widgets::button(ui, &look, None, "Newer photographs", Style::Plain).clicked() {
                turn = page - 1;
            }
            if page + 1 < pages && widgets::button(ui, &look, None, "Older photographs", Style::Plain).clicked() {
                turn = page + 1;
            }
            match &choosing {
                None => {
                    if widgets::button(ui, &look, Some(Icon::Tick), "Choose photographs", Style::Outline).clicked() {
                        choosing = Some(Vec::new());
                    }
                }
                Some(chosen) => {
                    if !chosen.is_empty() && widgets::button(ui, &look, Some(Icon::Album), "Add to an album", Style::Main).clicked() {
                        self.photos.placing = true;
                    }
                    if widgets::button(ui, &look, None, "Stop choosing", Style::Outline).clicked() {
                        choosing = None;
                    }
                }
            }
        });
        let now = layout::pictures(ui, &look, photos.len(), 0.0);
        if now != (columns, rows, size) {
            ui.data_mut(|data| data.insert_temp(place, now));
            ui.ctx().request_repaint();
        }
        let shown = &photos[page * many..photos.len().min((page + 1) * many)];
        for row in shown.chunks(columns) {
            ui.horizontal(|ui| {
                for item in row {
                    let ticked = choosing.as_ref().map(|chosen| chosen.contains(&item.path));
                    let name = format!("Photograph {}, {}", item.name, day(item.changed));
                    if self.thumbnail(ui, item, &name, size, ticked).clicked() {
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
        if turn != page {
            self.photos.turn_to(turn);
        }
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
                let text = if matches!(state, Picture::Loading) { "Loading…" } else { &item.name };
                let words = ui.painter().layout(text.to_owned(), look.text(18.0), look.on_dark, size.x - 24.0);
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

    // ---- Albums -----------------------------------------------------------

    fn album_list(&mut self, ui: &mut Ui, photos: &[Item]) {
        let look = self.look;
        let Some(pictures) = self.folders.pictures.clone() else {
            return widgets::words(ui, &look, "I could not find your Pictures folder.");
        };
        widgets::words(ui, &look, "Each album is a folder inside Pictures. Any folder you already had there is an album too.");
        self.name_form(ui, Naming::New, "Make a new album");
        let albums = albums::list(&pictures, photos);
        if let Some(album) = self.album_tiles(ui, &albums, "") {
            self.photos.open_album(Some(album.path));
        }
    }

    fn choose_album(&mut self, ui: &mut Ui, photos: &[Item]) {
        let look = self.look;
        let chosen = self.photos.choosing.as_ref().map_or(0, Vec::len);
        widgets::subheading(ui, &look, &format!("Which album should {} go in?", crate::devices::files(chosen, "photograph", "photographs")));
        if widgets::button(ui, &look, None, "Go back to choosing", Style::Outline).clicked() {
            self.photos.placing = false;
        }
        self.name_form(ui, Naming::NewForChosen, "Put them in a new album");
        let Some(pictures) = self.folders.pictures.clone() else { return };
        let albums = albums::list(&pictures, photos);
        if let Some(album) = self.album_tiles(ui, &albums, "Put in ") {
            self.dialog = Some(Dialog::AddToAlbum { album: album.path, name: album.name, count: chosen });
        }
    }

    fn album_tiles(&mut self, ui: &mut Ui, albums: &[Album], action: &str) -> Option<Album> {
        let look = self.look;
        let (columns, rows, size) = layout::pictures(ui, &look, albums.len(), 56.0 * look.scale);
        let many = columns * rows.max(2);
        let pages = albums.len().div_ceil(many).max(1);
        self.photos.page = self.photos.page.min(pages - 1);
        let page = self.photos.page;
        let mut turn = page;
        if pages > 1 {
            ui.horizontal_wrapped(|ui| {
                widgets::words(ui, &look, &format!("Page {} of {pages}.", page + 1));
                if page > 0 && widgets::button(ui, &look, None, "Earlier albums", Style::Plain).clicked() {
                    turn = page - 1;
                }
                if page + 1 < pages && widgets::button(ui, &look, None, "More albums", Style::Plain).clicked() {
                    turn = page + 1;
                }
            });
        }
        let mut picked = None;
        for row in albums.iter().skip(page * many).take(many).collect::<Vec<_>>().chunks(columns) {
            ui.horizontal_top(|ui| {
                for album in row {
                    let count = crate::devices::files(album.count, "photograph", "photographs");
                    let name = format!("{action}{}, {count}", album.name);
                    ui.vertical(|ui| {
                        ui.set_width(size.x);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let response = match &album.cover {
                            Some(cover) => self.thumbnail(ui, cover, &name, size, None),
                            None => {
                                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                                ui.painter().rect_filled(rect, 10.0, look.navigation);
                                Icon::Album.paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(64.0, 64.0)), look.on_dark);
                                let edge = if response.has_focus() { Stroke::new(5.0, look.warning) } else { Stroke::new(1.5, look.accent_soft) };
                                ui.painter().rect_stroke(rect, 10.0, edge, StrokeKind::Outside);
                                response
                            }
                        };
                        ui.label(egui::RichText::new(&album.name).font(look.bold(20.0)).color(look.on_dark));
                        ui.label(egui::RichText::new(count).font(look.text(18.0)).color(look.on_dark_soft));
                        if response.clicked() {
                            picked = Some((*album).clone());
                        }
                    });
                }
            });
        }
        if turn != page {
            self.photos.turn_to(turn);
        }
        picked
    }

    fn album_buttons(&mut self, ui: &mut Ui) {
        let look = self.look;
        self.name_form(ui, Naming::Rename, "Change its name");
        if self.photos.naming.is_none() && widgets::button(ui, &look, None, "Remove this album", Style::Outline).clicked() {
            let name = self.photos.album.as_ref().and_then(|album| album.file_name()).unwrap_or_default().to_string_lossy().into_owned();
            self.dialog = Some(Dialog::RemoveAlbum(name));
        }
    }

    /// A button that turns into a box for the name.
    fn name_form(&mut self, ui: &mut Ui, what: Naming, button: &str) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut done = None;
        match &mut self.photos.naming {
            Some((naming, name)) if *naming == what => {
                let field = widgets::wording(ui, &look, "Name of the album", name, 520.0, true);
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal_wrapped(|ui| {
                    if widgets::button(ui, &look, None, "Save the name", Style::Main).clicked() || enter {
                        done = Some(true);
                    }
                    if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
                        done = Some(false);
                    }
                });
            }
            _ => {
                if widgets::button(ui, &look, Some(Icon::Album), button, Style::Plain).clicked() {
                    let old = self.photos.album.as_ref().filter(|_| what == Naming::Rename).and_then(|album| album.file_name());
                    self.photos.naming = Some((what, old.unwrap_or_default().to_string_lossy().into_owned()));
                }
            }
        }
        match done {
            Some(true) => self.name_album(&ctx),
            Some(false) => self.photos.naming = None,
            None => {}
        }
    }

    fn name_album(&mut self, ctx: &Context) {
        let (Some((what, name)), Some(pictures)) = (self.photos.naming.clone(), self.folders.pictures.clone()) else { return };
        let result = match (&self.photos.album, what) {
            (Some(album), Naming::Rename) => albums::rename(album, &name),
            _ => albums::create(&pictures, &name),
        };
        let album = match result {
            Ok(album) => album,
            Err(why) => return self.say(why),
        };
        let name = album.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.photos.naming = None;
        match what {
            Naming::NewForChosen => {
                let count = self.photos.choosing.as_ref().map_or(0, Vec::len);
                self.dialog = Some(Dialog::AddToAlbum { album, name, count });
            }
            Naming::New => {
                self.photos.open_album(Some(album));
                self.say(format!("I have made the album “{name}”."));
            }
            Naming::Rename => {
                // Shown under its new name straight away, before the next look round.
                if let Some(old) = self.photos.album.clone() {
                    for item in &mut self.files {
                        if let Ok(rest) = item.path.strip_prefix(&old) {
                            item.path = album.join(rest);
                        }
                    }
                    if let Some(own) = self.settings.own_picture.as_ref().and_then(|path| path.strip_prefix(&old).ok()) {
                        self.settings.own_picture = Some(album.join(own));
                        self.settings_changed(ctx);
                    }
                }
                self.photos.open_album(Some(album));
                self.say(format!("The album is called “{name}” now."));
            }
        }
        self.look_for_files(ctx);
    }

    pub fn add_to_album(&mut self, album: PathBuf, name: &str, moving: bool, ctx: &Context) {
        let chosen = self.photos.choosing.take().unwrap_or_default();
        self.photos.open_album(Some(album.clone()));
        if !moving {
            let title = format!("Copying {}", crate::devices::files(chosen.len(), "photograph", "photographs"));
            return self.copy_files(chosen, album, title, format!("in the album “{name}”"), ctx);
        }
        let (moved, failed) = albums::add(&chosen, &album, true);
        let count = crate::devices::files(moved.0.len(), "photograph is", "photographs are");
        self.say(match failed {
            0 => format!("{count} in “{name}” now. Press Undo that to put them back."),
            _ => format!("{count} in “{name}” now. {failed} could not be moved."),
        });
        self.photos.undo = Some(moved).filter(|moved| !moved.0.is_empty());
        self.look_for_files(ctx);
    }

    pub fn remove_album(&mut self, name: &str, ctx: &Context) {
        let (Some(album), Some(pictures)) = (self.photos.album.clone(), self.folders.pictures.clone()) else { return };
        match albums::remove(&album, &pictures) {
            Ok(moved) => {
                self.photos.open_album(None);
                self.say(format!("The album “{name}” is gone. Its photographs are safe in Pictures."));
                self.photos.undo = Some(moved).filter(|moved| !moved.0.is_empty());
                self.look_for_files(ctx);
            }
            Err(why) => self.say(why),
        }
    }

    fn undo_move(&mut self, ctx: &Context) {
        let Some(moved) = self.photos.undo.take() else { return };
        let failed = albums::undo(moved);
        self.say(if failed == 0 { "They are back where they were.".to_owned() } else { format!("{failed} could not be put back. They are still in Pictures.") });
        self.look_for_files(ctx);
    }

    fn one_photo(&mut self, ui: &mut Ui, photos: &[Item], at: usize) {
        let look = self.look;
        let item = &photos[at];
        let mut go_to = None;
        let mut change = false;
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, if self.photos.album.is_some() { "Back to the album" } else { "Back to all photographs" }, Style::Plain).clicked() {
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
            if widgets::button(ui, &look, Some(Icon::Palette), "Change this picture", Style::Plain).clicked() {
                change = true;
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
        widgets::words(ui, &look, &format!("{}, {}", item.name, day(item.changed)));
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
