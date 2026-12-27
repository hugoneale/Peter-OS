use crate::{
    suggest,
    app::App,
    devices::Screen,
    layout::{self, Kind as Act, Tile},
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use chrono::{Local, TimeDelta};
use companion_core::words::Where;
use companion_core::{
    intent::Page,
    files::{Item, Kind, Search},
    letters,
    office::Sort,
};
use companion_platform::{OfficeApp, has_office};
use eframe::egui::{Frame, Margin, Role, Ui};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

/// The kinds down the side of My Files.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Group {
    #[default]
    Everything,
    Documents,
    Pictures,
    Music,
    Films,
    Downloads,
}

impl Group {
    const ALL: [(Self, Icon, &'static str); 6] = [
        (Self::Everything, Icon::Folder, "Everything"),
        (Self::Documents, Icon::Document, "Documents"),
        (Self::Pictures, Icon::Photo, "Pictures"),
        (Self::Music, Icon::Music, "Music"),
        (Self::Films, Icon::Film, "Films"),
        (Self::Downloads, Icon::Backup, "Downloads"),
    ];

    fn has(self, item: &Item, downloads: Option<&Path>) -> bool {
        match self {
            Self::Everything => true,
            Self::Documents => is_document(item.kind),
            Self::Pictures => item.kind == Kind::Photo,
            Self::Music => item.kind == Kind::Music,
            Self::Films => item.kind == Kind::Film,
            Self::Downloads => downloads.is_some_and(|folder| item.path.starts_with(folder)),
        }
    }
}

fn is_document(kind: Kind) -> bool {
    matches!(kind, Kind::Document | Kind::Spreadsheet | Kind::Presentation)
}

#[derive(Default)]
pub struct FileList {
    group: Group,
    text: String,
    base: Search,
    /// Files that are about what was typed, and when the last letter was typed.
    about: HashSet<PathBuf>,
    typed_at: Option<Instant>,
    /// Which files suit, for each of the kinds, and what that was worked out for.
    /// There may be tens of thousands, so it is not done for every picture of the screen.
    listed: Option<(Suits, Listed)>,
}

/// The round of looking for files, what was typed, and how many are about it.
type Suits = (u64, String, Search, usize);
/// By their places in the list of all files.
type Listed = Rc<[Vec<usize>; 6]>;

impl FileList {
    pub fn search(&mut self, search: Search) {
        self.group = Group::Everything;
        self.text = search.text.clone();
        self.base = search;
    }

    pub fn only(&mut self, name: impl Into<String>) {
        self.group = Group::Everything;
        self.text = name.into();
        self.base = Search::default();
    }

    pub fn shows(&self, item: &Item) -> bool {
        Search { text: self.text.clone(), ..self.base }.matches(item) || self.about.contains(&item.path)
    }

    fn is_filtered(&self) -> bool {
        !self.text.is_empty() || self.base != Search::default()
    }
}

impl App {
    /// The files that suit what is looked for, for each of `Group::ALL`.
    fn listed(&mut self) -> Listed {
        let suits = (self.files_round, self.list.text.clone(), self.list.base.clone(), self.list.about.len());
        if let Some((of, listed)) = &self.list.listed
            && *of == suits
        {
            return listed.clone();
        }
        let downloads = self.folders.downloads.as_deref();
        let mut listed: [Vec<usize>; 6] = Default::default();
        for (at, item) in self.files.iter().enumerate().filter(|(_, item)| self.list.shows(item)) {
            for ((group, _, _), list) in Group::ALL.iter().zip(&mut listed) {
                if group.has(item, downloads) {
                    list.push(at);
                }
            }
        }
        let listed = Rc::new(listed);
        self.list.listed = Some((suits, listed.clone()));
        listed
    }

