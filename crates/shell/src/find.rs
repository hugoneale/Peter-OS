//! One search for everything the user has: files and what is inside them,
//! people, the calendar, guides, settings and Companion's own screens. It goes by
//! what is meant, on this computer, and no AI service is asked. Nothing is kept:
//! it looks at what is there now. Email and money are locked, so they are only
//! offered, and looked in after a yes.

use crate::{
    app::{App, MORE, PLACES, WATCH, page_name},
    calendar::now,
    chat::{Shown, best_line},
    devices,
    guides::icon_of,
    pages::{calendar::sort_icon, devices::kind_icon, files::day, help, settings::Part},
    reader,
    sheets::Sheet,
    widgets::Icon,
};
use chrono::NaiveDate;
use companion_core::{
    calendar::{Event, clock, day_said},
    files::{Item, Kind},
    games,
    guides::{Entry, Guide},
    intent::{Page, today},
    people::{People, Person},
};
use companion_sense::find::{LEAST, Wanted};
use eframe::egui::Context;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

/// Where something that was found leads.
#[derive(Clone)]
pub enum To {
    File(Item),
    /// The words were inside it, on this page.
    Inside { item: Item, page: usize, line: String },
    Photos(Vec<Item>),
    Person(u64),
    Day(NaiveDate),
    Entry(Guide, Box<Entry>),
    Page(Page),
    Part(Part),
    Lesson(usize),
    Game(games::Kind),
    Journal(NaiveDate),
    Web(String),
    /// A programme or a film, on one of the user's services.
    Show(Box<companion_core::watch::Show>),
}

#[derive(Clone)]
pub struct Thing {
    pub icon: Icon,
    pub title: String,
    pub about: String,
    pub to: To,
    score: f32,
    /// When it was written or changed: of two as good as each other, the newer is first.
    when: Option<NaiveDate>,
}

/// Fewer than this are worth reading through.
const MOST: usize = 40;
/// Much worse answers than the best are left out.
const NEAR: f32 = 0.75;
/// Good enough to be what was meant, even when an AI could be asked instead.
const SURE: f32 = 0.8;
/// More pictures than this are shown together.
const FEW: usize = 3;

fn kind_words(kind: Kind) -> &'static str {
    match kind {
        Kind::Document => "document letter",
        Kind::Spreadsheet => "spreadsheet excel table",
        Kind::Presentation => "slides presentation",
        Kind::Photo => "photograph picture",
        Kind::Film => "film video",
        Kind::Music => "music song",
    }
}

/// Other words for Companion's own screens.
fn page_words(page: Page) -> &'static str {
    match page {
        Page::Internet => "internet browser website web google",
        Page::Money => "budget bills savings bank spending",
        Page::Documents => "letters write writing typing word",
        Page::Map => "maps directions route walk drive journey bus train places",
        Page::Spreadsheets => "excel table sums",
        Page::Presentations => "presentation powerpoint",
        Page::Photos => "photographs photos camera albums",
        Page::Email => "mail inbox messages",
        Page::Files => "folders downloads saved usb stick",
        Page::Help => "lessons stuck",
        Page::Settings => "options preferences",
        Page::Scam => "fraud suspicious fake",
        Page::Weather => "forecast rain temperature",
        Page::News => "headlines newspaper",
        Page::Calendar => "diary appointments reminders birthdays",
        Page::People => "contacts family friends telephone numbers",
        Page::Player => "songs videos",
        Page::Games => "puzzles",
        Page::Hobbies => "guides plants recipes",
        Page::Watch => "television tv telly iplayer youtube disney netflix facebook films programmes series",
        Page::Home => "",
    }
}

fn part_words(part: Part) -> &'static str {
    match part {
        Part::Hard => "deaf blind memory dementia disabled disability stroke accessibility profile simple",
        Part::Reading => "font text large",
        Part::Looks => "wallpaper dark light contrast",
        Part::Needs => "mouse arthritis tremor magnify",
        Part::Typing => "keyboard spelling",
        Part::Voice => "speech speaking microphone",
        Part::Assistant => "claude chatgpt gemini",
        Part::Privacy => "password lock security passcode",
        Part::Backups => "drive stick copy",
        Part::Around => "wifi broadband network volume loudness brightness",
        Part::Starting => "startup login",
        Part::Watch => "television tv iplayer youtube disney netflix facebook streaming",
        Part::Updates => "update upgrade latest newest",
    }
}

/// The next time something is on, or the last if it is over.
fn next_day(event: &Event, today: NaiveDate) -> NaiveDate {
    if event.date >= today {
        return event.date;
    }
    today.iter_days().take(367).find(|day| event.is_on(*day)).unwrap_or(event.date)
}

