//! Email: which mailboxes are open, what is being read or written, and when it
//! is all put away again. The accounts, unfinished emails and the people the user
//! writes to are kept in the vault, and so are the emails that were fetched
//! lately, so that they open at once.

use crate::{
    app::{App, Dialog},
    paper::{away, ready},
};
use companion_ai::login::Login;
use companion_core::intent::Page;
use companion_mail::{
    Account, Answer, Apps, Ask, Attachment, Company, Draft, File, Folder, Folders, Found, Glance, How, Message, Page as Letters, Person, Place, Post,
    Safety, Secret, Server, Trouble,
};
use companion_platform as platform;
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::PathBuf,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

const INBOX: &str = "INBOX";
const MOST_PEOPLE: usize = 300;

/// Kept in the vault.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Saved {
    accounts: Vec<Account>,
    /// People the user has written to, newest first.
    people: Vec<Person>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Kept {
    pub id: u64,
    pub draft: Draft,
}

/// An email with a star. Only this line about it is kept, and only here, so the
/// email company is not told.
#[derive(Serialize, Deserialize, Clone)]
pub struct Favourite {
    pub address: String,
    pub place: Place,
    pub glance: Glance,
    /// The email's own name, to find it by after it has been moved.
    id: String,
}

impl Favourite {
    fn is(&self, address: &str, place: &Place, uid: u32) -> bool {
        self.address == address && self.place == *place && self.glance.uid == uid
    }

    /// It is in this folder now, and its number there is not known yet.
    fn moved_to(&mut self, folder: &str) {
        self.place = Place { folder: folder.into(), stamp: 0 };
        // Made from its name, so that two of them are never taken for each other.
        let mut hash = DefaultHasher::new();
        self.id.hash(&mut hash);
        self.glance.uid = (hash.finish() as u32).max(1);
    }
}

/// One account that is signed in.
pub struct Mailbox {
    pub account: Account,
    post: Post,
    pub folders: Vec<Folders>,
    pub list: Option<Letters>,
    pub new: u32,
    pub trouble: Option<Trouble>,
    pub busy: bool,
}

impl Mailbox {
    pub fn folder(&self, kind: Folder) -> Option<&Folders> {
        self.folders.iter().find(|folder| folder.kind == kind)
    }

    pub fn kind(&self, name: &str) -> Folder {
        if name == INBOX { Folder::Inbox } else { self.folders.iter().find(|folder| folder.name == name).map_or(Folder::Own, |folder| folder.kind) }
    }

    fn ask(&mut self, ask: Ask) {
        self.busy = true;
        self.trouble = None;
        self.post.ask(ask);
    }
}

pub struct Reading {
    pub address: String,
    pub glance: Glance,
    pub place: Place,
    /// Empty until it arrives.
    pub message: Option<Box<Message>>,
    pub signs: Vec<String>,
    pub moving: bool,
    pub earlier: bool,
}

pub struct Writing {
    pub id: u64,
    pub draft: Draft,
    pub changed: Option<Instant>,
    pub copies: bool,
    pub choosing: bool,
    pub search: String,
    pub trouble: Option<String>,
    pub not_saved: bool,
}

/// Adding an account, or signing in to one again.
#[derive(Default)]
pub struct Adding {
    pub address: String,
    pub name: String,
    pub password: String,
    pub found: Option<Found>,
    looking: Option<Receiver<Result<Found, Trouble>>>,
    checking: Option<Receiver<Result<Account, Trouble>>>,
    pub login: Option<Login>,
    pub trouble: Option<String>,
    pub not_found: bool,
    pub by_hand: Option<ByHand>,
    /// Google allows a separate password as well as its own page.
    pub app_password: bool,
    pub pasting: Option<Instant>,
}

#[derive(Default)]
pub struct ByHand {
    pub incoming: String,
    pub incoming_port: String,
    pub outgoing: String,
    pub outgoing_port: String,
    pub user: String,
}

impl Adding {
    pub fn is_waiting(&self) -> bool {
        self.looking.is_some() || self.checking.is_some()
    }
}

struct Undo {
    address: String,
    from: String,
    to: String,
    id: String,
    /// As it was among the favourites.
    favourite: Option<Favourite>,
}

#[derive(Default)]
pub struct Email {
    open: bool,
    saved: Saved,
    pub drafts: Vec<Kept>,
    pub boxes: Vec<Mailbox>,
    /// The address being shown, or all of them.
    pub shown: Option<String>,
    pub folder: String,
    pub search: String,
    pub searching: bool,
    /// Which part of the fetched page is on the screen, when it does not all fit.
    pub part: usize,
    /// Which page of how many was on the screen last, and whether there are newer and older ones.
    pub pages: (usize, usize, bool, bool),
    /// How many screens of what was fetched there are.
    pub parts: usize,
    pub new_folder: String,
    pub show_drafts: bool,
    /// Newest first when shown, in the order they were added here.
    pub favourites: Vec<Favourite>,
    pub show_favourites: bool,
    pub reading: Option<Reading>,
    pub writing: Option<Writing>,
    pub adding: Option<Adding>,
    /// The account whose settings are open, and a copy to change.
    pub about: Option<Account>,
    pub sending: Option<(String, u64)>,
    undo: Option<Undo>,
    /// The unfinished email that was on the screen when it was put away.
    resume: Option<u64>,
}

impl Email {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn accounts(&self) -> &[Account] {
        &self.saved.accounts
    }

    pub fn people(&self) -> &[Person] {
        &self.saved.people
    }

