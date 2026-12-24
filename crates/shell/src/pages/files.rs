use crate::{
    app::App,
    devices::Screen,
    widgets::{self, Icon, Style},
};
use chrono::{Local, TimeDelta};
use companion_core::{
    intent::Page,
    files::{Item, Kind, Search},
    letters,
};
use companion_platform::{OfficeApp, has_office};
use eframe::egui::{Align, Layout, Ui};

#[derive(Default)]
pub struct FileList {
    text: String,
    base: Search,
}

impl FileList {
    pub fn search(&mut self, search: Search) {
        self.text = search.text.clone();
        self.base = search;
    }

    pub fn only(&mut self, name: impl Into<String>) {
        self.text = name.into();
        self.base = Search::default();
    }

    pub fn shows(&self, item: &Item) -> bool {
        Search { text: self.text.clone(), ..self.base }.matches(item)
    }

    fn is_filtered(&self) -> bool {
        !self.text.is_empty() || self.base != Search::default()
    }
}

const MOST_SHOWN: usize = 30;

impl App {
    pub fn files_page(&mut self, ui: &mut Ui) {
        if self.devices.screen != Screen::Files {
            return self.devices_page(ui);
        }
        let look = self.look;
        widgets::heading(ui, &look, "My Files");
        self.copy_panel(ui);
        if let Some(name) = self.devices.sending.as_ref().map(|device| device.name.clone()) {
            widgets::words(ui, &look, &format!("Press Copy beside each file you would like on “{name}”."));
            if widgets::button(ui, &look, None, "I have finished copying", Style::Main).clicked() {
                self.devices.sending = None;
                self.say(format!("When you want to take “{name}” out, press Connected devices, then Safe to remove."));
            }
        } else {
            self.device_tiles(ui);
            if widgets::button(ui, &look, Some(Icon::Stick), "Connected devices", Style::Plain).clicked() {
                self.devices.screen = Screen::List;
            }
        }
        widgets::subheading(ui, &look, "On this computer");
        let width = ui.available_width();
        widgets::field(ui, &look, "Type a word from its name", &mut self.list.text, width, true);
        if let Some(when) = self.list.base.when {
            let kind = self.list.base.kind.map_or("Files", |kind| match kind {
                Kind::Document => "Letters and documents",
                Kind::Spreadsheet => "Spreadsheets",
                Kind::Presentation => "Presentations",
                Kind::Photo => "Photographs",
                Kind::Film => "Films",
                Kind::Music => "Music",
            });
            let from = when.from.format("%A, %-d %B");
            let dates = if when.from == when.to { format!("from {from}") } else { format!("from {from} to {}", when.to.format("%A, %-d %B")) };
            widgets::words(ui, &look, &format!("Showing: {kind} {dates}"));
        }
        if self.list.is_filtered() && widgets::button(ui, &look, None, "Show everything again", Style::Outline).clicked() {
            self.list = FileList::default();
        }
        self.file_rows(ui, None);
    }