/// How somebody is described, and everything they can be found by.
fn person_said(person: &Person, people: &People) -> (String, String) {
    let ties: String = person.ties.iter().map(|tie| format!(" {} {}", tie.how, people.get(tie.to).map_or("", |other| other.name.as_str()))).collect();
    // Nobody who has died is offered to be rung, or has a birthday to come.
    if !person.is_living() {
        let years = person.years();
        let about: Vec<&str> = [person.who.trim(), if years.is_empty() { "Has died" } else { &years }].into_iter().filter(|text| !text.is_empty()).collect();
        return (about.join(", "), format!("contact family {}{ties}", person.who));
    }
    let about: Vec<&str> = [&person.who, person.number(), &person.email].into_iter().map(|text| text.trim()).filter(|text| !text.is_empty()).collect();
    let mut words = format!("contact {} {} {} {}", person.who, person.phone, person.mobile, person.address);
    if !person.number().is_empty() {
        words += " telephone phone number";
    }
    if !person.address.is_empty() {
        words += " address";
    }
    // The company in an email address says nothing about them.
    for email in person.emails() {
        words += &format!(" email {}", email.split('@').next().unwrap_or_default());
    }
    words += &ties;
    if let Some(day) = person.born.and_then(|born| born.next(today())) {
        words += &day.format(" birthday born %-d %B").to_string();
    }
    (about.join(", "), words)
}

