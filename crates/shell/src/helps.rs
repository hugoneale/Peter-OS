//! Help for people who find something hard: remembering, hearing, speaking, or
//! seeing the screen. Nothing here needs the internet or AI, and nothing is sent.

use crate::{
    app::{App, PLACES, WATCH, page_name},
    sheets::Sheet,
    widgets::Icon,
};
use companion_core::{
    intent::{Page, today},
    memory::{self, About, Card, Jobs, Phrases, Things},
    settings::Need,
    storage::Store,
};
use companion_voice::Heard;
use eframe::egui::{self, Color32, Context, Key, Modifiers, Stroke, StrokeKind};
use std::time::{Duration, Instant};

/// Writing down what is said in the room. The words are only ever on the screen.
#[derive(Default)]
pub struct Hearing {
    /// The microphone is open.
    pub on: bool,
    pub ready: bool,
    pub trouble: Option<String>,
    /// Newest last.
    pub said: Vec<String>,
}

/// How much of what was said stays on the screen.
const MOST_SAID: usize = 60;

pub struct Helps {
    pub card: Card,
    pub things: Things,
    pub what: String,
    pub place: String,
    pub jobs: Jobs,
    /// Which job is being done, and the step it has reached.
    pub job: Option<(usize, usize)>,
    /// The job in the form, when it is not a new one.
    pub changing: Option<usize>,
    pub job_name: String,
    pub job_steps: String,
    pub phrases: Phrases,
    pub new_phrase: String,
    pub hearing: Hearing,
    /// What the user has typed to be shown or said.
    pub mine: String,
    /// The words that fill the screen.
    pub large: String,
    /// When the light around the screen began, for a reminder.
    pub lit_up: Option<Instant>,
    /// When the first screen last spoke, and how often it has.
    welcomed: Option<(Instant, u8)>,
    said_step: Option<usize>,
    asked_where: Option<Instant>,
}

impl Helps {
    pub fn new(store: &Store) -> Self {
        Self {
            card: store.load("help-card").0,
            things: store.load("things").0,
            what: String::new(),
            place: String::new(),
            jobs: store.load("everyday").0,
            job: None,
            changing: None,
            job_name: String::new(),
            job_steps: String::new(),
            phrases: store.load("phrases").0,
            new_phrase: String::new(),
            hearing: Hearing::default(),
            mine: String::new(),
            large: String::new(),
            lit_up: None,
            welcomed: None,
            said_step: None,
            asked_where: None,
        }
    }
}

const WELCOME: &str = "Welcome to Companion. If you can't see this screen, press the space bar. It is the long key nearest to you.";
const BY_EAR: &str = "I will read everything out from now on. Press Tab to move to the next thing, and Enter to choose it. Hold Shift and press Tab to go back. Press F1 at any time to hear where you are.";

/// Where a button on the simpler Home leads.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To {
    Page(Page),
    Sheet(Sheet),
}

pub struct Spot {
    /// Kept in the settings, so it must not change.
    pub name: &'static str,
    pub icon: Icon,
    pub about: &'static str,
    pub to: To,
}