    pub fn is_favourite(&self, address: &str, place: &Place, uid: u32) -> bool {
        self.favourites.iter().any(|one| one.is(address, place, uid))
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    pub fn mailbox(&mut self, address: &str) -> Option<&mut Mailbox> {
        self.boxes.iter_mut().find(|mailbox| mailbox.account.address == address)
    }

    pub fn account(&self, address: &str) -> Option<&Account> {
        self.saved.accounts.iter().find(|account| account.address == address)
    }

    /// The account to write from when nothing else says which.
    pub fn usual(&self) -> Option<&Account> {
        self.shown.as_deref().and_then(|address| self.account(address)).or(self.saved.accounts.first())
    }

    fn know(&mut self, people: Vec<Person>) {
        for person in people.into_iter().rev() {
            let old = self.saved.people.iter().position(|known| known.address.eq_ignore_ascii_case(&person.address));
            let old = old.map(|at| self.saved.people.remove(at));
            // A name that is already known is kept when only the address was typed.
            let name = if person.name.is_empty() { old.map(|old| old.name).unwrap_or_default() } else { person.name };
            self.saved.people.insert(0, Person { name, address: person.address });
        }
        self.saved.people.truncate(MOST_PEOPLE);
    }

    pub fn has_written_to(&self, address: &str) -> bool {
        self.saved.people.iter().any(|known| known.address.eq_ignore_ascii_case(address))
            || self.saved.accounts.iter().any(|own| own.address.eq_ignore_ascii_case(address))
    }
}

/// A name that is safe to use for a file, whatever the sender called it.
fn safe_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches('.');
    // The end is kept, because it says what kind of file it is.
    let long = clean.chars().count().saturating_sub(100);
    let clean: String = clean.chars().skip(long).collect();
    if clean.is_empty() { "File".into() } else { clean }
}

