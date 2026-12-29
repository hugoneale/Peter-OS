//! What is offered in each box: earlier searches, pages, files and people, and
//! the user's own dictionary.

use crate::{
    app::{App, MORE, PLACES, page_name},
    layout::{self, Kind, Tile},
    pages::devices::kind_icon,
    sheets::Sheet,
    typing::{self, Hint, Line, Typist},
    widgets::{self, Icon, Style},
};
use chrono::Utc;
use companion_core::{
    browse::{Command, Favourites, PageBox, Tab, host},
    files::Item,
    settings::Typing,
    words::{Before, Dictionary, Where, fits},
};
use companion_mail::Person;
use eframe::egui::{self, Context, Ui};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

/// How many whole suggestions are shown under a box.
const MOST: usize = 5;

/// Everything that is remembered for typing.
#[derive(Default)]
pub struct Words {
    pub own: Dictionary,
    pub before: Before,
    pub new_word: String,
    pub live: Live,
    /// The box on a website that is being typed in.
    pub on_page: Option<(Tab, PageBox, String)>,
    pub given: bool,
}

/// Ideas from the internet for what is being typed now.
#[derive(Default)]
pub struct Live {
    asked: String,
    typed: Option<(String, Instant)>,
    coming: Option<mpsc::Receiver<Vec<String>>>,
    found: Vec<String>,
}