/// What can be on the simpler Home.
pub const SPOTS: [Spot; 16] = [
    Spot { name: "Contacts", icon: Icon::People, about: "Family and friends", to: To::Page(Page::People) },
    Spot { name: "Pictures", icon: Icon::Photo, about: "My photographs", to: To::Page(Page::Photos) },
    Spot { name: "Music and films", icon: Icon::Music, about: "Songs to play, and films", to: To::Page(Page::Player) },
    Spot { name: "Calendar", icon: Icon::Calendar, about: "What is coming up", to: To::Page(Page::Calendar) },
    Spot { name: "Weather", icon: Icon::Weather, about: "Today and tomorrow", to: To::Page(Page::Weather) },
    Spot { name: "News", icon: Icon::News, about: "Today's headlines", to: To::Page(Page::News) },
    Spot { name: "Email", icon: Icon::Mail, about: "Read and write", to: To::Page(Page::Email) },
    Spot { name: "Internet", icon: Icon::Globe, about: "Look something up", to: To::Page(Page::Internet) },
    Spot { name: "Documents", icon: Icon::Document, about: "My letters", to: To::Page(Page::Documents) },
    Spot { name: "My Money", icon: Icon::Money, about: "What I have spent", to: To::Page(Page::Money) },
    Spot { name: "Games", icon: Icon::Dice, about: "Puzzles", to: To::Page(Page::Games) },
    Spot { name: "Hobbies", icon: Icon::Leaf, about: "Plants and cooking", to: To::Page(Page::Hobbies) },
    Spot { name: "Everyday jobs", icon: Icon::Tick, about: "One step at a time", to: To::Sheet(Sheet::Everyday) },
    Spot { name: "Where I put things", icon: Icon::Pin, about: "Keys, glasses and more", to: To::Sheet(Sheet::Things) },
    Spot { name: "Talk with somebody", icon: Icon::Microphone, about: "In large words", to: To::Sheet(Sheet::Beside) },
    Spot { name: "Watch", icon: Icon::Television, about: "Programmes and films", to: To::Page(Page::Watch) },
];

/// The keys that work everywhere. The numbers are for the places in the list.
pub const KEYS: [(&str, &str); 9] = [
    ("F1", "Where am I? Press it twice for this list"),
    ("F6", "Go round the list on the left, the page, and the bar at the bottom"),
    ("F7", "Say that again"),
    ("F8", "Read this page to me, or stop"),
    ("Tab", "The next thing. With Shift, the one before"),
    ("Enter", "Press what I am on"),
    ("Escape", "Close what has opened"),
    ("Alt and H", "Help now"),
    ("Alt and 1", "Home. The other numbers are the places in the list, in order"),
];

impl App {
    /// The list on the left. With the simpler Home it has only what is on there.
    pub fn places(&self) -> Vec<(Icon, Page)> {
        if !self.settings.simple.on {
            // Watch comes last, so that nothing else changes its place.
            return PLACES.into_iter().chain(self.watch.shelf.on.then_some(WATCH)).collect();
        }
        let chosen = self.simple_spots().into_iter().filter_map(|spot| match spot.to {
            To::Page(page) => Some((spot.icon, page)),
            To::Sheet(_) => None,
        });
        std::iter::once((Icon::Home, Page::Home)).chain(chosen).chain([(Icon::Help, Page::Help)]).collect()
    }

