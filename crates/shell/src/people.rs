//! The contacts: keeping them, their birthdays, video calls, and asking for help.

use crate::{app::App, sheets::Sheet};
use chrono::Local;
use companion_core::{
    intent::{Page, today},
    people::{self, Born, People, Person, Tie, Want},
    storage::Store,
};
use companion_mail::Draft;
use companion_platform::{self as platform, Call};
use eframe::egui::Context;
use std::path::PathBuf;

/// What usually goes wrong, in the user's own words.
pub const TROUBLES: [&str; 6] = ["The internet is not working", "I can't find something I saved", "The printer is not working", "I am worried about a message or a call", "Something looks different", "I would like you to show me how to do something"];

pub struct Circle {
    pub people: People,
    pub form: Person,
    /// The birthday as it was typed.
    pub born: String,
    /// The year they died, as it was typed.
    pub died: String,
    /// Whose family tree is on the page, when it is not the list of names.
    pub tree: Option<u64>,
    pub trees: crate::tree::Trees,
    /// The box for a video room was asked for.
    pub with_room: bool,
    /// The relation that is being added: what they are, and to whom.
    pub how: String,
    /// What is being looked for on the page, and in a pop-up.
    pub sought: String,
    pub choosing: String,
    /// Whose page is open beside the list.
    pub open: Option<u64>,
    pub wrong: Option<&'static str>,
    /// What to tell the helper, and whether to add how the computer is.
    pub trouble: String,
    pub with_facts: bool,
    /// An email to write as soon as email is open.
    letter: Option<(Person, String, String)>,
    call: Option<(Call, String)>,
    folder: PathBuf,
}

impl Circle {
    pub fn new(store: &Store, folder: PathBuf) -> Self {
        let people: People = store.load("people").0;
        Self { people: people.settled(), form: Person::default(), born: String::new(), died: String::new(), tree: None, trees: crate::tree::Trees::default(), with_room: false, how: String::new(), sought: String::new(), choosing: String::new(), open: None, wrong: None, trouble: String::new(), with_facts: true, letter: None, call: None, folder }
    }

    /// Who the call that is open is with.
    pub fn calling(&self) -> Option<&str> {
        self.call.as_ref().map(|(_, name)| name.as_str())
    }
}

/// A year typed by itself.
fn year(typed: &str) -> Option<i32> {
    typed.trim().parse().ok().filter(|year| (1700..=chrono::Datelike::year(&today())).contains(year))
}

impl App {
    /// Opens the form for somebody new, or to change what is kept.
    pub fn change_person(&mut self, person: Person) {
        let year = |year: Option<i32>| year.map(|year| year.to_string()).unwrap_or_default();
        self.circle.born = person.born.map_or_else(|| year(person.born_in), Born::said);
        self.circle.died = year(person.died);
        self.circle.form = person;
        self.circle.with_room = false;
        self.circle.wrong = None;
        self.open_sheet(Sheet::Person);
    }

    /// Somebody new. The first is likely to be whoever helps.
    pub fn new_person(&self) -> Person {
        Person { helper: self.circle.people.0.is_empty(), ..Person::default() }
    }

    fn save_people(&mut self) -> bool {
        let mut saved = self.store.save("people", &self.circle.people).is_ok();
        if self.days.all.follow(&self.circle.people) {
            saved &= self.keep_calendar();
        }
        if !saved {
            self.say("I could not save that. The disk may be full.");
        }
        saved
    }