impl Live {
    fn work(&mut self, typed: Option<&str>, ctx: &Context) {
        if let Some(found) = self.coming.as_ref().and_then(|coming| coming.try_recv().ok()) {
            (self.found, self.coming) = (found, None);
        }
        let Some(typed) = typed.map(str::trim).filter(|typed| typed.chars().count() > 1) else {
            *self = Self::default();
            return;
        };
        if self.typed.as_ref().is_none_or(|old| old.0 != typed) {
            self.typed = Some((typed.to_owned(), Instant::now()));
        }
        // One question for a word, and not one for every letter.
        let rested = self.typed.as_ref().is_some_and(|typed| typed.1.elapsed() > Duration::from_millis(350));
        if self.asked != typed && rested && self.coming.is_none() {
            let (send, coming) = mpsc::channel();
            let (typed, ctx) = (typed.to_owned(), ctx.clone());
            self.asked.clone_from(&typed);
            self.coming = Some(coming);
            std::thread::spawn(move || {
                let _ = send.send(companion_ai::ideas::ideas(&typed));
                ctx.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

fn put(list: &mut Vec<Hint>, hint: Hint) {
    if list.len() < MOST && !list.iter().any(|old| old.title.eq_ignore_ascii_case(&hint.title) || old.text == hint.text) {
        list.push(hint);
    }
}

/// For the internet: favourites, pages and searches from before, then ideas.
pub fn for_web(typed: &str, before: &Before, favourites: &Favourites, live: &Live) -> Vec<Hint> {
    let (now, mut list) = (Utc::now(), Vec::new());
    let short = |address: &str| address.trim_start_matches("https://").trim_start_matches("www.").trim_end_matches('/').to_owned();
    let page = |name: &str, address: &str, remembered| Hint { icon: Icon::Globe, text: address.to_owned(), title: name.to_owned(), about: short(address), remembered };
    // The address of the page that is open has not been typed.
    let typed = if host(typed).is_some() { "" } else { typed };
    let searches = before.searches(Where::Web, typed, now);
    for text in searches.iter().take(if typed.is_empty() { 3 } else { 2 }) {
        put(&mut list, Hint { remembered: true, ..Hint::new(Icon::Backup, text, "Searched before") });
    }
    for favourite in favourites.0.iter().filter(|favourite| !typed.is_empty() && (fits(&favourite.name, typed) || fits(&short(&favourite.address), typed))).take(2) {
        put(&mut list, page(&favourite.name, &favourite.address, false));
    }
    for visit in before.visits(typed, now).iter().take(2) {
        put(&mut list, page(&visit.name, &visit.address, true));
    }
    for idea in &live.found {
        put(&mut list, Hint::new(Icon::Globe, idea, "Search the internet"));
    }
    for text in searches {
        put(&mut list, Hint { remembered: true, ..Hint::new(Icon::Backup, text, "Searched before") });
    }
    list
}

pub fn for_files(typed: &str, files: &[Item], before: &Before) -> Vec<Hint> {
    let mut list = Vec::new();
    if typed.trim().is_empty() {
        return before.searches(Where::Files, "", Utc::now()).into_iter().take(3).map(|text| Hint { remembered: true, ..Hint::new(Icon::Backup, text, "Looked for before") }).collect();
    }
    for item in files.iter().filter(|item| fits(&item.name, typed)).take(MOST) {
        put(&mut list, Hint::new(kind_icon(Some(item.kind)), &item.name, &item.folder));
    }
    list
}

/// What can be asked for at Home, in the words that are understood.
const REQUESTS: [&str; 10] = ["Carry on watching", "Suggest something to watch", "Write a letter", "What was I doing?", "How much have I spent this month?", "Make the writing bigger", "Make the writing smaller", "What time is it?", "Turn off the computer", "Go to the normal desktop"];

/// `names` are of people and of what is in the calendar, each with a few words about it.
pub fn for_home(typed: &str, files: &[Item], before: &Before, names: &[(Icon, String, String)]) -> Vec<Hint> {
    let mut list = Vec::new();
    let earlier = before.searches(Where::Home, typed, Utc::now());
    for text in earlier.iter().take(if typed.trim().is_empty() { 3 } else { 1 }) {
        put(&mut list, Hint { remembered: true, ..Hint::new(Icon::Backup, text, "Asked before") });
    }
    if typed.trim().is_empty() {
        return list;
    }
    for (icon, page) in PLACES.iter().chain([&crate::app::WATCH]).chain(&MORE).filter(|(_, page)| fits(page_name(*page), typed) || fits(&format!("Open {}", page_name(*page)), typed)).take(2) {
        put(&mut list, Hint::new(*icon, format!("Open {}", page_name(*page)), ""));
    }
    for (icon, name, about) in names.iter().filter(|(_, name, _)| fits(name, typed)).take(2) {
        put(&mut list, Hint::new(*icon, name, about));
    }
    for hint in for_files(typed, files, before).into_iter().take(2) {
        put(&mut list, hint);
    }
    for request in REQUESTS.iter().filter(|request| fits(request, typed)) {
        put(&mut list, Hint::new(Icon::Assistant, *request, ""));
    }
    for text in earlier {
        put(&mut list, Hint { remembered: true, ..Hint::new(Icon::Backup, text, "Asked before") });
    }
    list
}

/// Somebody to write to. Only the last name typed is being looked for.
pub fn for_people(typed: &str, people: &[Person]) -> Vec<Hint> {
    let start = typed.rfind([',', ';']).map_or(0, |at| at + 1);
    let (earlier, last) = typed.split_at(start);
    let last = last.trim();
    if last.contains('<') || people.iter().any(|person| person.address.eq_ignore_ascii_case(last)) || last.is_empty() && !earlier.is_empty() {
        return Vec::new();
    }
    let space = if earlier.is_empty() { "" } else { " " };
    let found = people.iter().filter(|person| fits(&person.name, last) || fits(&person.address, last));
    found.take(MOST).map(|person| Hint { icon: Icon::Mail, text: format!("{earlier}{space}{}", person.typed()), title: person.shown().to_owned(), about: person.address.clone(), remembered: false }).collect()
}

/// The names of people, for looking through letters.
pub fn for_letters(typed: &str, people: &[Person]) -> Vec<Hint> {
    let found = people.iter().filter(|person| !typed.trim().is_empty() && !person.name.is_empty() && fits(&person.name, typed));
    found.take(MOST).map(|person| Hint::new(Icon::Mail, &person.name, "Letters to and from them")).collect()
}

/// The end of an email address, which is easy to get wrong.
pub fn for_address(typed: &str) -> Vec<Hint> {
    const ENDS: [&str; 14] = ["gmail.com", "btinternet.com", "yahoo.co.uk", "outlook.com", "hotmail.co.uk", "hotmail.com", "icloud.com", "sky.com", "talktalk.net", "virginmedia.com", "live.co.uk", "yahoo.com", "ntlworld.com", "btopenworld.com"];
    let Some((name, end)) = typed.trim().split_once('@').filter(|(name, _)| !name.is_empty()) else { return Vec::new() };
    ENDS.iter().filter(|known| known.starts_with(&end.to_lowercase()) && **known != end).take(MOST).map(|known| Hint::new(Icon::Mail, format!("{name}@{known}"), "")).collect()
}

impl App {
    /// Remembers a search, when that is wanted.
    pub fn searched(&mut self, place: Where, text: &str) {
        if self.settings.typing.searches && host(text).is_none() {
            self.words.before.searched(place, text, Utc::now());
            self.save_before();
        }
    }

    /// Remembers a page. Private ones are never kept.
    pub fn visited(&mut self, name: &str, address: &str) {
        let site = host(address).unwrap_or_default();
        let private = self.settings.signed_in.iter().any(|known| known == site) || self.web.bank.is_some() || companion_core::money::BANKS.iter().any(|(_, bank)| host(bank) == Some(site));
        if self.settings.typing.searches && !private {
            self.words.before.visited(name, address, Utc::now());
            self.save_before();
        }
    }

    pub fn save_before(&self) {
        // Losing this would trouble nobody.
        let _ = self.store.save("typed-before", &self.words.before);
    }

    pub fn save_dictionary(&mut self) {
        self.words.given = false;
        if self.store.save("dictionary", &self.words.own).is_err() {
            self.say("I could not save that. The disk may be full.");
        }
    }

    /// Keeps the boxes and the settings in step, once for every picture.
    pub fn typing_work(&mut self, ctx: &Context) {
        let choices = self.settings.typing;
        if ctx.with_plugin(|_: &mut Typist| ()).is_none() {
            ctx.add_plugin(Typist::default());
            std::thread::spawn(companion_core::words::warm);
        }
        let own = (!std::mem::replace(&mut self.words.given, true)).then(|| Arc::new(self.words.own.clone()));
        let (added, forgotten, looking) = ctx
            .with_plugin(|typist: &mut Typist| {
                typist.choices = choices;
                if let Some(own) = own {
                    typist.own = own;
                }
                (typist.added.take(), std::mem::take(&mut typist.forgotten), typist.looking.clone())
            })
            .unwrap_or_default();
        if let Some(word) = added {
            if self.words.own.add(&word) {
                self.save_dictionary();
                self.say(format!("I will remember the word “{word}”. You can change your words in Settings."));
            }
        }
        for (_, text) in &forgotten {
            for place in [Where::Web, Where::Home, Where::Files] {
                self.words.before.forget(place, text);
            }
            self.words.before.forget_visit(text);
        }
        if !forgotten.is_empty() {
            self.save_before();
        }
        let web = looking.filter(|(label, typed)| choices.live && [WEB_SEARCH, WEB_ADDRESS].contains(&label.as_str()) && host(typed).is_none());
        self.words.live.work(web.as_ref().map(|(_, typed)| typed.as_str()), ctx);
    }

    // ---- Boxes on websites -------------------------------------------------

    /// The large box, for whatever box on the page the user has just pressed.
    pub fn page_box(&mut self, ctx: &Context) {
        let Some((tab, place, mut typed)) = self.words.on_page.take() else { return };
        let label = if place.label.is_empty() { "Type here" } else { &place.label };
        let line = Line { words: place.words, done: if place.search { "Search" } else { "Done" }, ..Line::new(label, 0.0) };
        let look = self.look;
        let here = self.web.current == Some(tab) && self.page == companion_core::intent::Page::Internet;
        let Some(response) = typing::alone(ctx, &look, &line, &mut typed).filter(|_| here) else {
            // Back to the page, where Tab goes on to the next box.
            self.web.ready_to_use = here;
            return;
        };
        if response.changed() {
            self.web.tell(&Command::Put { tab, part: place.id, text: typed.clone(), enter: false });
        }
        if response.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.web.tell(&Command::Put { tab, part: place.id, text: typed.clone(), enter: place.search });
        }
        self.words.on_page = Some((tab, place, typed));
    }

    // ---- Settings ----------------------------------------------------------

    pub fn typing_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "These work in every box: letters, email, searches and websites. Passwords and numbers are always left alone.");
        let Typing { large, words, spelling, searches, live, keys } = self.settings.typing;
        let tiles = [
            Tile { icon: Some(Icon::Eye), title: "Large typing box", about: "Shows a box large, above everything, while you type in it", kind: Kind::Switch(large) },
            Tile { icon: Some(Icon::Keyboard), title: "Offer me words", about: "Press a word, or the Tab key, to put it in", kind: Kind::Switch(words) },
            Tile { icon: Some(Icon::Tick), title: "Check my spelling", about: "Underlines words I don’t know in letters and emails", kind: Kind::Switch(spelling) },
            Tile { icon: Some(Icon::Backup), title: "Remember my searches", about: "Offers what you looked for before. Kept on this computer", kind: Kind::Switch(searches) },
            Tile { icon: Some(Icon::Globe), title: "Ideas from the internet", about: "Sends what you type in the Internet search to DuckDuckGo, as you type it", kind: Kind::Switch(live) },
            Tile { icon: Some(Icon::Keyboard), title: "Keyboard on the screen", about: "Press the letters with the mouse, a finger or one button", kind: Kind::Switch(keys) },
        ];
        if let Some(index) = layout::tiles(ui, &look, 270.0, 2, &tiles) {
            let typing = &mut self.settings.typing;
            let choice = [&mut typing.large, &mut typing.words, &mut typing.spelling, &mut typing.searches, &mut typing.live, &mut typing.keys].into_iter().nth(index);
            if let Some(choice) = choice {
                *choice = !*choice;
            }
        }
        ui.horizontal_wrapped(|ui| {
            let count = self.words.own.0.len();
            let label = if count == 0 { "My dictionary".to_owned() } else { format!("My dictionary ({count})") };
            if widgets::button(ui, &look, Some(Icon::Document), &label, Style::Main).clicked() {
                self.open_sheet(Sheet::Dictionary);
            }
            let any = self.words.before != Before::default();
            if any && widgets::button(ui, &look, None, "Forget my searches", Style::Plain).clicked() {
                self.words.before = Before::default();
                self.save_before();
                self.say("I have forgotten what you searched for, and the pages you opened.");
            }
        });
    }

    pub fn dictionary_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Words you add here are never marked as wrong, and are offered while you type.");
        let mut add = false;
        let end = widgets::button_width(ui, &look, "Add");
        ui.horizontal(|ui| {
            let width = ui.available_width() - end - ui.spacing().item_spacing.x - 8.0;
            let typed = widgets::field(ui, &look, "A new word, such as a name", &mut self.words.new_word, width, true);
            add = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.vertical(|ui| {
                ui.add_space(24.0 * look.scale + 6.0);
                add |= widgets::button(ui, &look, None, "Add", Style::Main).clicked();
            });
        });
        if add {
            let word = std::mem::take(&mut self.words.new_word);
            if self.words.own.add(&word) {
                self.save_dictionary();
                self.say(format!("I have added “{}”.", word.trim()));
            } else {
                self.say("Please type one word that is not in the list yet.");
            }
        }
        let mut gone = None;
        layout::blocks(ui, &look, self.words.own.0.len(), 190.0, 4, |ui, index, width| {
            let word = &self.words.own.0[index];
            if widgets::word_tile(ui, &look, word, width) {
                gone = Some(word.clone());
            }
        });
        if let Some(word) = gone {
            self.words.own.remove(&word);
            self.save_dictionary();
            self.say(format!("I have taken out “{word}”."));
        }
    }
}

pub const WEB_SEARCH: &str = "What are you looking for?";
pub const WEB_ADDRESS: &str = "Address, or words to look for";