/// Never over a file that is already there.
fn keep(folder: &std::path::Path, file: &File) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let name = safe_name(&file.name);
    let (stem, end) = name.rsplit_once('.').map_or((name.as_str(), String::new()), |(stem, end)| (stem, format!(".{end}")));
    for number in 1..1000 {
        let path = folder.join(if number == 1 { name.clone() } else { format!("{stem} {number}{end}") });
        match std::fs::File::options().write(true).create_new(true).open(&path) {
            Ok(mut made) => {
                made.write_all(&file.bytes)?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

impl App {
    // ---- Opening and putting away -----------------------------------------

    /// Unlocks the accounts and signs in to each.
    pub fn open_email(&mut self, ctx: &Context) {
        if self.email.open {
            if self.email.writing.is_none() && self.email.reading.is_none() {
                self.refresh_email();
            }
            return;
        }
        let Some((saved, _)) = self.vault.load::<Saved>("email") else { return };
        let Some((drafts, _)) = self.vault.load::<Vec<Kept>>("email-drafts") else { return };
        let Some((favourites, _)) = self.vault.load::<Vec<Favourite>>("email-favourites") else { return };
        let resume = self.email.resume.take();
        self.email = Email { open: true, saved, drafts, favourites, folder: INBOX.into(), ..Email::default() };
        for account in self.email.saved.accounts.clone() {
            self.sign_in_to(account, ctx);
        }
        if let Some(kept) = self.email.drafts.iter().find(|kept| Some(kept.id) == resume).cloned() {
            self.write(kept);
        }
        if self.email.saved.accounts.len() == 1 {
            self.email.shown = Some(self.email.saved.accounts[0].address.clone());
        }
    }

    fn sign_in_to(&mut self, account: Account, ctx: &Context) {
        let ctx = ctx.clone();
        let drawer = self.vault.drawer(&account.address);
        let post = Post::open(account.clone(), Apps::load(), drawer, move || ctx.request_repaint());
        let mut mailbox = Mailbox { account, post, folders: Vec::new(), list: None, new: 0, trouble: None, busy: true };
        // The list first, because that is what is being waited for.
        mailbox.ask(Ask::List { folder: INBOX.into(), page: 0, search: None });
        mailbox.ask(Ask::Folders);
        self.email.boxes.push(mailbox);
    }

    /// Nothing of the user's email is left in the program after this. An
    /// unfinished email is kept first, and comes back when it is opened again.
    pub fn close_email(&mut self) {
        self.save_draft();
        let resume = self.email.writing.as_ref().filter(|writing| !writing.draft.is_empty()).map(|writing| writing.id).or(self.email.resume);
        self.email = Email { resume, ..Email::default() };
        // Anything that was opened from an email.
        if let Ok(files) = std::fs::read_dir(self.scratch.join("email")) {
            for file in files.flatten() {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }

    pub fn save_email(&mut self) -> bool {
        let saved = self.email.open && self.vault.save("email", &self.email.saved).is_ok();
        if !saved {
            self.say("I could not save that. The disk may be full.");
        }
        saved
    }

    // ---- Answers from the mailboxes ---------------------------------------

    pub fn email_work(&mut self, ctx: &Context) {
        self.adding_work(ctx);
        if self.email.writing.as_ref().is_some_and(|writing| writing.changed.is_some_and(|at| at.elapsed() > Duration::from_millis(1500))) {
            self.save_draft();
        }
        for index in 0..self.email.boxes.len() {
            while let Some(answer) = self.email.boxes.get(index).and_then(|mailbox| mailbox.post.answer()) {
                self.email_heard(index, answer);
            }
        }
        // Without a PIN there is nothing to lock, so it goes on looking for new
        // email while other screens are used.
        let locks = self.vault.has_pin() && self.settings.lock_on_leaving;
        if self.page != Page::Email && self.email.open && self.email.sending.is_none() && locks && !self.is_looking(crate::chat::Private::Email) {
            self.close_email();
        }
    }

    fn email_heard(&mut self, index: usize, answer: Answer) {
        let mailbox = &mut self.email.boxes[index];
        let address = mailbox.account.address.clone();
        match answer {
            Answer::Folders(folders) => mailbox.folders = folders,
            Answer::List(page) => {
                mailbox.busy = page.remembered;
                // It may have been read or answered somewhere else.
                for one in self.email.favourites.iter_mut().filter(|one| one.address == address && one.place == page.place) {
                    if let Some(glance) = page.glances.iter().find(|glance| glance.uid == one.glance.uid) {
                        one.glance = glance.clone();
                    }
                }
                // The one that is showing is at least as new.
                if page.remembered && mailbox.list.as_ref().is_some_and(|list| list.place.folder == page.place.folder && list.search.is_none()) {
                    return;
                }
                // Something else may have been chosen while this was on its way.
                let wanted = if self.email.shown.is_some() { self.email.folder.as_str() } else { INBOX };
                if page.place.folder == wanted && page.search.is_some() == self.email.searching {
                    if page.search.is_some() {
                        let count = page.total;
                        mailbox.list = Some(page);
                        // Home says it in its own words.
                        if self.is_looking(crate::chat::Private::Email) {
                            return;
                        }
                        self.say(match count {
                            0 => "I could not find any emails with that in them.".to_owned(),
                            1 => "I found one email.".to_owned(),
                            n => format!("I found {n} emails. The newest is at the top."),
                        });
                    } else {
                        mailbox.list = Some(page);
                    }
                }
            }
            Answer::Message { place, uid, message } => {
                mailbox.busy = message.partly;
                if let Some(glance) = mailbox.list.as_mut().filter(|list| list.place == place).and_then(|list| list.glances.iter_mut().find(|glance| glance.uid == uid)) {
                    glance.new = false;
                }
                // One that was moved from here has a new number, which is known now.
                let star = self.email.favourites.iter_mut().find(|one| one.is(&address, &place, uid) || one.address == address && one.place.stamp == 0 && one.id == message.id);
                if let Some(one) = star.filter(|one| one.glance.new || one.place != place) {
                    (one.place, one.glance.uid, one.glance.new) = (place.clone(), uid, false);
                    let _ = self.vault.save("email-favourites", &self.email.favourites);
                }
                if let Some(reading) = self.email.reading.as_mut().filter(|reading| reading.address == address && reading.place == place && reading.glance.uid == uid) {
                    let had = !reading.signs.is_empty();
                    reading.signs = companion_mail::signs(&message);
                    reading.message = Some(message);
                    if !reading.signs.is_empty() && !had {
                        self.say("Please be careful with this email. I have written down why.");
                    }
                }
            }
            Answer::Found { place, uid, now, now_uid } => {
                mailbox.busy = false;
                if (&place, uid) == (&now, now_uid) {
                    return;
                }
                if let Some(reading) = self.email.reading.as_mut().filter(|reading| reading.address == address && reading.place == place && reading.glance.uid == uid) {
                    (reading.place, reading.glance.uid) = (now.clone(), now_uid);
                }
                if let Some(one) = self.email.favourites.iter_mut().find(|one| one.is(&address, &place, uid)) {
                    (one.place, one.glance.uid) = (now, now_uid);
                    let _ = self.vault.save("email-favourites", &self.email.favourites);
                }
            }
            Answer::Missing { place, uid } => {
                mailbox.busy = false;
                self.email.favourites.retain(|one| !one.is(&address, &place, uid));
                let _ = self.vault.save("email-favourites", &self.email.favourites);
                if self.email.reading.as_ref().is_some_and(|reading| reading.address == address && reading.place == place && reading.glance.uid == uid) {
                    self.finish_reading();
                }
                self.say("That email has been deleted, here or somewhere else, so I have taken it out of your favourites.");
            }
            Answer::Changed => {
                mailbox.busy = false;
                self.look_again(&address);
            }
            Answer::New { count, look, arrived } => {
                mailbox.new = count;
                // A list being read is only refreshed when it is the newest page.
                let first = mailbox.list.as_ref().is_some_and(|list| list.number == 0 && list.search.is_none() && list.place.folder == INBOX);
                if look && first {
                    self.look_again(&address);
                }
                if arrived && !self.is_speaking() && !self.is_talking() {
                    self.say("You have a new email.");
                }
            }
            Answer::Token(refresh) => {
                if let Some(account) = self.email.saved.accounts.iter_mut().find(|account| account.address == address) {
                    if let Secret::Token { refresh: old, .. } = &mut account.secret {
                        *old = refresh;
                    }
                    self.save_email();
                }
            }
            Answer::Sent => self.sent(&address),
            Answer::NotSent(trouble) => {
                self.email.sending = None;
                let words = trouble.words();
                if let Some(writing) = &mut self.email.writing {
                    writing.trouble = Some(words.clone());
                }
                self.say(words);
            }
            Answer::Trouble(trouble) => {
                mailbox.busy = false;
                self.say(trouble.words());
                mailbox_trouble(&mut self.email, &address, trouble);
            }
        }
    }

    fn sent(&mut self, address: &str) {
        let Some((_, id)) = self.email.sending.take() else { return };
        let kept = self.email.drafts.iter().position(|kept| kept.id == id).map(|at| self.email.drafts.remove(at).draft);
        let shown = self.email.writing.as_ref().is_some_and(|writing| writing.id == id);
        let draft = if shown { self.email.writing.take().map(|writing| writing.draft) } else { kept };
        let _ = self.vault.save("email-drafts", &self.email.drafts);
        if let Some(people) = draft.and_then(|draft| draft.everybody().ok()) {
            self.email.know(people);
            self.save_email();
        }
        self.say("Your email has been sent.");
        if self.email.folder != INBOX {
            self.look_again(address);
        }
    }

    // ---- Looking through emails -------------------------------------------

    fn list(&mut self, address: &str, page: u32) {
        let folder = if self.email.shown.is_some() { self.email.folder.clone() } else { INBOX.into() };
        let search = self.email.searching.then(|| self.email.search.trim().to_owned());
        if let Some(mailbox) = self.email.mailbox(address) {
            mailbox.ask(Ask::List { folder, page, search });
        }
    }

    fn look_again(&mut self, address: &str) {
        let page = self.email.mailbox(address).and_then(|mailbox| mailbox.list.as_ref()).map_or(0, |list| list.number);
        self.list(address, page);
    }

    pub fn turn_to(&mut self, page: u32) {
        if let Some(address) = self.email.shown.clone() {
            self.list(&address, page);
        }
    }

    /// Fetches the first page of whatever has been chosen.
    pub fn refresh_email(&mut self) {
        let all: Vec<String> = self.email.boxes.iter().map(|mailbox| mailbox.account.address.clone()).collect();
        for address in all {
            if self.email.shown.as_ref().is_none_or(|shown| *shown == address) {
                let folder = if self.email.shown.is_some() { self.email.folder.clone() } else { INBOX.into() };
                let searching = self.email.searching;
                if let Some(mailbox) = self.email.mailbox(&address) {
                    // What is on the screen stays there until the new list comes.
                    if searching || mailbox.list.as_ref().is_some_and(|list| list.search.is_some() || list.number > 0 || list.place.folder != folder) {
                        mailbox.list = None;
                    }
                    if mailbox.folders.is_empty() {
                        mailbox.ask(Ask::Folders);
                    }
                }
                self.list(&address, 0);
            }
        }
    }

    pub fn show_account(&mut self, address: Option<String>) {
        let favourites = self.email.show_favourites;
        self.email.shown = address;
        self.show_email_folder(INBOX);
        self.email.show_favourites = favourites;
    }

    pub fn show_email_folder(&mut self, folder: &str) {
        self.email.folder = folder.into();
        self.email.searching = false;
        self.email.show_drafts = false;
        self.email.show_favourites = false;
        self.email.part = 0;
        self.email.search.clear();
        self.email.reading = None;
        self.refresh_email();
    }

    pub fn show_favourite_emails(&mut self) {
        self.stop_speaking();
        self.email.searching = false;
        self.email.search.clear();
        self.email.show_drafts = false;
        self.email.show_favourites = true;
        self.email.part = 0;
        self.email.reading = None;
    }

    /// Gives the email that is open a star, or takes it away.
    pub fn favourite_email(&mut self) {
        let Some(reading) = &self.email.reading else { return };
        let Some(message) = &reading.message else { return };
        let before = self.email.favourites.clone();
        self.email.favourites.retain(|one| !one.is(&reading.address, &reading.place, reading.glance.uid));
        let on = self.email.favourites.len() == before.len();
        if on {
            let glance = Glance { new: false, ..reading.glance.clone() };
            self.email.favourites.push(Favourite { address: reading.address.clone(), place: reading.place.clone(), glance, id: message.id.clone() });
        }
        if self.vault.save("email-favourites", &self.email.favourites).is_err() {
            self.email.favourites = before;
            return self.say("I could not save that. The disk may be full.");
        }
        self.say(if on { "That email is in your favourites now. Press Favourites above the list to see them all." } else { "That email is out of your favourites. It has not been deleted." });
    }

    /// Everybody who can be written to: those written to lately, then the rest of
    /// the contacts. A contact goes by the name that the user gave them.
    pub fn email_people(&self) -> Vec<companion_mail::Person> {
        let contacts = &self.circle.people;
        let mut all: Vec<_> = self.email.people().iter().map(|person| Person { name: contacts.with_email(&person.address).map_or_else(|| person.name.clone(), |known| known.name.clone()), address: person.address.clone() }).collect();
        for contact in contacts.living() {
            for address in contact.emails() {
                if !all.iter().any(|person| person.address.eq_ignore_ascii_case(address)) {
                    all.push(Person { name: contact.name.clone(), address: address.to_owned() });
                }
            }
        }
        all
    }

    pub fn search_email(&mut self) {
        self.email.searching = !self.email.search.trim().is_empty();
        self.email.show_favourites = false;
        self.email.part = 0;
        self.refresh_email();
    }

    pub fn make_folder(&mut self) {
        let name = std::mem::take(&mut self.email.new_folder);
        let Some(address) = self.email.shown.clone().filter(|_| !name.trim().is_empty()) else { return };
        if let Some(mailbox) = self.email.mailbox(&address) {
            mailbox.ask(Ask::Make(name.trim().to_owned()));
            mailbox.busy = false;
            self.say(format!("I am making a folder called “{}”.", name.trim()));
        }
    }

    pub fn read_email(&mut self, address: &str, place: Place, glance: Glance) {
        self.stop_speaking();
        // One with a star may have been moved since it was put there.
        let id = self.email.favourites.iter().find(|one| one.is(address, &place, glance.uid)).map(|one| one.id.clone());
        if let Some(mailbox) = self.email.mailbox(address) {
            mailbox.ask(match id {
                Some(id) => Ask::Find { place: place.clone(), uid: glance.uid, id, have: false },
                None => Ask::Read { place: place.clone(), uid: glance.uid },
            });
        }
        self.show(format!("From {}: {}", glance.from.shown(), glance.subject));
        self.email.reading = Some(Reading { address: address.into(), glance, place, message: None, signs: Vec::new(), moving: false, earlier: false });
    }

    /// An address and emails that are made up, without asking any company for them.
    #[cfg(test)]
    pub fn pretend_to_have_email(&mut self, read: bool) {
        use companion_mail::{Block, Span};
        let server = || Server { host: "mail.test".into(), port: 993, safety: Safety::Always, user: "margaret".into() };
        let account = Account { label: "Example".into(), address: "margaret@example.co.uk".into(), name: "Margaret".into(), ending: String::new(), incoming: server(), outgoing: server(), secret: Secret::Password("x".into()) };
        let person = |name: &str, address: &str| Person { name: name.into(), address: address.into() };
        let now = chrono::Utc::now().timestamp();
        let place = Place { folder: INBOX.into(), stamp: 1 };
        let all = [
            ("Rose Smith", "rose@garden.test", "Sunday lunch", true),
            ("Lloyds Bank", "help@parcel-pay.test", "Urgent: your account will close today", false),
            ("Oakfield Surgery", "desk@surgery.test", "Your flu jab appointment", true),
            ("Anna Smith", "anna@garden.test", "Photos from the garden", false),
            ("Parish News", "news@parish.test", "Christmas services and events", false),
            ("Water company", "bills@water.test", "Your bill is ready to view", false),
            ("Tom", "tom@garden.test", "Your new kettle", false),
            ("Library", "desk@library.test", "A book you asked for has come in", false),
            ("George", "george@post.test", "Bins this week", false),
        ];
        let glances: Vec<_> = (0..20u32).map(|index| {
            let (name, address, subject, new) = all[index as usize % all.len()];
            Glance { uid: index + 1, from: person(name, address), to: person("Margaret", "margaret@example.co.uk"), subject: subject.into(), date: Some(now - i64::from(index) * 40_000), new: new && index < 9, answered: index == 3, files: index == 3 }
        }).collect();
        let post = Post::open(account.clone(), Apps::load(), None, || {});
        let folder = |name: &str, kind| Folders { name: name.into(), label: name.into(), kind };
        let folders = vec![Folders { label: "Inbox".into(), ..folder(INBOX, Folder::Inbox) }, folder("Sent", Folder::Sent), folder("Spam", Folder::Spam), folder("Bin", Folder::Bin)];
        let list = Letters { place: place.clone(), search: None, number: 0, pages: 2, total: 33, glances: glances.clone(), remembered: false };
        let saved = Saved { accounts: vec![account.clone()], people: vec![person("Rose Smith", "rose@garden.test")] };
        self.email = Email { open: true, saved, folder: INBOX.into(), shown: Some(account.address.clone()), ..Email::default() };
        self.email.boxes.push(Mailbox { account: account.clone(), post, folders, list: Some(list), new: 2, trouble: None, busy: false });
        if read {
            let words = |text: &str| Block { spans: vec![Span { text: text.into(), bold: false, link: None }], heading: false, quoted: false };
            let blocks = ["Hello Margaret,", "Are you free for lunch on Sunday? Tom and Anna are coming too. I can collect you at 12 and bring you home after tea.", "Love, Rose"].map(words).to_vec();
            let message = Message { from: person("Rose Smith", "rose@garden.test"), reply_to: None, to: vec![person("Margaret", "margaret@example.co.uk")], cc: Vec::new(), subject: "Sunday lunch".into(), date: Some(now), blocks, files: Vec::new(), id: "1".into(), references: Vec::new(), partly: false };
            self.email.reading = Some(Reading { address: account.address, glance: glances[0].clone(), place, message: Some(Box::new(message)), signs: Vec::new(), moving: false, earlier: false });
        }
    }

    pub fn finish_reading(&mut self) {
        self.stop_speaking();
        self.email.reading = None;
    }

    /// Moves the email that is open. It can be put back while Undo is showing.
    pub fn move_email(&mut self, to: &str, said: &str) {
        let Some(reading) = self.email.reading.take() else { return };
        self.stop_speaking();
        let id = reading.message.as_ref().map(|message| message.id.clone()).unwrap_or_default();
        let thrown = self.email.mailbox(&reading.address).is_some_and(|mailbox| matches!(mailbox.kind(to), Folder::Bin | Folder::Spam));
        let at = self.email.favourites.iter().position(|one| one.is(&reading.address, &reading.place, reading.glance.uid));
        let favourite = at.map(|at| self.email.favourites[at].clone());
        if let Some(at) = at {
            if thrown { drop(self.email.favourites.remove(at)) } else { self.email.favourites[at].moved_to(to) }
            let _ = self.vault.save("email-favourites", &self.email.favourites);
        }
        self.email.undo = (!id.is_empty()).then(|| Undo { address: reading.address.clone(), from: to.into(), to: reading.place.folder.clone(), id, favourite });
        if let Some(mailbox) = self.email.mailbox(&reading.address) {
            if let Some(list) = &mut mailbox.list {
                list.glances.retain(|glance| glance.uid != reading.glance.uid);
            }
            mailbox.ask(Ask::Move { place: reading.place, uid: reading.glance.uid, to: to.into() });
        }
        self.say(if self.email.undo.is_some() { format!("{said} Press Put it back if you did not mean to.") } else { said.to_owned() });
    }

    pub fn delete_email(&mut self) {
        let Some(reading) = &self.email.reading else { return };
        let (address, folder) = (reading.address.clone(), reading.place.folder.clone());
        let Some(mailbox) = self.email.mailbox(&address) else { return };
        let bin = mailbox.folder(Folder::Bin).map(|bin| bin.name.clone());
        match bin {
            Some(bin) if bin != folder => self.move_email(&bin, "That email is in the Bin."),
            // It is already in the Bin, or there isn't one, so it can't come back.
            _ => self.ask_first(Dialog::EraseEmail),
        }
    }

    pub fn erase_email(&mut self) {
        let Some(reading) = self.email.reading.take() else { return };
        if let Some(mailbox) = self.email.mailbox(&reading.address) {
            mailbox.ask(Ask::Erase { place: reading.place.clone(), uid: reading.glance.uid });
        }
        if self.email.is_favourite(&reading.address, &reading.place, reading.glance.uid) {
            self.email.favourites.retain(|one| !one.is(&reading.address, &reading.place, reading.glance.uid));
            let _ = self.vault.save("email-favourites", &self.email.favourites);
        }
        self.email.undo = None;
        self.say("That email is gone.");
    }

    pub fn put_back(&mut self) {
        let Some(undo) = self.email.undo.take() else { return };
        if let Some(mut one) = undo.favourite {
            self.email.favourites.retain(|other| other.address != one.address || other.id != one.id);
            one.moved_to(&undo.to);
            self.email.favourites.push(one);
            let _ = self.vault.save("email-favourites", &self.email.favourites);
        }
        if let Some(mailbox) = self.email.mailbox(&undo.address) {
            mailbox.ask(Ask::PutBack { from: undo.from, to: undo.to, id: undo.id });
            self.say("I have put that email back.");
        }
    }

    pub fn mark_as_new(&mut self) {
        let Some(reading) = self.email.reading.take() else { return };
        if let Some(mailbox) = self.email.mailbox(&reading.address) {
            mailbox.ask(Ask::Mark { place: reading.place.clone(), uid: reading.glance.uid, new: true });
        }
        if let Some(one) = self.email.favourites.iter_mut().find(|one| one.is(&reading.address, &reading.place, reading.glance.uid)) {
            one.glance.new = true;
        }
        self.say("It will show as new again.");
    }

    // ---- Files that came with an email ------------------------------------

    pub fn open_attachment(&mut self, file: &File, ctx: &Context) {
        if file.is_risky() {
            return self.say("That kind of file can harm a computer, so I will not open it. If you were expecting it, ask someone you trust.");
        }
        match keep(&self.scratch.join("email"), file) {
            Ok(path) if crate::reader::can_show(&path) => self.read_file(&path, ctx),
            Ok(_) => self.say("I can't show that kind of file here. Press Save, then open it from My Files."),
            Err(_) => self.say("I could not open that file. The disk may be full."),
        }
    }

    pub fn save_attachment(&mut self, file: &File, ctx: &Context) {
        if file.is_risky() {
            return self.say("That kind of file can harm a computer, so I will not save it. If you were expecting it, ask someone you trust.");
        }
        let Some(folder) = self.folders.documents.as_ref().map(|documents| documents.join("Email files")) else {
            return self.say("I could not find your Documents folder.");
        };
        match keep(&folder, file) {
            Ok(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.say(format!("I have saved “{name}” in Documents, in the folder Email files."));
                self.look_for_files(ctx);
            }
            Err(_) => self.say("I could not save that file. The disk may be full."),
        }
    }

    // ---- Writing ----------------------------------------------------------

    fn write(&mut self, kept: Kept) {
        let copies = !kept.draft.cc.is_empty() || !kept.draft.bcc.is_empty();
        self.stop_speaking();
        self.email.writing = Some(Writing { id: kept.id, draft: kept.draft, changed: None, copies, choosing: false, search: String::new(), trouble: None, not_saved: false });
    }

    pub fn write_new(&mut self, draft: Draft) {
        let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        self.write(Kept { id, draft });
    }

    pub fn write_email(&mut self) {
        if let Some(draft) = self.email.usual().map(Draft::new) {
            self.write_new(draft);
            self.say("Who is it for? Type a name or an email address.");
        }
    }

    /// Answers the email that is open, or passes it on.
    pub fn answer_email(&mut self, make: impl FnOnce(&Message, &Account) -> Draft) {
        let Some(reading) = &self.email.reading else { return };
        let Some((message, account)) = reading.message.as_ref().zip(self.email.account(&reading.address)) else { return };
        let mut draft = make(message, account);
        if draft.answers.is_some() {
            draft.place = Some((reading.place.clone(), reading.glance.uid));
        }
        self.write_new(draft);
    }

    pub fn go_on_writing(&mut self, id: u64) {
        if let Some(kept) = self.email.drafts.iter().find(|kept| kept.id == id).cloned() {
            self.write(kept);
        }
    }

    pub fn save_draft(&mut self) {
        let Some(writing) = &mut self.email.writing else { return };
        if writing.changed.take().is_none() || self.email.sending.is_some() {
            return;
        }
        let kept = Kept { id: writing.id, draft: writing.draft.clone() };
        self.email.drafts.retain(|other| other.id != kept.id);
        if !kept.draft.is_empty() {
            self.email.drafts.insert(0, kept);
        }
        let failed = self.vault.save("email-drafts", &self.email.drafts).is_err();
        if let Some(writing) = &mut self.email.writing {
            writing.not_saved = failed;
            if failed {
                // Tried again a little later.
                writing.changed = Some(Instant::now() + Duration::from_secs(20));
            }
        }
    }

    pub fn finish_writing(&mut self) {
        self.save_draft();
        let kept = self.email.writing.take().is_some_and(|writing| self.email.drafts.iter().any(|kept| kept.id == writing.id));
        if kept {
            self.say("I have kept your email. You can finish it later, under Unfinished.");
        }
    }

    pub fn throw_draft_away(&mut self) {
        if let Some(writing) = self.email.writing.take() {
            self.email.drafts.retain(|kept| kept.id != writing.id);
            let _ = self.vault.save("email-drafts", &self.email.drafts);
            self.say("That email has been thrown away.");
        }
    }

    pub fn attach(&mut self, path: PathBuf) {
        let Some(writing) = &mut self.email.writing else { return };
        let file = Attachment::Here(path);
        let name = file.name();
        if !writing.draft.files.contains(&file) {
            writing.draft.files.push(file);
        }
        writing.changed = Some(Instant::now());
        writing.choosing = false;
        self.say(format!("“{name}” will go with your email."));
    }

    /// Checks everything that can be checked, then asks before it goes.
    pub fn ask_to_send(&mut self) {
        let Some(writing) = &mut self.email.writing else { return };
        writing.trouble = None;
        let everybody = match writing.draft.everybody() {
            Ok(people) if people.is_empty() => Err("Please say who it is for first.".to_owned()),
            Ok(people) => Ok(people),
            Err(trouble) => Err(trouble.words()),
        };
        let people = match everybody {
            Ok(people) => people,
            Err(why) => {
                writing.trouble = Some(why.clone());
                return self.say(why);
            }
        };
        let mut lines: Vec<String> = Vec::new();
        let own = writing.draft.body.to_lowercase();
        if writing.draft.subject.trim().is_empty() {
            lines.push("It has no subject.".into());
        }
        if own.trim().is_empty() && writing.draft.files.is_empty() && writing.draft.quoted.is_empty() {
            lines.push("You have not written anything in it.".into());
        }
        if writing.draft.files.is_empty() && ["attached", "attachment", "enclosed"].iter().any(|word| own.contains(word)) {
            lines.push("You wrote that something is attached, but there is no file with it.".into());
        }
        let answers = writing.draft.answers.is_some();
        let strangers: Vec<&str> = people.iter().filter(|person| !self.email.has_written_to(&person.address)).map(|person| person.address.as_str()).collect();
        if !strangers.is_empty() && !answers {
            lines.push(format!("You have not written to {} from here before, so please check it is right.", strangers.join(", ")));
        }
        let to = people.iter().map(|person| if person.name.is_empty() { person.address.clone() } else { format!("{} ({})", person.name, person.address) });
        let mut text = format!("It will go to {}.", to.collect::<Vec<_>>().join(", "));
        for line in lines {
            text += "\n\n";
            text += &line;
        }
        self.ask_first(Dialog::SendEmail(text));
    }

    pub fn send_email(&mut self) {
        // Kept until it has really gone.
        if let Some(writing) = &mut self.email.writing {
            writing.changed = Some(Instant::now());
        }
        self.save_draft();
        let Some((id, draft)) = self.email.writing.as_ref().map(|writing| (writing.id, writing.draft.clone())) else { return };
        let from = draft.from.clone();
        let Some(mailbox) = self.email.mailbox(&from) else { return self.say("Please choose which of your addresses to send it from.") };
        mailbox.post.ask(Ask::Send(Box::new(draft)));
        self.email.sending = Some((from, id));
        self.say("I am sending your email.");
    }

    // ---- Accounts ---------------------------------------------------------

    pub fn add_account(&mut self) {
        self.email.adding = Some(Adding { name: self.settings.name.clone(), ..Adding::default() });
        self.say("Type your email address, and I will work out the rest.");
    }

    pub fn sign_in_again(&mut self, address: &str, ctx: &Context) {
        let Some(account) = self.email.account(address).cloned() else { return };
        self.email.adding = Some(Adding { address: account.address, name: account.name, ..Adding::default() });
        self.look_up_address(ctx);
    }

    pub fn look_up_address(&mut self, ctx: &Context) {
        let Some(adding) = &mut self.email.adding else { return };
        adding.address = adding.address.trim().to_owned();
        adding.trouble = None;
        adding.not_found = false;
        if companion_mail::people(&adding.address).map_or(true, |people| people.len() != 1) {
            let words = "That does not look like an email address. It should look like name@example.com.";
            adding.trouble = Some(words.into());
            return self.say(words);
        }
        if let Some(found) = companion_mail::known(&adding.address) {
            adding.found = Some(found);
            return;
        }
        let address = adding.address.clone();
        adding.looking = Some(away(move || companion_mail::look_up(&address), ctx));
    }

    pub fn is_run_by(&mut self, company: Company) {
        if let Some(adding) = &mut self.email.adding {
            adding.found = Some(companion_mail::run_by(company, &adding.address));
            adding.not_found = false;
        }
    }

    pub fn use_by_hand(&mut self) {
        let Some(adding) = &mut self.email.adding else { return };
        let Some(typed) = &adding.by_hand else { return };
        let server = |host: &str, port: &str, usual: u16| {
            let port = if port.trim().is_empty() { usual } else { port.trim().parse().ok()? };
            let host = host.trim().to_owned();
            let user = if typed.user.trim().is_empty() { adding.address.clone() } else { typed.user.trim().to_owned() };
            let safety = if matches!(port, 587 | 143 | 25) { Safety::Upgraded } else { Safety::Always };
            let fine = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
            fine.then_some(Server { host, port, safety, user })
        };
        match server(&typed.incoming, &typed.incoming_port, 993).zip(server(&typed.outgoing, &typed.outgoing_port, 465)) {
            Some((incoming, outgoing)) => {
                let name = adding.address.rsplit('@').next().unwrap_or_default().to_owned();
                adding.found = Some(Found { name, how: How::Password, incoming, outgoing });
                adding.by_hand = None;
                adding.not_found = false;
                adding.trouble = None;
            }
            None => adding.trouble = Some("Please check the two server names and their numbers.".into()),
        }
    }

    /// Tries a password, both for reading and for sending, before keeping it.
    pub fn use_password(&mut self, password: String, ctx: &Context) {
        let Some(adding) = &mut self.email.adding else { return };
        let Some(found) = &adding.found else { return };
        // Google, Yahoo and Apple show these with spaces that are not part of it.
        let separate = adding.app_password || matches!(found.how, How::AppPassword { .. });
        let password = if separate { password.split_whitespace().collect() } else { password };
        if password.is_empty() {
            return self.say("Please type your password first.");
        }
        self.try_account(Secret::Password(password), ctx);
    }

    fn try_account(&mut self, secret: Secret, ctx: &Context) {
        let Some(adding) = &mut self.email.adding else { return };
        let Some(found) = adding.found.clone() else { return };
        let old = self.email.saved.accounts.iter().find(|account| account.address.eq_ignore_ascii_case(&adding.address));
        let account = Account {
            label: old.map_or(found.name, |old| old.label.clone()),
            address: old.map_or(adding.address.clone(), |old| old.address.clone()),
            name: adding.name.trim().to_owned(),
            ending: old.map(|old| old.ending.clone()).unwrap_or_default(),
            incoming: found.incoming,
            outgoing: found.outgoing,
            secret,
        };
        adding.trouble = None;
        adding.password.clear();
        adding.checking = Some(away(move || companion_mail::check(account, &Apps::load()), ctx));
        self.say("I am checking that it works. This can take a minute.");
    }

    /// Opens the company's own page. Google refuses to open inside another
    /// program, so that one has to be in the computer's ordinary browser.
    pub fn sign_in_on_page(&mut self, company: Company, ctx: &Context) {
        let Some(adding) = &mut self.email.adding else { return };
        let wake = ctx.clone();
        match companion_mail::sign_in(company, &adding.address, &Apps::load(), move || wake.request_repaint()) {
            Ok(login) => {
                let page = login.page.clone();
                adding.login = Some(login);
                let title = format!("Sign in to {}", company.name());
                let help = "Sign in, then say yes when it asks. This window closes by itself.";
                if company == Company::Microsoft && self.web.open_popup(&page, &title, help, false, ctx) {
                    return self.say("Here is Microsoft's own sign-in page. When you have finished, I will do the rest.");
                }
                match platform::open_web(&page) {
                    Ok(()) => self.say(format!("{}'s own page is opening. Sign in and say yes when it asks, then press the Home button to come back here.", company.name())),
                    Err(why) => {
                        if let Some(adding) = &mut self.email.adding {
                            adding.login = None;
                        }
                        self.say(why);
                    }
                }
            }
            Err(why) => self.say(why),
        }
    }

    /// The page where a separate password is made.
    pub fn open_password_page(&mut self, page: &str, company: &str, ctx: &Context) {
        let google = page.contains("google.com");
        let title = format!("Make a password with {company}");
        if !google && self.web.open_popup(page, &title, "Make the password, copy it, then close this window and press Paste.", false, ctx) {
            return;
        }
        match platform::open_web(page) {
            Ok(()) => self.say("Their page is opening. Make the password and copy it, then press the Home button to come back here."),
            Err(why) => self.say(why),
        }
    }

    fn adding_work(&mut self, ctx: &Context) {
        let Some(adding) = &mut self.email.adding else { return };
        if let Some(found) = ready(&mut adding.looking) {
            match found {
                Ok(found) => adding.found = Some(found),
                Err(_) => {
                    adding.not_found = true;
                    self.say("I could not work out who runs that address. Please choose below.");
                }
            }
            return;
        }
        if let Some(token) = adding.login.as_ref().and_then(Login::finished) {
            adding.login = None;
            self.web.close_popup();
            platform::bring_to_front();
            match (token, self.email.adding.as_ref().and_then(|adding| adding.found.as_ref()).map(|found| found.how)) {
                (Ok(refresh), Some(How::Page { company, .. })) => self.try_account(Secret::Token { company, refresh }, ctx),
                (Err(why), _) => self.say(why),
                _ => {}
            }
            return;
        }
        let Some(result) = ready(&mut adding.checking) else { return };
        match result {
            Ok(account) => {
                self.email.adding = None;
                self.keep_account(account, ctx);
            }
            Err(trouble) => {
                let mut words = trouble.words();
                if trouble == Trouble::Refused && adding.app_password {
                    words = "Google did not accept that. It has to be the 16 letters Google made for you, not your usual password.".into();
                }
                adding.trouble = Some(words.clone());
                self.say(words);
            }
        }
    }

    fn keep_account(&mut self, account: Account, ctx: &Context) {
        let address = account.address.clone();
        self.email.boxes.retain(|mailbox| mailbox.account.address != address);
        match self.email.saved.accounts.iter_mut().find(|known| known.address == address) {
            Some(known) => *known = account.clone(),
            None => self.email.saved.accounts.push(account.clone()),
        }
        if !self.save_email() {
            return;
        }
        self.sign_in_to(account, ctx);
        // In the order they were added, whichever was signed in to last.
        let order: Vec<String> = self.email.saved.accounts.iter().map(|account| account.address.clone()).collect();
        self.email.boxes.sort_by_key(|mailbox| order.iter().position(|address| *address == mailbox.account.address));
        self.email.shown = Some(address);
        self.email.folder = INBOX.into();
        self.email.searching = false;
        self.say("Your email is ready.");
    }

    pub fn save_about(&mut self, ctx: &Context) {
        let Some(mut about) = self.email.about.take() else { return };
        if about.label.trim().is_empty() {
            about.label = about.address.rsplit('@').next().unwrap_or_default().to_owned();
        }
        let Some(account) = self.email.saved.accounts.iter_mut().find(|account| account.address == about.address) else { return };
        // The password or token may have been changed since the copy was made.
        about.secret = account.secret.clone();
        *account = about.clone();
        self.keep_account(about, ctx);
        self.say("Your changes are saved.");
    }

    pub fn remove_account(&mut self, address: &str) {
        self.email.about = None;
        self.email.boxes.retain(|mailbox| mailbox.account.address != address);
        self.email.saved.accounts.retain(|account| account.address != address);
        self.email.favourites.retain(|one| one.address != address);
        let _ = self.vault.save("email-favourites", &self.email.favourites);
        self.vault.empty_drawer(address);
        self.email.shown = self.email.saved.accounts.first().map(|account| account.address.clone());
        self.email.folder = INBOX.into();
        if self.save_email() {
            self.say("That address has been removed from this computer. Your emails are still with the email company.");
        }
    }
}

fn mailbox_trouble(email: &mut Email, address: &str, trouble: Trouble) {
    // An email that never arrived can't be shown.
    if email.reading.as_ref().is_some_and(|reading| reading.address == address && reading.message.is_none()) {
        email.reading = None;
    }
    if let Some(mailbox) = email.mailbox(address) {
        mailbox.trouble = Some(trouble);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_from_strangers_stay_where_they_are_put() {
        assert_eq!(safe_name("../../.bashrc"), "bashrc");
        assert_eq!(safe_name("a\\b:c\u{0}.pdf"), "b c .pdf");
        assert_eq!(safe_name("..."), "File");
        let folder = tempfile::tempdir().unwrap();
        let file = File { name: "../Tea.pdf".into(), kind: String::new(), bytes: b"1".to_vec() };
        let (one, two) = (keep(folder.path(), &file).unwrap(), keep(folder.path(), &file).unwrap());
        assert_eq!((one, two), (folder.path().join("Tea.pdf"), folder.path().join("Tea 2.pdf")));
    }
}
