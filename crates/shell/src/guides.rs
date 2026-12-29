//! The guides from the store: which are added, which entry is open, and showing
//! television and films on the whole screen.

use crate::{app::App, sheets::Sheet, widgets::Icon};
use chrono::Datelike;
use companion_core::{
    guides::{Entry, Guide, Recipe, Shelf, month_name},
    intent::{Page, today},
    storage::Store,
};
use companion_platform::{self as platform, Call};
use eframe::egui::Context;
use std::path::PathBuf;

pub struct Guides {
    pub shelf: Shelf,
    /// The guide on the screen. With none, it is the list of them all.
    pub open: Option<Guide>,
    pub entry: Option<Entry>,
    pub people: u32,
    pub step: usize,
    pub typed: String,
    pub section: String,
    pub month: u32,
    pub form: Recipe,
    pub wrong: Option<&'static str>,
    show: Option<(Call, String)>,
    folder: PathBuf,
}

impl Guides {
    pub fn new(store: &Store, folder: PathBuf) -> Self {
        Self { shelf: store.load("guides").0, open: None, entry: None, people: 1, step: 0, typed: String::new(), section: String::new(), month: today().month(), form: Recipe { serves: 2, ..Recipe::default() }, wrong: None, show: None, folder }
    }

    /// The programme or service that is open on the whole screen.
    pub fn showing(&self) -> Option<&str> {
        self.show.as_ref().map(|(_, name)| name.as_str())
    }
}

pub fn icon_of(guide: Guide) -> Icon {
    match guide {
        Guide::Plants => Icon::Leaf,
        Guide::Cooking => Icon::Pot,
        Guide::Technology => Icon::Phone,
        Guide::Entertainment => Icon::Film,
    }
}

/// These need a browser that can play what the services lock.
pub fn needs_whole_screen(entry: &Entry) -> bool {
    ["Television", "Films and series", "Radio and music"].contains(&entry.section.as_str())
}

impl App {
    pub fn save_shelf(&mut self) -> bool {
        let saved = self.store.save("guides", &self.guides.shelf).is_ok();
        if !saved {
            self.say("I could not save that. The disk may be full.");
        }
        saved
    }

    pub fn open_guide(&mut self, guide: Option<Guide>) {
        self.guides.open = guide;
        self.guides.typed.clear();
        self.guides.section.clear();
        self.list_page = 0;
    }

    pub fn add_guide(&mut self, guide: Guide, add: bool, ctx: &Context) {
        let before = self.guides.shelf.clone();
        self.guides.shelf.added.retain(|one| *one != guide);
        if add {
            self.guides.shelf.added.push(guide);
        }
        if !self.save_shelf() {
            self.guides.shelf = before;
            return;
        }
        self.close_sheets(ctx);
        self.open_guide(add.then_some(guide));
        self.say(if add { format!("The {} is yours now.", guide.name()) } else { format!("The {} is gone from your list. You can add it again, and anything you wrote in it is kept.", guide.name()) });
    }

    /// From words such as "a recipe for banana bread".
    pub fn look_in_guide(&mut self, guide: Guide, sought: &str, ctx: &Context) {
        self.go(Page::Hobbies, ctx);
        if !self.guides.shelf.has(guide) {
            self.open_guide(None);
            self.open_sheet(Sheet::Addon(guide));
            return self.say(format!("The {} can help with that. You can add it here.", guide.name()));
        }
        self.open_guide(Some(guide));
        let found = if sought.is_empty() { Vec::new() } else { self.guides.shelf.find(guide, sought) };
        match found.first() {
            Some(first) if found.len() == 1 => {
                self.say(format!("Here is {}.", first.name));
                self.open_page_of_guide(first.clone());
            }
            _ => {
                self.guides.typed = sought.to_owned();
                self.say(if sought.is_empty() || !found.is_empty() { format!("This is the {}.", guide.name()) } else { format!("There is nothing about {sought} in the {}. You can look on the internet.", guide.name()) });
            }
        }
    }