impl App {
    /// Everything that suits, best first. With a kind, only files of that kind.
    pub fn find_everything(&mut self, question: &str, kind: Option<Kind>) -> Vec<Thing> {
        let mut wanted = Wanted::new(question);
        if wanted.is_empty() {
            return Vec::new();
        }
        let mut found = self.find_files(&mut wanted, question, kind);
        if kind.is_none() {
            self.find_own(&mut wanted, question, &mut found);
            self.find_in_companion(&mut wanted, &mut found);
        }
        // "Garden" is a better answer to "garden" than "The garden in June".
        let long = |one: &Thing| one.title.split_whitespace().count();
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| long(a).cmp(&long(b))).then(b.when.cmp(&a.when)));
        let top = found.first().map_or(0.0, |one| one.score);
        found.retain(|one| one.score > top * NEAR);
        found.truncate(MOST);
        found
    }

    /// Files by their names and folders, and documents by what is inside them.
    fn find_files(&self, wanted: &mut Wanted, question: &str, kind: Option<Kind>) -> Vec<Thing> {
        let mut found = Vec::new();
        let mut photos: Vec<(f32, &Item)> = Vec::new();
        let mut inside: HashMap<PathBuf, _> = wanted.inside(&self.recall.index(), MOST).into_iter().map(|one| (one.path.clone(), one)).collect();
        for item in self.files.iter().filter(|item| kind.is_none_or(|kind| kind == item.kind)) {
            let score = wanted.suits(&item.name, &format!("{} {}", item.folder, kind_words(item.kind)));
            let words = inside.remove(&item.path);
            if item.kind == Kind::Photo {
                if score >= LEAST {
                    photos.push((score, item));
                }
                continue;
            }
            // Its name says enough, unless what is inside says more.
            if let Some(words) = words.filter(|words| words.score > score) {
                let line = best_line(&words.text, question);
                let about = format!("It says “{}”", line.chars().take(90).collect::<String>().trim());
                found.push(Thing { icon: kind_icon(Some(item.kind)), title: item.name.clone(), about, score: words.score, when: words.date.or(Some(item.changed.date_naive())), to: To::Inside { item: item.clone(), page: words.page, line } });
            } else if score >= LEAST {
                found.push(Thing { icon: kind_icon(Some(item.kind)), title: item.name.clone(), about: format!("{}, {}", item.folder, day(item.changed)), score, when: Some(item.changed.date_naive()), to: To::File(item.clone()) });
            }
        }
        photos.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.taken.cmp(&a.1.taken)));
        let top = photos.first().map_or(0.0, |one| one.0);
        photos.retain(|one| one.0 > top * NEAR);
        if photos.len() > FEW {
            let mut folders: Vec<&str> = Vec::new();
            for (_, item) in &photos {
                if !folders.contains(&item.folder.as_str()) {
                    folders.push(&item.folder);
                }
            }
            let about = if folders.len() > 2 { format!("In {} folders", folders.len()) } else { format!("In {}", folders.join(" and ")) };
            found.push(Thing { icon: Icon::Photo, title: devices::files(photos.len(), "photograph", "photographs"), about, score: top, when: None, to: To::Photos(photos.into_iter().map(|(_, item)| item.clone()).collect()) });
        } else {
            found.extend(photos.into_iter().map(|(score, item)| Thing { icon: Icon::Photo, title: item.name.clone(), about: format!("{}, {}", item.folder, day(item.taken)), score, when: Some(item.taken.date_naive()), to: To::File(item.clone()) }));
        }
        found
    }

    /// People, the calendar, and what the user has written or kept.
    fn find_own(&mut self, wanted: &mut Wanted, question: &str, found: &mut Vec<Thing>) {
        let mut add = |icon, title: &str, about: String, score: f32, to| {
            if score >= LEAST {
                found.push(Thing { icon, title: title.to_owned(), about, score, when: None, to });
            }
        };
        for person in &self.circle.people.0 {
            let (about, words) = person_said(person, &self.circle.people);
            // A number is the same one with or without its spaces.
            let number = !question.contains(char::is_alphabetic) && question.chars().filter(char::is_ascii_digit).count() > 3 && person.matches(question);
            // Somebody comes before their letters and photographs.
            let score = if number { 1.0 } else { wanted.suits(&person.name, &words) } * 1.05;
            add(Icon::People, &person.name, about, score, To::Person(person.id));
        }
        for (name, items) in self.photos_of_people().iter() {
            let title = format!("Photographs of {name}");
            let score = wanted.suits(&title, "photos pictures");
            add(Icon::Photo, &title, devices::files(items.len(), "photograph", "photographs"), score, To::Photos(items.clone()));
        }
        for event in &self.days.all.events {
            let date = next_day(event, today());
            let score = wanted.suits(&event.title, &format!("{} {} calendar {}", event.note, event.sort.name(), date.format("%A %B")));
            let time = event.time.map(|time| format!(" at {}", clock(time))).unwrap_or_default();
            // What is over matters less than what is to come.
            let score = if date < now().date() { score * 0.95 } else { score };
            add(sort_icon(event.sort), &event.title, format!("In your calendar, {}{time}", day_said(date, today())), score, To::Day(date));
        }
        for (date, reading) in self.weather.journal.0.iter().filter(|(_, reading)| !reading.note.is_empty()) {
            let score = wanted.suits(&reading.note, "weather journal");
            add(Icon::Weather, &reading.note, format!("In your weather journal, {}", date.format("%-d %B %Y")), score, To::Journal(*date));
        }
        for favourite in &self.web.favourites.0 {
            let score = wanted.suits(&favourite.name, "favourite website");
            add(Icon::Globe, &favourite.name, "One of your favourite websites".into(), score, To::Web(favourite.address.clone()));
        }
        if self.watch.shelf.on {
            let shelf = &self.watch.shelf;
            let mut told: Vec<&str> = Vec::new();
            for (show, about) in shelf.begun.iter().map(|one| (&one.show, format!("In Watch. {}", one.said()))).chain(shelf.later.iter().map(|show| (show, "In Watch, kept for later".to_owned()))).chain(self.watch.on_today().iter().map(|show| (show, "In Watch, on television today".to_owned()))) {
                if !told.contains(&show.name.as_str()) {
                    told.push(&show.name);
                    add(Icon::Television, &show.name, about, wanted.suits(&show.name, "watch television programme show"), To::Show(Box::new(show.clone())));
                }
            }
        }
    }

    /// Companion's own screens, settings, lessons, puzzles and the guides that were added.
    fn find_in_companion(&self, wanted: &mut Wanted, found: &mut Vec<Thing>) {
        let mut add = |icon, title: &str, about: &str, score: f32, to| {
            if score >= LEAST {
                found.push(Thing { icon, title: title.to_owned(), about: about.to_owned(), score, when: None, to });
            }
        };
        const MORE_PLACES: [(Icon, Page); 3] = [(Icon::Grid, Page::Spreadsheets), (Icon::Slides, Page::Presentations), (Icon::Shield, Page::Scam)];
        for (icon, page) in PLACES.iter().chain([&WATCH]).chain(&MORE).chain(&MORE_PLACES).filter(|(_, page)| *page != Page::Home) {
            add(*icon, page_name(*page), "A part of Companion", wanted.suits(page_name(*page), page_words(*page)), To::Page(*page));
        }
        for (part, icon, title, about) in Part::ALL {
            add(icon, title, &format!("In Settings. {about}"), wanted.suits(title, &format!("{about} {} settings", part_words(part))), To::Part(part));
        }
        for (index, (title, icon)) in help::lessons().enumerate() {
            add(icon, title, "A short lesson in Help", wanted.suits(title, "lesson help"), To::Lesson(index));
        }
        for kind in games::Kind::ALL {
            add(Icon::Dice, kind.name(), "In Games", wanted.suits(kind.name(), "game puzzle"), To::Game(kind));
        }
        for guide in Guide::ALL.into_iter().filter(|guide| self.guides.shelf.has(*guide)) {
            for entry in self.guides.shelf.entries(guide) {
                let score = wanted.suits(&entry.name, &format!("{} {} {}", entry.section, entry.about, guide.name())) * 0.95;
                add(icon_of(guide), &entry.name, &format!("In the {}", guide.name()), score, To::Entry(guide, Box::new(entry.clone())));
            }
        }
    }

    /// Shows what suits on Home. False, and nothing changes, when there is nothing.
    /// With an AI to ask instead, only what is surely meant is shown.
    pub fn show_found(&mut self, question: &str, kind: Option<Kind>, sure: bool, ctx: &Context) -> bool {
        let found = self.find_everything(question, kind);
        let Some(best) = found.first().filter(|best| !sure || best.score >= SURE) else { return false };
        let title = best.title.clone();
        if self.page != Page::Home && !self.go(Page::Home, ctx) {
            return true;
        }
        // Asked from somewhere other than the box on Home.
        if !self.chat.turns.last().is_some_and(|turn| turn.mine) {
            self.chat.add(true, question);
        }
        let more = if self.is_looking_for_files() { " I am still looking through your files, so there may be more later." } else { self.still_learning() };
        let count = found.len();
        self.chat.sought = question.trim().to_owned();
        self.chat.found = found;
        self.chat.show(Shown::Found);
        self.say(if count == 1 { format!("I found “{title}”. Press Open to see it.{more}") } else { format!("I found {count} things. The first is “{title}”.{more}") });
        true
    }

    pub fn open_found(&mut self, to: To, ctx: &Context) {
        match to {
            To::File(item) if item.kind == Kind::Photo => {
                if self.go(Page::Photos, ctx) {
                    self.photos.open_one(&item.path);
                }
            }
            To::Inside { item, page, line } if reader::can_show(&item.path) => {
                self.show_paper(&item.path, page, &line, ctx);
                self.say(format!("Here is “{}”, with the place marked.", item.name));
            }
            To::File(item) | To::Inside { item, .. } => self.open_item(&item, ctx),
            To::Photos(items) => {
                let title = devices::files(items.len(), "photograph", "photographs");
                self.chat.show(Shown::Photos { title, items });
            }
            To::Person(id) => {
                if self.go(Page::People, ctx) {
                    self.circle.open = Some(id);
                    self.open_sheet(Sheet::Reach(id));
                }
            }
            To::Day(date) => {
                if self.go(Page::Calendar, ctx) {
                    (self.days.day, self.days.shown) = (date, date);
                }
            }
            To::Entry(guide, entry) => {
                if self.go(Page::Hobbies, ctx) {
                    self.open_guide(Some(guide));
                    self.open_page_of_guide(*entry);
                }
            }
            To::Page(page) => {
                self.go(page, ctx);
            }
            To::Part(part) => self.open_settings(part, ctx),
            To::Lesson(index) => {
                if self.go(Page::Help, ctx) {
                    self.open_lesson(index);
                }
            }
            To::Game(kind) => self.open_game(kind, ctx),
            To::Journal(date) => {
                if self.go(Page::Weather, ctx) {
                    self.weather.view = crate::weather::View::Journal;
                    self.open_entry(date);
                }
            }
            To::Show(show) => self.look_at_show(*show, None, ctx),
            To::Web(address) => {
                if self.go(Page::Internet, ctx) {
                    self.search_or_open(&address, ctx);
                }
            }
        }
    }

    /// Files that are about what was typed in My Files, whatever they are called.
    pub fn files_about(&self, typed: &str) -> HashSet<PathBuf> {
        let mut wanted = Wanted::new(typed);
        let mut found: Vec<(f32, &PathBuf)> = self.files.iter().map(|item| (wanted.suits(&item.name, &format!("{} {}", item.folder, kind_words(item.kind))), &item.path)).filter(|(score, _)| *score >= LEAST).collect();
        let index = self.recall.index();
        let inside = wanted.inside(&index, 200);
        found.extend(inside.iter().map(|one| (one.score, &one.path)));
        let top = found.iter().map(|one| one.0).fold(0.0, f32::max);
        found.into_iter().filter(|one| one.0 > top * NEAR).map(|(_, path)| path.clone()).collect()
    }

    /// Names of people and of what is in the calendar, to offer under the box on Home.
    pub fn own_names(&self, typed: &str) -> Vec<(Icon, String, String)> {
        if typed.trim().is_empty() {
            return Vec::new();
        }
        let people = self.circle.people.0.iter().map(|person| (Icon::People, person.name.clone(), person.who.clone()));
        let days = self.days.all.events.iter().map(|event| (sort_icon(event.sort), event.title.clone(), "In your calendar".to_owned()));
        let begun = self.watch.shelf.begun.iter().filter(|_| self.watch.shelf.on).map(|one| (Icon::Television, format!("Watch {}", one.show.name), "Carry on watching".to_owned()));
        people.chain(days).chain(begun).collect()
    }
}