    pub fn keep_person(&mut self, ctx: &Context) {
        let mut person = self.circle.form.clone();
        if person.name.trim().is_empty() {
            self.circle.wrong = Some("Please type their name.");
            return;
        }
        if person.emails().any(|email| !email.trim().is_empty() && !email.contains('@')) {
            self.circle.wrong = Some("An email address has an @ in the middle.");
            return;
        }
        person.born = Born::read(&self.circle.born, today());
        person.born_in = if person.born.is_none() { year(&self.circle.born) } else { None };
        if person.born.is_none() && person.born_in.is_none() && !self.circle.born.trim().is_empty() {
            self.circle.wrong = Some("I don't know that birthday. Type it like 5 March 1950, or 5 March if you don't know the year, or only 1950.");
            return;
        }
        person.died = if person.gone { year(&self.circle.died) } else { None };
        if person.gone && person.died.is_none() && !self.circle.died.trim().is_empty() {
            self.circle.wrong = Some("I don't know that year. Type it like 2019, or leave it empty.");
            return;
        }
        if let (Some(born), Some(died)) = (person.born.and_then(|born| born.year).or(person.born_in), person.died)
            && died < born
        {
            self.circle.wrong = Some("The year they died is before the year they were born.");
            return;
        }
        match people::tidy_room(&person.room) {
            Ok(room) => person.room = room,
            Err(why) => {
                self.circle.wrong = Some(why);
                return;
            }
        }
        let name = person.name.trim().to_owned();
        let (living, has_birthday) = (person.is_living(), person.born.is_some());
        let id = self.circle.people.keep(person);
        if living {
            self.circle.open = Some(id);
        } else if self.circle.tree.is_none() {
            // They are not in the list of names, so the tree is where to find them.
            self.circle.tree = Some(companion_core::family::ME);
        }
        self.circle.sought.clear();
        if self.save_people() {
            self.close_sheets(ctx);
            self.say(format!("I will remember {name}.{}", match (living, has_birthday) {
                (false, _) => " They are on the family tree, and not in your list of names.",
                (true, true) => " The birthday is in your calendar.",
                (true, false) => "",
            }));
        }
    }

    pub fn forget_person(&mut self, id: u64, ctx: &Context) {
        self.circle.people.remove(id);
        if self.save_people() {
            self.close_sheets(ctx);
            self.say("They are not in your contacts any more.");
        }
    }

    /// Relates the person in the form to somebody else in the list.
    pub fn relate(&mut self, to: u64) {
        let how = self.circle.how.trim().to_lowercase();
        if how.is_empty() {
            return self.say("First choose what they are, such as husband.");
        }
        self.circle.form.ties.retain(|tie| tie.to != to);
        self.circle.form.ties.push(Tie { to, how });
        self.circle.how.clear();
        self.sheets.retain(|sheet| *sheet != Sheet::Relate);
    }

    /// Answers "what is Anna's phone number" and "email Tom" from the contacts.
    /// False when it is about nobody in them.
    pub fn ask_contacts(&mut self, text: &str, ctx: &Context) -> bool {
        let Some((id, want)) = self.circle.people.asked(text) else { return false };
        let Some(person) = self.circle.people.get(id).cloned() else { return false };
        if want == Want::Write && !person.email.is_empty() {
            self.write_to(&person, "", format!("Hello {},\n\n", person.first_name()), ctx);
            return true;
        }
        self.go(Page::People, ctx);
        self.circle.open = Some(id);
        self.open_sheet(Sheet::Reach(id));
        self.say(match want {
            Want::Birthday => self.birthday_said(&person).unwrap_or_else(|| format!("I don't know when {}'s birthday is. Press Change this to add it.", person.first_name())),
            Want::Write => format!("I don't have an email address for {}. Press Change this to add it.", person.first_name()),
            Want::Reach => format!("Here is how to reach {}.", person.name),
        });
        true
    }

    fn birthday_said(&self, person: &Person) -> Option<String> {
        let next = person.born?.next(today())?;
        let age = person.born?.turns(next).map_or_else(String::new, |age| format!(", turning {age}"));
        Some(format!("{}'s birthday is {}{age}.", person.first_name(), companion_core::calendar::day_said(next, today())))
    }

    /// From words such as "call Anna" or "ask my helper".
    pub fn call_somebody(&mut self, said: &str, ctx: &Context) {
        let found = self.circle.people.mentioned(said).or_else(|| self.circle.people.helpers().next().filter(|_| said.to_lowercase().contains("help")));
        let found = found.map(|person| (person.id, person.name.clone()));
        self.go(Page::People, ctx);
        match found {
            Some((id, name)) => {
                self.open_sheet(Sheet::Reach(id));
                self.say(format!("Here is how to reach {name}."));
            }
            None if self.circle.people.0.is_empty() => self.say("Nobody is in your contacts yet. Press Add somebody, and I will remember how to reach them."),
            None => self.say("I don't know who that is. Choose somebody here."),
        }
    }