    pub fn open_page_of_guide(&mut self, entry: Entry) {
        self.guides.people = entry.serves.max(1);
        self.guides.step = 0;
        self.guides.entry = Some(entry);
        self.open_sheet(Sheet::Entry);
    }

    pub fn print_entry(&mut self, ctx: &Context) {
        let Some(entry) = &self.guides.entry else { return };
        let (title, words) = (entry.name.clone(), entry.words(self.guides.people));
        let guide = self.guides.open.unwrap_or(Guide::Plants);
        self.print_words(icon_of(guide), guide.name(), &title, true, &words, ctx);
    }

    /// The jobs for the month that is shown, as plain writing.
    pub fn jobs_said(&self) -> String {
        let day = chrono::NaiveDate::from_ymd_opt(today().year(), self.guides.month, 1).unwrap_or_else(today);
        self.guides.shelf.jobs(day).iter().map(|(name, job)| format!("{name}: {job}")).collect::<Vec<_>>().join("\n")
    }

    pub fn print_jobs(&mut self, ctx: &Context) {
        let title = format!("Garden jobs for {}", month_name(self.guides.month));
        self.print_words(Icon::Leaf, Guide::Plants.name(), &title, true, &self.jobs_said(), ctx);
    }

    pub fn keep_recipe(&mut self, ctx: &Context) {
        let form = &self.guides.form;
        self.guides.wrong = match (form.name.trim().is_empty(), form.needed.trim().is_empty() && form.steps.trim().is_empty()) {
            (true, _) => Some("Please give it a name."),
            (_, true) => Some("Please write what it needs, or what to do."),
            _ => None,
        };
        if self.guides.wrong.is_some() {
            return;
        }
        let recipe = Recipe { name: form.name.trim().to_owned(), serves: form.serves.clamp(1, 50), ..form.clone() };
        let entry = recipe.entry();
        self.guides.shelf.keep(recipe);
        if self.save_shelf() {
            self.close_sheets(ctx);
            self.say(format!("I have kept your recipe for {}.", entry.name));
            self.open_page_of_guide(entry);
        }
    }

    /// Only ever an address that is written in the guide.
    pub fn open_service(&mut self, ctx: &Context) {
        let Some(entry) = self.guides.entry.clone().filter(|entry| entry.web.starts_with("https://")) else { return };
        self.close_sheets(ctx);
        if !needs_whole_screen(&entry) || !platform::can_call() {
            self.visit(&entry.web, ctx);
            return self.say(if needs_whole_screen(&entry) { "This has opened in Internet. Some films and programmes only play in Firefox, which a helper can install.".to_owned() } else { format!("This is the website of {}.", entry.name) });
        }
        self.stop_speaking();
        self.end_show();
        // Both use the folder where the user is signed in.
        self.stop_watching();
        match platform::open_show(&entry.web, &self.guides.folder) {
            Ok(show) => {
                self.guides.show = Some((show, entry.name.clone()));
                // Not spoken over the programme.
                self.show(&format!("{} is opening. To come back, press the Home button on the screen.", entry.name));
            }
            Err(why) => self.say(why),
        }
    }

    pub fn end_show(&mut self) {
        if let Some((_, name)) = self.guides.show.take() {
            self.show(&format!("{name} is closed."));
        }
    }

    pub fn guides_work(&mut self) {
        if self.guides.show.as_mut().is_some_and(|(show, _)| !show.is_open()) {
            self.end_show();
        }
    }

    /// What Home says about hobbies: this month's first job in the garden.
    pub fn hobby_said(&self) -> String {
        if let Some(name) = self.guides.showing() {
            return format!("{name} is open");
        }
        let shelf = &self.guides.shelf;
        match shelf.jobs(today()).first() {
            Some((name, _)) if shelf.has(Guide::Plants) && !shelf.mine.is_empty() => format!("A job for your {}", name.to_lowercase()),
            _ => "Guides to enjoy".into(),
        }
    }
}