    pub fn files_page(&mut self, ui: &mut Ui) {
        if self.devices.screen != Screen::Files {
            return self.devices_page(ui);
        }
        let look = self.look;
        if self.devices.sending.is_some() {
            widgets::heading(ui, &look, "My Files");
        } else if widgets::header(ui, &look, "My Files", "Everything you have saved, in one place.", |ui| {
            let devices = widgets::button(ui, &look, Some(Icon::Stick), "Connected devices", Style::Plain).clicked();
            if widgets::button(ui, &look, Some(Icon::Folder), "Where I look", Style::Plain).clicked() {
                self.open_sheet(Sheet::LookIn);
            }
            devices
        }) {
            self.devices.screen = Screen::List;
        }
        self.copy_panel(ui);
        if let Some(name) = self.devices.sending.as_ref().map(|device| device.name.clone()) {
            widgets::words(ui, &look, &format!("Press Copy beside each file you would like on “{name}”."));
            if widgets::button(ui, &look, None, "I have finished copying", Style::Main).clicked() {
                self.devices.sending = None;
                self.say(format!("When you want to take “{name}” out, press Connected devices, then Safe to remove."));
            }
        } else {
            self.device_tiles(ui);
        }
        let (files, before) = (&self.files, &self.words.before);
        let typed = self.list.text.clone();
        let looked = widgets::search(ui, &look, "Look for a file. Type its name, or what it is about", &mut self.list.text, false, &|typed| suggest::for_files(typed, files, before));
        if typed != self.list.text {
            // What is typed is looked for in all of them, from the first page.
            self.list.group = Group::Everything;
            self.list_page = 0;
            self.list.about.clear();
            self.list.typed_at = Some(Instant::now());
        }
        // Names are looked through at once, and what is inside after a short rest.
        const REST: Duration = Duration::from_millis(300);
        if let Some(rested) = self.list.typed_at.map(|at| at.elapsed()) {
            if rested < REST {
                ui.ctx().request_repaint_after(REST - rested);
            } else {
                self.list.typed_at = None;
                if self.list.text.trim().chars().count() > 2 && self.list.base == Search::default() {
                    self.list.about = self.files_about(&self.list.text);
                }
            }
        }
        if looked && !self.list.text.trim().is_empty() {
            let text = self.list.text.clone();
            self.searched(Where::Files, &text);
        }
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
        self.file_groups(ui);
    }