    /// Opens a video room with the camera and microphone on. The user has just
    /// been told that they will be seen and heard.
    pub fn start_call(&mut self, address: &str, name: &str, ctx: &Context) {
        if people::room_service(address).is_none() {
            return self.say("I don't know that video service, so I have not opened it with your camera on.");
        }
        self.stop_speaking();
        self.end_call();
        match platform::open_call(&people::joining(address), &self.circle.folder) {
            Ok(call) => {
                self.circle.call = Some((call, name.to_owned()));
                self.close_sheets(ctx);
                self.go(Page::People, ctx);
                // Not spoken, so that it is not heard in the call.
                self.show("Your call is opening. To come back, press the Home button on the screen, then End the call.");
            }
            Err(why) => self.say(why),
        }
    }

    pub fn end_call(&mut self) {
        if self.circle.call.take().is_some() {
            self.show("The call has ended. Your camera and microphone are off.");
        }
    }

    pub fn people_work(&mut self, _: &Context) {
        if self.circle.call.as_mut().is_some_and(|(call, _)| !call.is_open()) {
            self.circle.call = None;
            self.show("The call has ended.");
        }
        if self.page != Page::Email {
            return;
        }
        if self.email.is_open()
            && let Some((person, subject, body)) = self.circle.letter.take()
        {
            let Some(account) = self.email.usual() else {
                return self.say(format!("Connect your email first. Or ring {}{}.", person.name, if person.number().is_empty() { String::new() } else { format!(" on {}", people::spaced(person.number())) }));
            };
            let draft = Draft { to: person.email.clone(), subject, body, ..Draft::new(account) };
            self.write_new(draft);
            self.say(format!("Here is an email to {}. Read it, change what you like, then press Send.", person.name));
        }
    }

    /// Opens the email ready to be read and sent. Nothing goes by itself.
    pub fn write_to(&mut self, person: &Person, subject: &str, body: String, ctx: &Context) {
        if person.email.is_empty() {
            return self.say(format!("I don't have an email address for {}.", person.name));
        }
        self.circle.letter = Some((person.clone(), subject.to_owned(), body));
        self.go(Page::Email, ctx);
        if !self.email.is_open() {
            self.say("Type your PIN, and your email will be ready.");
        }
    }

    /// How the computer is, for somebody helping. Nothing private is in it.
    pub fn facts(&self) -> Vec<String> {
        let mut facts = vec![format!("Companion {} on {}", env!("CARGO_PKG_VERSION"), platform::about_computer()), format!("Written on {}", Local::now().format("%-d %B %Y at %-I:%M %p"))];
        if let Some(now) = &self.around.now {
            facts.push(match (now.online.works, now.online.cable, now.online.wifi.is_some()) {
                (true, true, _) => "Internet: working, by cable".into(),
                (true, ..) => "Internet: working, by Wi-Fi".into(),
                (false, _, true) | (false, true, _) => "Internet: connected, but nothing answers".into(),
                _ => "Internet: not connected".into(),
            });
            facts.push(now.volume.map_or("Sound: no speakers found".into(), |(loud, off)| if off { "Sound: turned off".into() } else { format!("Sound: {loud}%") }));
        }
        if let Some(space) = self.folders.documents.as_deref().and_then(platform::free_space) {
            facts.push(format!("Room left on the disk: {} GB", space / 1_000_000_000));
        }
        if let Some(percent) = self.battery_percent() {
            facts.push(format!("Battery: {percent}%"));
        }
        let plan = &self.devices.plan;
        facts.push(plan.last.map_or("Backups: none yet".into(), |last| format!("Last backup: {}", last.format("%-d %B %Y"))));
        facts.push(format!("PIN: {}", if self.vault.has_pin() { "chosen" } else { "not chosen" }));
        facts.push(format!("AI: {}", if self.brain.services.on && self.brain.is_connected() { "connected" } else { "not connected" }));
        facts
    }
}
