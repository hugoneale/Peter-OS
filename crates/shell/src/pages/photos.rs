use super::files::day;
use crate::{
    app::App,
    widgets::{self, Style},
};
use companion_core::files::{Item, Kind};
use eframe::egui::{
    self, ColorImage, Context, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
    WidgetInfo, vec2,
};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use std::{
    collections::HashMap,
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
    wanted: Sender<Key>,
    loaded: Receiver<(Key, Option<ColorImage>)>,
}

const PER_PAGE: usize = 6;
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
        Self { page: 0, showing: None, zoom: 1.0, pictures: HashMap::new(), wanted, loaded }
    }

    pub fn close(&mut self) {
        self.showing = None;
        self.page = 0;
        self.zoom = 1.0;
        self.pictures.clear();
    }

    fn receive(&mut self, ctx: &Context) {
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
        self.pictures.entry(key.clone()).or_insert_with(|| {
            if skip || wanted.send(key).is_err() { Picture::Elsewhere } else { Picture::Loading }
        })
    }
}

pub fn read(path: &Path, size: u32) -> Option<ColorImage> {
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
    let image = image.into_rgba8();
    let shape = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(shape, &image))
}

impl App {
    pub fn photos_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        self.photos.receive(ui.ctx());
        let photos: Vec<Item> = self.files.iter().filter(|item| item.kind == Kind::Photo).cloned().collect();
        if let Some(at) = self.photos.showing.as_ref().and_then(|path| photos.iter().position(|p| p.path == *path)) {
            return self.one_photo(ui, &photos, at);
        }
        widgets::heading(ui, &look, "Pictures");
        if photos.is_empty() {
            let text = if self.is_looking_for_files() { "Looking for your photographs…" } else { "I could not find any photographs on this computer." };
            widgets::words(ui, &look, text);
            return;
        }
        let pages = photos.len().div_ceil(PER_PAGE);
        self.photos.page = self.photos.page.min(pages - 1);
        let page = self.photos.page;
        widgets::words(ui, &look, &format!("Press a photograph to see it larger. Page {} of {pages}.", page + 1));
        let mut turn = page;
        ui.horizontal_wrapped(|ui| {
            if page > 0 && widgets::button(ui, &look, None, "Newer photographs", Style::Plain).clicked() {
                turn = page - 1;
            }
            if page + 1 < pages && widgets::button(ui, &look, None, "Older photographs", Style::Plain).clicked() {
                turn = page + 1;
            }
        });
        let width = (ui.available_width() - 28.0) / 3.0;
        let shown = &photos[page * PER_PAGE..photos.len().min((page + 1) * PER_PAGE)];
        for row in shown.chunks(3) {
            ui.horizontal(|ui| {
                for item in row {
                    let (rect, response) = ui.allocate_exact_size(vec2(width, width * 0.66), Sense::click());
                    let name = format!("Photograph {}, {}", item.name, day(item.changed));
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
                    ui.painter().rect_filled(rect, 10.0, look.navigation);
                    match self.photos.get(item, SMALL) {
                        Picture::Ready(texture) => {
                            egui::Image::new(texture).uv(widgets::crop(texture.resolution_vec2(), rect.size())).corner_radius(10).paint_at(ui, rect);
                        }
                        state => {
                            let text = if matches!(state, Picture::Loading) { "Loading…" } else { &item.name };
                            let words = ui.painter().layout(text.to_owned(), look.text(18.0), look.on_dark, width - 24.0);
                            ui.painter().galley(rect.center() - words.size() / 2.0, words, look.on_dark);
                        }
                    }
                    let edge = if response.has_focus() { Stroke::new(5.0, look.warning) } else { Stroke::new(1.5, look.accent_soft) };
                    ui.painter().rect_stroke(rect, 10.0, edge, StrokeKind::Outside);
                    if response.clicked() {
                        self.photos.showing = Some(item.path.clone());
                        self.photos.zoom = 1.0;
                    }
                }
            });
        }
        if turn != page {
            self.photos.page = turn;
            self.photos.pictures.clear();
        }
    }

    fn one_photo(&mut self, ui: &mut Ui, photos: &[Item], at: usize) {
        let look = self.look;
        let item = &photos[at];
        let mut go_to = None;
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Back to all photographs", Style::Plain).clicked() {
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
            self.open(&item.path);
        }
        if let Some(next) = go_to {
            self.photos.showing = Some(photos[next].path.clone());
            self.photos.zoom = 1.0;
            self.photos.pictures.retain(|(_, size), _| *size == SMALL);
        }
    }
}