    pub fn documents_page(&mut self, ui: &mut Ui) {
        if self.letter.is_some() {
            return self.letter_page(ui);
        }
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::heading(ui, &look, "Documents");
        self.document_kinds(ui);
        widgets::words(ui, &look, "Write something new, or open something you have already written.");
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Document), "Write a letter", Style::Main).clicked() {
                self.new_letter(&ctx);
            }
            self.office_button(ui, OfficeApp::Word, Style::Plain);
        });
        self.file_rows(ui, Some(Kind::Document));
    }

    /// Letters, spreadsheets and slides are all kinds of document.
    fn document_kinds(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            for (icon, name, page) in [(Icon::Document, "Letters", Page::Documents), (Icon::Grid, "Spreadsheets", Page::Spreadsheets), (Icon::Slides, "Slides", Page::Presentations)] {
                let here = self.page == page;
                let shown = widgets::button(ui, &look, Some(icon), name, if here { Style::Main } else { Style::Outline });
                ui.ctx().accesskit_node_builder(shown.id, |node| node.set_selected(here));
                if shown.clicked() && !here {
                    self.go(page, &ctx);
                }
            }
        });
    }

    pub fn office_page(&mut self, ui: &mut Ui, app: OfficeApp) {
        let look = self.look;
        let (title, kind) = match app {
            OfficeApp::PowerPoint => ("Slides", Kind::Presentation),
            _ => ("Spreadsheets", Kind::Spreadsheet),
        };
        widgets::heading(ui, &look, title);
        self.document_kinds(ui);
        widgets::words(ui, &look, "Open one you already have, or start a new one.");
        self.office_button(ui, app, Style::Main);
        self.file_rows(ui, Some(kind));
    }

    fn office_button(&mut self, ui: &mut Ui, app: OfficeApp, style: Style) {
        let look = self.look;
        // Checked once a minute at most, because it asks Windows each time.
        let key = eframe::egui::Id::unique(("office", app.name(), ui.input(|i| i.time) as u64 / 60));
        let installed = ui.data(|data| data.get_temp(key)).unwrap_or_else(|| {
            let found = has_office(app);
            ui.data_mut(|data| data.insert_temp(key, found));
            found
        });
        if installed {
            if widgets::button(ui, &look, None, &format!("Open {}", app.name()), style).clicked() {
                self.open_office(app);
            }
        } else if app != OfficeApp::Word {
            widgets::words(ui, &look, &format!("{} is not on this computer. A helper can install it.", app.name()));
        }
    }

    fn file_rows(&mut self, ui: &mut Ui, kind: Option<Kind>) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mut found = self
            .files
            .iter()
            .filter(|item| kind.is_none_or(|kind| kind == item.kind) && self.list.shows(item));
        let items: Vec<Item> = found.by_ref().take(MOST_SHOWN).cloned().collect();
        let more = found.count();
        if items.is_empty() {
            let text = if self.is_looking_for_files() { "Looking through your files…" } else { "There is nothing here yet." };
            widgets::subheading(ui, &look, text);
            return;
        }
        widgets::subheading(ui, &look, if more > 0 { "The newest ones" } else { "What I found" });
        widgets::panel(ui, &look, |ui| {
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 130.0 * look.scale);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        widgets::ink(ui, &look, &item.name, 20.0, true);
                        let about = format!("{} in {}, {}", item.kind.name(), item.folder, day(item.changed));
                        widgets::ink(ui, &look, &about, 18.0, false);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let sending = self.devices.sending.as_ref().and_then(|device| Some((device.name.clone(), device.place.clone()?)));
                        let action = if sending.is_some() { "Copy" } else { "Open" };
                        if !widgets::named_button(ui, &look, action, &format!("{action} {}", item.name), Style::Outline).clicked() {
                            return;
                        }
                        match sending {
                            Some((name, place)) => self.copy_files(vec![item.path.clone()], place, format!("Copying “{}”", item.name), format!("on “{name}”"), &ctx),
                            None => self.open_item(item, &ctx),
                        }
                    });
                });
            }
        });
        if more > 0 {
            widgets::words(ui, &look, &format!("There are {more} more. Use My Files to look for one by name."));
        }
    }

    pub fn open_item(&mut self, item: &Item, ctx: &eframe::egui::Context) {
        let ours = item.path.parent().is_some_and(|folder| folder.ends_with("Companion Letters"));
        if ours && item.path.extension().is_some_and(|ext| ext == "txt") {
            if let Ok(text) = letters::load(&item.path) {
                self.go(companion_core::intent::Page::Documents, ctx);
                self.letter = Some(super::letter::Letter::opened(item.path.clone(), text));
                self.say(format!("Here is “{}”. Changes save by themselves.", item.name));
                return;
            }
        }
        self.open(&item.path, ctx);
    }
}

pub fn day(when: chrono::DateTime<Local>) -> String {
    let today = Local::now().date_naive();
    match today - when.date_naive() {
        days if days == TimeDelta::zero() => "today".into(),
        days if days == TimeDelta::days(1) => "yesterday".into(),
        days if days < TimeDelta::days(7) && days > TimeDelta::zero() => when.format("last %A").to_string(),
        _ => when.format("%-d %B %Y").to_string(),
    }
}
