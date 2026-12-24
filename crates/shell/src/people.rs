//! The people the user trusts: keeping them, video calls, and asking for help.

use crate::{app::App, sheets::Sheet};
use chrono::Local;
use companion_core::{
    intent::Page,
    people::{self, People, Person},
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
        Self { people: store.load("people").0, form: Person::default(), wrong: None, trouble: String::new(), with_facts: true, letter: None, call: None, folder }
    }

    /// Who the call that is open is with.
    pub fn calling(&self) -> Option<&str> {
        self.call.as_ref().map(|(_, name)| name.as_str())
    }
}

impl App {
    fn save_people(&mut self) -> bool {
        let saved = self.store.save("people", &self.circle.people).is_ok();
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
        if !person.email.trim().is_empty() && !person.email.contains('@') {
            self.circle.wrong = Some("An email address has an @ in the middle.");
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
        self.circle.people.keep(person);
        if self.save_people() {
            self.close_sheets(ctx);
            self.say(format!("I will remember {name}."));
        }
    }

    pub fn forget_person(&mut self, id: u64, ctx: &Context) {
        self.circle.people.remove(id);
        if self.save_people() {
            self.close_sheets(ctx);
            self.say("They are not in your list any more.");
        }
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
            None if self.circle.people.0.is_empty() => self.say("I don't know anybody yet. Press Add somebody, and I will remember how to reach them."),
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
                return self.say(format!("Connect your email first. Or ring {}{}.", person.name, if person.phone.is_empty() { String::new() } else { format!(" on {}", person.phone) }));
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