    pub fn simple_spots(&self) -> Vec<&'static Spot> {
        self.settings.simple.places.iter().filter_map(|name| self.spots().find(|spot| spot.name == name)).collect()
    }

    /// What can be chosen from. Watch is there only once it is turned on.
    pub fn spots(&self) -> impl Iterator<Item = &'static Spot> {
        let watch = self.watch.shelf.on;
        SPOTS.iter().filter(move |spot| watch || !matches!(spot.to, To::Page(Page::Watch)))
    }

    pub fn open_spot(&mut self, to: To, ctx: &Context) {
        match to {
            To::Page(page) => {
                if self.go(page, ctx) {
                    self.say(format!("This is {}.", page_name(page)));
                }
            }
            To::Sheet(sheet) => self.open_sheet(sheet),
        }
    }

    pub fn helps_work(&mut self, ctx: &Context) {
        self.welcome_aloud(ctx);
        let hearing = &mut self.helps.hearing;
        if hearing.on && (!self.sheets.contains(&Sheet::Beside) || self.talk.is_some()) {
            hearing.on = false;
            if self.talk.is_none() {
                self.speech.stop_listening();
            }
        }
        if !self.sheets.contains(&Sheet::Beside) && !self.helps.hearing.said.is_empty() {
            // What other people said is not kept.
            self.helps.hearing = Hearing::default();
        }
        while self.helps.hearing.on && let Some(heard) = self.speech.heard() {
            self.heard_beside(heard);
        }
    }

    pub fn heard_beside(&mut self, heard: Heard) {
        let hearing = &mut self.helps.hearing;
        match heard {
            Heard::Ready => hearing.ready = true,
            Heard::Words(words) => {
                hearing.said.push(words);
                if hearing.said.len() > MOST_SAID {
                    hearing.said.remove(0);
                }
            }
            Heard::Silence => {
                (hearing.on, hearing.ready) = (false, false);
                hearing.trouble = Some("It has been quiet for a while, so I have stopped listening. Press Start again when somebody speaks.".into());
                self.speech.stop_listening();
            }
            Heard::Trouble(why) => {
                (hearing.on, hearing.ready, hearing.trouble) = (false, false, Some(why));
                self.speech.stop_listening();
            }
        }
    }

    pub fn start_writing_down(&mut self, ctx: &Context) {
        if self.is_talking() {
            self.end_talking("I will only write down what people say now.");
        }
        self.stop_speaking();
        let hearing = &mut self.helps.hearing;
        (hearing.on, hearing.ready, hearing.trouble) = (true, false, None);
        let ctx = ctx.clone();
        self.speech.listen(move || ctx.request_repaint());
    }

    pub fn stop_writing_down(&mut self) {
        (self.helps.hearing.on, self.helps.hearing.ready) = (false, false);
        self.speech.stop_listening();
    }

    /// Keeps something from this part, and says so if it can't be kept.
    pub fn keep_help(&mut self, name: &str) -> bool {
        let kept = match name {
            "help-card" => self.store.save(name, &self.helps.card),
            "things" => self.store.save(name, &self.helps.things),
            "everyday" => self.store.save(name, &self.helps.jobs),
            _ => self.store.save("phrases", &self.helps.phrases),
        };
        if kept.is_err() {
            self.say("I could not save that. The disk may be full.");
        }
        kept.is_ok()
    }

    /// Questions and notes about where things are, the tablets, and needing help.
    pub fn ask_memory(&mut self, text: &str) -> bool {
        if memory::needs_help_now(text) {
            self.help_now();
            return true;
        }
        if memory::wants_to_talk_with_somebody(text) {
            self.open_sheet(Sheet::Beside);
            self.say("Press Start writing down, or type what you want to say.");
            return true;
        }
        if memory::asks_about_medicine(text) {
            let said = memory::medicine_today(&self.days.all, crate::calendar::now());
            self.say(said);
            return true;
        }
        match memory::read(text) {
            Some(About::Put(what, place)) => {
                self.remember_thing(&what, &place);
                true
            }
            Some(About::Where { what, certain }) => {
                if let Some(thing) = self.helps.things.find(&what) {
                    let said = thing.said(today());
                    self.say(said);
                    return true;
                }
                let paper = ["letter", "document", "file", "photo", "photograph", "picture", "email", "spreadsheet", "bill", "slides"];
                if !certain || companion_core::intent::words(&what).iter().any(|word| paper.contains(&word.trim_end_matches('s'))) {
                    return false;
                }
                self.say(format!("You have not told me where your {what} went. When you find it, say “I put my {what} in”, and then the place. I will remember it for you."));
                true
            }
            None => false,
        }
    }

    pub fn remember_thing(&mut self, what: &str, place: &str) {
        self.helps.things.put(what, place, crate::calendar::now());
        if self.keep_help("things") {
            self.say(format!("I will remember that. Your {what}: {place}. Ask me “where did I put my {what}?” when you need to know."));
        }
    }

    pub fn help_now(&mut self) {
        self.open_sheet(Sheet::HelpNow);
        self.say("Ring 999 from a telephone if somebody is badly hurt or in danger. I can't ring for you.");
    }

    // ---- For somebody who can't see the screen ----------------------------

    /// The first screen speaks by itself, because somebody who can't see it has
    /// no other way of knowing that it is there.
    fn welcome_aloud(&mut self, ctx: &Context) {
        if self.settings.setup_done {
            return;
        }
        if self.setup_step < 2 && !self.settings.hard.is(Need::Blind) {
            let typing = ctx.egui_wants_keyboard_input();
            if !typing && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Space)) {
                self.settings.set_need(Need::Blind, true);
                self.settings_changed(ctx);
                self.setup_step = self.setup_step.max(1);
                self.helps.said_step = Some(self.setup_step);
                self.show(BY_EAR);
                return self.speak(BY_EAR);
            }
            let used = ctx.input(|input| input.events.iter().any(|event| matches!(event, egui::Event::Key { .. } | egui::Event::PointerButton { .. })));
            let (since, times) = self.helps.welcomed.unwrap_or((Instant::now(), 0));
            if used {
                self.helps.welcomed = Some((since, u8::MAX));
            } else if times == 0 || times < 3 && since.elapsed() > Duration::from_secs(20) {
                self.helps.welcomed = Some((Instant::now(), times + 1));
                self.speak(WELCOME);
            }
        } else if self.settings.needs.point_to_hear && self.helps.said_step != Some(self.setup_step) {
            self.helps.said_step = Some(self.setup_step);
            let said = self.setup_said();
            self.tell_blind(said, true);
        }
    }

    /// What is on the screen and what the keyboard is on, in a few words.
    pub fn where_this_is(&self) -> String {
        let mut said = if self.settings.setup_done { format!("You are in {}.", page_name(self.page)) } else { self.setup_said() };
        if self.dialog.is_some() {
            said += " There is a question to answer.";
        } else if let Some(sheet) = self.sheets.last() {
            said += &format!(" “{}” is open on top. Escape closes it.", self.sheet_title(*sheet).0);
        } else if let Some(reader) = &self.reader {
            said += &format!(" You are reading “{}”.", reader.path().file_stem().unwrap_or_default().to_string_lossy());
        }
        if let Some(on) = self.aloud.on.as_ref().filter(|_| self.settings.needs.point_to_hear) {
            said += &format!(" The keyboard is on: {on}");
        }
        said + " Press F8 to hear this page, or F1 again for all the keys."
    }

    pub fn helper_keys(&mut self, ctx: &Context) {
        let pressed = |modifiers, key| ctx.input_mut(|input| input.consume_key(modifiers, key));
        if pressed(Modifiers::NONE, Key::F1) {
            if self.helps.asked_where.is_some_and(|at| at.elapsed() < Duration::from_secs(8)) && self.settings.setup_done && self.dialog.is_none() {
                self.helps.asked_where = None;
                return self.open_sheet(Sheet::Keys);
            }
            self.helps.asked_where = Some(Instant::now());
            let said = self.where_this_is();
            self.tell_blind(said, true);
        }
        if pressed(Modifiers::NONE, Key::F7) {
            self.speak(self.caption());
        }
        // A question has to be answered first.
        if !self.settings.setup_done || self.dialog.is_some() {
            return;
        }
        if pressed(Modifiers::ALT, Key::H) {
            return self.help_now();
        }
        const NUMBERS: [Key; 10] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0];
        for (number, (_, page)) in NUMBERS.into_iter().zip(self.places()) {
            if pressed(Modifiers::ALT, number) {
                return self.open_spot(To::Page(page), ctx);
            }
        }
    }

    // ---- For somebody who can't hear --------------------------------------

    /// A light around the whole screen while a reminder waits. It comes and goes
    /// slowly, well under the three times a second that can set off a seizure, and
    /// stays on after a minute.
    pub fn draw_reminder_light(&self, ctx: &Context) {
        let Some(since) = self.helps.lit_up.filter(|_| self.settings.needs.flash && !self.days.ringing.is_empty()) else { return };
        let gone = since.elapsed().as_secs_f32();
        let part = if gone > 60.0 { 1.0 } else { 0.5 - 0.5 * (gone * std::f32::consts::PI).cos() };
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::unique("reminder light")));
        painter.rect_stroke(screen, 0.0, Stroke::new(34.0, Color32::BLACK), StrokeKind::Inside);
        painter.rect_stroke(screen.shrink(4.0), 0.0, Stroke::new(26.0, Color32::from_rgb(255, 214, 0).gamma_multiply(0.25 + 0.75 * part)), StrokeKind::Inside);
        if gone < 60.0 {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}