    /// The kinds down the side, and the files of the one that is chosen.
    fn file_groups(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let listed = self.listed();
        let counts = [0, 1, 2, 3, 4, 5].map(|at| listed[at].len());
        let here = self.list.group;
        let items = &listed[Group::ALL.iter().position(|(group, _, _)| *group == here).unwrap_or_default()];
        let files = &self.files;
        let looking = self.is_looking_for_files();
        let sending = self.devices.sending.as_ref().and_then(|device| Some((device.name.clone(), device.place.clone()?)));
        let act = if sending.is_some() { "Copy" } else { "Open" };
        let mut chosen = None;
        let wide = ui.available_width() >= 760.0 * look.scale;
        if !wide {
            let names = Group::ALL.map(|(group, _, name)| (name, group == here));
            chosen = widgets::segments(ui, &look, Role::RadioButton, &names).map(|index| Group::ALL[index].0);
        }
        let tall = layout::room_left(ui, 20.0).max(280.0);
        let panel = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui, f32)| {
            let bottom = ui.cursor().top() + tall - 12.0;
            Frame::new().fill(look.surface).stroke(look.edge()).corner_radius(14).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(tall - 22.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                add(ui, bottom);
            });
        };
        let page = &mut self.list_page;
        let mut open = None;
        let mut list = |ui: &mut Ui, bottom: f32| {
            if items.is_empty() {
                return widgets::ink(ui, &look, if looking { "Looking through your files…" } else { "There is nothing here. If you expected something, press Where I look." }, 20.0, true);
            }
            // As many as there is room for, and the rest on the next page.
            let each = widgets::file_height(ui, &look) + 4.0;
            let room = |foot: f32| ((bottom - ui.cursor().top() - foot) / each).floor().max(3.0) as usize;
            let shown = if items.len() <= room(4.0) { items.len() } else { room(56.0 * look.scale.sqrt()) };
            let pages = items.len().div_ceil(shown);
            *page = (*page).min(pages - 1);
            for item in items.iter().skip(*page * shown).take(shown).filter_map(|at| files.get(*at)) {
                let about = format!("{}, {}", item.folder, day(item.changed));
                if widgets::file(ui, &look, super::devices::kind_icon(Some(item.kind)), &item.name, &about, act).clicked() {
                    open = Some(item.clone());
                }
            }
            if pages > 1 {
                let words = format!("Page {} of {pages}", *page + 1);
                widgets::at_foot(ui, "files", bottom, |ui| {
                    ui.horizontal(|ui| {
                        let room = ui.available_width() - layout::turner_width(ui, &look, &words) - 6.0;
                        ui.add_space(room.max(0.0));
                        match layout::turner(ui, &look, &words, *page > 0, *page + 1 < pages) {
                            Some(true) => *page += 1,
                            Some(false) => *page -= 1,
                            None => {}
                        }
                    });
                });
            }
        };
        if wide {
            let gap = ui.spacing().item_spacing.x;
            let left = (260.0 * look.scale).min(ui.available_width() * 0.34).floor();
            let right = ui.available_width() - left - gap;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left);
                    panel(ui, &mut |ui, _| {
                        for ((group, icon, name), count) in Group::ALL.into_iter().zip(counts) {
                            if widgets::kind(ui, &look, icon, name, count, group == here).clicked() {
                                chosen = Some(group);
                            }
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.set_width(right);
                    panel(ui, &mut list);
                });
            });
        } else {
            panel(ui, &mut list);
        }
        if let Some(group) = chosen {
            self.list.group = group;
            self.list_page = 0;
        }
        if let Some(item) = open {
            match sending {
                Some((name, place)) => self.copy_files(vec![item.path.clone()], place, format!("Copying “{}”", item.name), format!("on “{name}”"), &ctx),
                None => self.open_item(&item, &ctx),
            }
        }
    }

    pub fn documents_page(&mut self, ui: &mut Ui) {
        if self.letter.is_some() {
            return self.letter_page(ui);
        }
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::header(ui, &look, "Documents", "Write something new, or open something you have already written.", |ui| {
            self.office_button(ui, OfficeApp::Word, Style::Plain);
            if widgets::button(ui, &look, Some(Icon::Add), "Write a letter", Style::Main).clicked() {
                self.new_letter(&ctx);
            }
        });
        self.document_kinds(ui);
        self.file_rows(ui, Kind::Document);
    }

    /// Letters, spreadsheets and slides are all kinds of document.
    fn document_kinds(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        const KINDS: [(&str, Page, bool); 4] = [("Letters", Page::Documents, false), ("Spreadsheets", Page::Spreadsheets, false), ("Slides", Page::Presentations, false), ("Favourites", Page::Documents, true)];
        let kinds = KINDS.map(|(name, page, starred)| (name, self.page == page && self.favourite_documents == starred));
        if let Some(index) = widgets::segments(ui, &look, Role::Tab, &kinds).filter(|index| !kinds[*index].1) {
            let (_, page, starred) = KINDS[index];
            if self.go(page, &ctx) {
                self.favourite_documents = starred;
            }
        }
    }

    pub fn office_page(&mut self, ui: &mut Ui, app: OfficeApp) {
        let look = self.look;
        let (title, kind) = match app {
            OfficeApp::PowerPoint => ("Slides", Kind::Presentation),
            _ => ("Spreadsheets", Kind::Spreadsheet),
        };
        widgets::header(ui, &look, title, "Open one you already have, or start a new one.", |ui| self.office_button(ui, app, Style::Main));
        self.document_kinds(ui);
        self.file_rows(ui, kind);
    }

    fn office_button(&mut self, ui: &mut Ui, app: OfficeApp, style: Style) {
        let look = self.look;
        if self.desk.is_possible() {
            let (name, sort) = match app {
                OfficeApp::Word => ("New document", Sort::Words),
                OfficeApp::Excel => ("New spreadsheet", Sort::Sheet),
                OfficeApp::PowerPoint => ("New slides", Sort::Slides),
            };
            if widgets::button(ui, &look, Some(crate::office::icon_of(sort)), name, style).clicked() {
                let ctx = ui.ctx().clone();
                self.ask_for_name(sort, &ctx);
            }
            return;
        }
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
            widgets::words(ui, &look, &format!("{} is not on this computer. A helper can install it{}.", app.name(), if cfg!(windows) { ", or LibreOffice from libreoffice.org, which is free and opens inside Companion" } else { "" }));
        }
    }

    fn file_rows(&mut self, ui: &mut Ui, kind: Kind) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let starred = self.favourite_documents;
        let listed = self.listed();
        let files = &self.files;
        let found: Vec<&Item> = if starred {
            files.iter().filter(|item| is_document(item.kind) && self.favourites.has(&item.path)).collect()
        } else {
            listed[0].iter().filter_map(|at| files.get(*at)).filter(|item| item.kind == kind).collect()
        };
        if found.is_empty() {
            let text = if self.is_looking_for_files() { "Looking through your files…" } else if starred { "You have no favourites yet. Press the star beside a letter, spreadsheet or slides, and it will be here too." } else { "There is nothing here yet." };
            widgets::subheading(ui, &look, text);
            return;
        }
        let count = found.len();
        let kinds = if count == 1 { "1 file".to_owned() } else { format!("{count} files") };
        widgets::subheading(ui, &look, &format!("{kinds}, newest first"));
        let sending = self.devices.sending.as_ref().and_then(|device| Some((device.name.clone(), device.place.clone()?)));
        // As many as there is room for, and the rest on the next page.
        let gap = ui.spacing().item_spacing.x;
        let columns = layout::columns(ui.available_width(), 270.0 * look.scale, gap, count, 5);
        let rows = layout::rows_that_fit(ui, 24.0 * if sending.is_some() { 3.0 } else { 2.0 } * look.scale + 34.0, 2, 64.0);
        let shown = columns * rows;
        let start = self.list_page.min((count - 1) / shown) * shown;
        let items: Vec<Item> = found[start..(start + shown).min(count)].iter().map(|item| (*item).clone()).collect();
        let act = if sending.is_some() { "Copy" } else { "Open" };
        let abouts: Vec<_> = items.iter().map(|item| format!("In {}, {}", item.folder, day(item.changed))).collect();
        let tiles: Vec<_> = items.iter().zip(&abouts).map(|(item, about)| Tile { icon: Some(super::devices::kind_icon(Some(item.kind))), title: &item.name, about, kind: Act::Action(act) }).collect();
        // Nothing but copying is offered while files are being copied.
        let stars: Vec<bool> = if sending.is_some() { Vec::new() } else { items.iter().map(|item| self.favourites.has(&item.path)).collect() };
        if let Some((index, star)) = layout::starred(ui, &look, 270.0, 5, &tiles, &stars, 64.0, 110.0) {
            let item = &items[index];
            if star {
                return self.set_favourites(&[item.path.clone()], !stars[index], &format!("“{}”", item.name));
            }
            match sending {
                Some((name, place)) => self.copy_files(vec![item.path.clone()], place, format!("Copying “{}”", item.name), format!("on “{name}”"), &ctx),
                None => self.open_item(item, &ctx),
            }
        }
        layout::page_turner(ui, &look, &mut self.list_page, count.div_ceil(shown));
    }

    /// Gives these a star, or takes it away. The files stay where they are.
    pub fn set_favourites(&mut self, paths: &[PathBuf], on: bool, what: &str) {
        let before = self.favourites.clone();
        for path in paths {
            if on { self.favourites.add(path) } else { self.favourites.remove(path) }
        }
        if self.store.save("favourite-files", &self.favourites).is_err() {
            self.favourites = before;
            return self.say("I could not save that. The disk may be full.");
        }
        let are = if paths.len() == 1 { "is" } else { "are" };
        self.say(if on { format!("{what} {are} in your favourites now.") } else { format!("{what} {are} out of your favourites. Nothing has been deleted.") });
    }

    /// A star goes with a picture that was moved.
    pub fn favourite_moved(&mut self, from: &Path, to: &Path) {
        if self.favourites.moved(from, to) {
            let _ = self.store.save("favourite-files", &self.favourites);
        }
    }

    pub fn open_item(&mut self, item: &Item, ctx: &eframe::egui::Context) {
        let ours = item.path.parent().is_some_and(|folder| folder.ends_with("Companion Letters"));
        if ours && item.path.extension().is_some_and(|ext| ext == "txt") {
            if self.holds_letter(ctx) {
                return;
            }
            if let Ok(text) = letters::load(&item.path) {
                if !self.go(companion_core::intent::Page::Documents, ctx) {
                    return;
                }
                self.letter = Some(super::letter::Letter::opened(item.path.clone(), text));
                self.say(format!("Here is “{}”. Changes save by themselves.", item.name));
                return;
            }
        }
        if !self.work_on(&item.path, ctx) {
            self.open(&item.path, ctx);
        }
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
