//! One mailbox, looked after on its own thread so that the screen never waits.

use companion_core::log;
use crate::{
    account::{Account, Apps, Secret, Trouble, said},
    door::{self, Line},
    read::{self, Message, Person},
    sign_in,
    write::{self, Draft},
};
use companion_core::vault::Drawer;
use imap::{
    extensions::idle::{WaitOutcome, stop_on_any},
    types::Flag,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
    net::{Shutdown, TcpStream},
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};

pub const PAGE: u32 = 20;
/// Larger than any company allows, so nothing real is refused.
const MOST: u32 = 60_000_000;
/// Enough for the words of almost any email.
const FIRST: u32 = 256_000;
const CHUNK: u32 = 4_000_000;
/// The largest that is kept on this computer.
const KEPT: usize = 10_000_000;
/// All that is kept for one account.
const DRAWER: u64 = 200_000_000;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Folder {
    Inbox,
    Sent,
    Drafts,
    Spam,
    Bin,
    Archive,
    Own,
}

/// A folder as the company names it, and the number that says its emails are
/// still the ones we were told about.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Place {
    pub folder: String,
    pub stamp: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Folders {
    pub kind: Folder,
    /// The company's own name for it, used to open it.
    pub name: String,
    pub label: String,
}

/// One line in a list of emails.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Glance {
    pub uid: u32,
    pub from: Person,
    pub to: Person,
    pub subject: String,
    pub date: Option<i64>,
    pub new: bool,
    pub answered: bool,
    pub files: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Page {
    pub place: Place,
    pub search: Option<String>,
    /// From 0, newest first.
    pub number: u32,
    pub pages: u32,
    pub total: u32,
    pub glances: Vec<Glance>,
    /// As it was last time. The real one is on its way.
    #[serde(default)]
    pub remembered: bool,
}

pub enum Ask {
    Folders,
    List { folder: String, page: u32, search: Option<String> },
    Read { place: Place, uid: u32 },
    /// Opens an email that was last seen here, wherever it is now. With `have`,
    /// it is on the screen already, and only its place is wanted.
    Find { place: Place, uid: u32, id: String, have: bool },
    /// It was opened from the ones kept here, so the company is told.
    Seen { place: Place, uid: u32 },
    /// Something has arrived or changed.
    Look,
    Mark { place: Place, uid: u32, new: bool },
    Move { place: Place, uid: u32, to: String },
    /// Finds an email that was moved and brings it back.
    PutBack { from: String, to: String, id: String },
    Erase { place: Place, uid: u32 },
    Make(String),
    Send(Box<Draft>),
    Close,
}

pub enum Answer {
    Folders(Vec<Folders>),
    List(Page),
    Message { place: Place, uid: u32, message: Box<Message> },
    /// Where an email that was looked for is now.
    Found { place: Place, uid: u32, now: Place, now_uid: u32 },
    /// It was looked for everywhere, and it is not in the mailbox any more.
    Missing { place: Place, uid: u32 },
    /// Something in this folder has changed, so its list is out of date.
    Changed,
    Sent,
    /// How many new emails are in the inbox, whether its list is out of date,
    /// and whether something has just arrived.
    New { count: u32, look: bool, arrived: bool },
    /// A new token to keep instead of the old one.
    Token(String),
    NotSent(Trouble),
    Trouble(Trouble),
}

/// The way to talk to one mailbox. Dropping it signs out.
pub struct Post {
    ask: Sender<Ask>,
    answers: Receiver<Answer>,
    tell: Sender<Answer>,
    wake: Arc<dyn Fn() + Send + Sync>,
    drawer: Option<Drawer>,
}

impl Post {
    /// What has been fetched is kept in the drawer, and shown from there at once
    /// while the company is asked for the newest.
    pub fn open(account: Account, apps: Apps, drawer: Option<Drawer>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (ask, asked) = channel();
        let (tell, answers) = channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let mut office = Office {
            account,
            apps,
            session: None,
            here: None,
            pass: None,
            folders: Vec::new(),
            everything: None,
            answers: tell.clone(),
            wake: wake.clone(),
            seen: None,
            ask: ask.clone(),
            drawer: drawer.clone(),
            known: HashMap::new(),
            ahead: Vec::new(),
            can: HashMap::new(),
            watch: None,
        };
        std::thread::spawn(move || office.work(&asked));
        Self { ask, answers, tell, wake, drawer }
    }

    pub fn ask(&self, ask: Ask) {
        match (&ask, &self.drawer) {
            (Ask::Folders, Some(drawer)) => {
                if let Some(folders) = remembered(drawer, "folders") {
                    let _ = self.tell.send(Answer::Folders(folders));
                }
            }
            (Ask::List { folder, page: 0, search: None }, Some(drawer)) => {
                if let Some(page) = remembered::<Page>(drawer, &list_name(folder)) {
                    let _ = self.tell.send(Answer::List(Page { remembered: true, ..page }));
                }
            }
            (Ask::Read { place, uid } | Ask::Find { place, uid, .. }, Some(drawer)) if drawer.has(&letter_name(place, *uid)) => {
                // Not on the screen's own thread, because it may be large.
                let (drawer, place, uid) = (drawer.clone(), place.clone(), *uid);
                let (tell, wake, office) = (self.tell.clone(), self.wake.clone(), self.ask.clone());
                let id = if let Ask::Find { id, .. } = &ask { Some(id.clone()) } else { None };
                std::thread::spawn(move || {
                    match drawer.get(&letter_name(&place, uid)).and_then(|bytes| read::read(&bytes)) {
                        Some(message) => {
                            let _ = tell.send(Answer::Message { place: place.clone(), uid, message: Box::new(message) });
                            wake();
                            let _ = office.send(match id {
                                Some(id) => Ask::Find { place, uid, id, have: true },
                                None => Ask::Seen { place, uid },
                            });
                        }
                        None => {
                            drawer.remove(&letter_name(&place, uid));
                            let _ = office.send(match id {
                                Some(id) => Ask::Find { place, uid, id, have: false },
                                None => Ask::Read { place, uid },
                            });
                        }
                    }
                });
                return;
            }
            _ => {}
        }
        let _ = self.ask.send(ask);
    }

    pub fn answer(&self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}

impl Drop for Post {
    fn drop(&mut self) {
        let _ = self.ask.send(Ask::Close);
    }
}

type Session = imap::Session<Line>;

fn letter_name(place: &Place, uid: u32) -> String {
    format!("letter {} {uid} {}", place.stamp, place.folder)
}

fn list_name(folder: &str) -> String {
    format!("list {folder}")
}

fn remembered<T: DeserializeOwned>(drawer: &Drawer, name: &str) -> Option<T> {
    serde_json::from_slice(&drawer.get(name)?).ok()
}

/// A second connection that only waits to be told that something has arrived.
struct Watch {
    plug: TcpStream,
    thread: JoinHandle<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.plug.shutdown(Shutdown::Both);
    }
}

fn watch(account: &Account, pass: Option<&str>, office: Sender<Ask>) -> Option<Watch> {
    let mut plug = None;
    let mut session = sign_in_to(account, pass, &mut plug).ok()?;
    if !session.capabilities().is_ok_and(|can| can.has_str("IDLE")) || session.examine("INBOX").is_err() {
        return None;
    }
    let thread = std::thread::spawn(move || {
        loop {
            // Started again every few minutes, because home routers forget
            // connections that are quiet for long.
            let waited = session.idle().timeout(Duration::from_secs(240)).keepalive(false).wait_while(stop_on_any);
            match waited {
                Ok(WaitOutcome::TimedOut) => {}
                Ok(WaitOutcome::MailboxChanged) => {
                    if office.send(Ask::Look).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    Some(Watch { plug: plug?, thread })
}

struct Office {
    account: Account,
    apps: Apps,
    session: Option<Session>,
    /// The folder that is open now.
    here: Option<Place>,
    pass: Option<(String, Instant)>,
    folders: Vec<Folders>,
    /// Gmail's folder of everything, which also has what was archived.
    everything: Option<String>,
    answers: Sender<Answer>,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// How the inbox was when it was last counted.
    seen: Option<(u32, u32)>,
    ask: Sender<Ask>,
    drawer: Option<Drawer>,
    /// The top lines never change, so each is fetched only once.
    known: HashMap<(Place, u32), Glance>,
    /// Emails to fetch while nothing else is wanted, so that they open at once.
    ahead: Vec<(Place, u32)>,
    can: HashMap<&'static str, bool>,
    watch: Option<Watch>,
}

struct Bearer {
    text: String,
    said: std::cell::Cell<bool>,
}

impl imap::Authenticator for Bearer {
    type Response = String;
    fn process(&self, _: &[u8]) -> String {
        // A second question is the reason it was refused, and wants no answer.
        if self.said.replace(true) { String::new() } else { self.text.clone() }
    }
}

fn is_lost(error: &imap::Error) -> bool {
    matches!(error, imap::Error::Io(_) | imap::Error::ConnectionLost | imap::Error::Bye(_) | imap::Error::TagMismatch(_) | imap::Error::Parse(_))
}

fn trouble(error: imap::Error, account: &Account) -> Trouble {
    log::fault("reading email", &error);
    match error {
        imap::Error::No(no) => Trouble::Other(said(&no.information)),
        imap::Error::Bad(bad) => Trouble::Other(said(&bad.information)),
        error if is_lost(&error) => Trouble::Offline(account.incoming.host.clone()),
        _ => Trouble::Other(String::new()),
    }
}

impl Office {
    fn work(&mut self, asked: &Receiver<Ask>) {
        let mut awake = SystemTime::now();
        let mut kept = 0;
        loop {
            let wait = if self.ahead.is_empty() || self.session.is_none() { Duration::from_secs(45) } else { Duration::ZERO };
            let next = asked.recv_timeout(wait);
            // The computer has been asleep, so the old connection is no use, and
            // finding that out by using it would take a long time.
            if awake.elapsed().is_ok_and(|gap| gap > Duration::from_secs(110)) {
                self.hang_up();
            }
            awake = SystemTime::now();
            match next {
                Ok(Ask::Close) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(ask) => self.answer(ask),
                Err(RecvTimeoutError::Timeout) if self.ahead.is_empty() => {
                    self.look();
                    self.keep_watch();
                }
                Err(RecvTimeoutError::Timeout) => {
                    kept += u32::from(self.fetch_ahead());
                    if self.ahead.is_empty() {
                        self.keep_watch();
                    }
                    if kept >= 20 {
                        kept = 0;
                        if let Some(drawer) = &self.drawer {
                            drawer.tidy(DRAWER);
                        }
                    }
                }
            }
            awake = awake.max(SystemTime::now());
        }
        self.watch = None;
        if let Some(mut session) = self.session.take() {
            let _ = session.logout();
        }
    }

    fn tell(&self, answer: Answer) {
        let _ = self.answers.send(answer);
        (self.wake)();
    }

    fn hang_up(&mut self) {
        self.session = None;
        self.here = None;
        self.watch = None;
    }

    fn keep(&self, name: &str, data: &[u8]) {
        if let Some(drawer) = &self.drawer {
            let _ = drawer.put(name, data);
        }
    }

    fn keep_watch(&mut self) {
        if self.session.is_none() || self.watch.as_ref().is_some_and(|watch| !watch.thread.is_finished()) || self.can.get("no watch").is_some() {
            return;
        }
        let Ok(pass) = self.pass() else { return };
        self.watch = watch(&self.account, pass.as_deref(), self.ask.clone());
        if self.watch.is_none() {
            // Not every company offers it, and asking every so often still works.
            self.can.insert("no watch", true);
        }
    }

    /// Whether anything has changed since the last time.
    fn look(&mut self) {
        // Asking again and again with a wrong password could lock the account.
        if self.can.contains_key("refused") {
            return;
        }
        let lost = self.session.is_none();
        self.count(true);
        if lost && self.session.is_some() {
            self.tell(Answer::Changed);
        }
    }

    /// Nothing is said when this fails, because the user did not ask for it.
    fn count(&mut self, look: bool) {
        // Without the first step, some companies answer with what they said before.
        let counted = self.session().and_then(|session| Ok(session.noop().and_then(|()| session.status("INBOX", "(MESSAGES UNSEEN)"))));
        match counted {
            Ok(Ok(inbox)) => {
                let now = (inbox.exists, inbox.unseen.unwrap_or(0));
                let before = self.seen.replace(now);
                if before != Some(now) {
                    let arrived = before.is_some_and(|before| now.0 > before.0);
                    self.tell(Answer::New { count: now.1, look: look && before.is_some(), arrived });
                }
            }
            failed => {
                if matches!(failed, Err(Trouble::Refused | Trouble::SignInAgain(_))) {
                    self.can.insert("refused", true);
                }
                self.session = None;
                self.here = None;
            }
        }
    }

    /// Fetches one email that is likely to be opened. Gives back whether it did.
    fn fetch_ahead(&mut self) -> bool {
        let Some((place, uid)) = self.ahead.pop() else { return false };
        let name = letter_name(&place, uid);
        if self.drawer.as_ref().is_none_or(|drawer| drawer.has(&name)) {
            return false;
        }
        let whole = self.open(&place).and_then(|()| self.part(uid, 0, FIRST));
        match whole {
            Ok((bytes, size)) if bytes.len() as u32 >= size => {
                self.keep(&name, &bytes);
                true
            }
            // Too large to fetch before it is wanted.
            Ok(_) => false,
            Err(_) => {
                self.ahead.clear();
                false
            }
        }
    }

    fn answer(&mut self, ask: Ask) {
        if let Ask::Send(draft) = ask {
            return self.send(&draft);
        }
        if matches!(ask, Ask::Look) {
            return self.look();
        }
        if let Ask::Seen { place, uid } = ask {
            self.ahead.retain(|other| *other != (place.clone(), uid));
            let told = self.open(&place).and_then(|()| self.with(|session| session.uid_store(uid.to_string(), "+FLAGS.SILENT (\\Seen)")).map(|_| ()));
            if told.is_ok() {
                self.count(false);
            }
            return;
        }
        let mut result = self.do_it(&ask);
        // A connection left alone for a while may have been closed.
        if let Err(Trouble::Offline(_)) = result {
            self.hang_up();
            result = self.do_it(&ask);
        }
        match result {
            Ok(answer) => {
                let count = matches!(answer, Answer::List(_) | Answer::Changed | Answer::Message { .. } | Answer::Found { .. });
                let read = if let Answer::Message { uid, .. } = &answer { Some(*uid) } else { None };
                self.tell(answer);
                if let Some(uid) = read {
                    // Marked as read on a best effort: some folders can't be
                    // changed. The user already has it on the screen.
                    let _ = self.with(|session| session.uid_store(uid.to_string(), "+FLAGS.SILENT (\\Seen)"));
                }
                if count {
                    self.count(false);
                }
            }
            Err(trouble) => {
                if matches!(trouble, Trouble::Offline(_) | Trouble::NotPrivate(_)) {
                    self.session = None;
                }
                self.tell(Answer::Trouble(trouble));
            }
        }
    }

    /// The word that proves who the user is, for companies with their own page.
    fn pass(&mut self) -> Result<Option<String>, Trouble> {
        let Secret::Token { company, refresh } = &self.account.secret else { return Ok(None) };
        let company = *company;
        if let Some((word, until)) = &self.pass {
            if Instant::now() < *until {
                return Ok(Some(word.clone()));
            }
        }
        let pass = sign_in::pass(company, refresh, &self.apps)?;
        if let Some(refresh) = pass.refresh {
            self.account.secret = Secret::Token { company, refresh: refresh.clone() };
            self.tell(Answer::Token(refresh));
        }
        self.pass = Some((pass.word.clone(), Instant::now() + Duration::from_secs(pass.seconds.saturating_sub(120))));
        Ok(Some(pass.word))
    }

    fn session(&mut self) -> Result<&mut Session, Trouble> {
        if self.session.is_none() {
            let pass = self.pass()?;
            self.here = None;
            self.session = Some(sign_in_to(&self.account, pass.as_deref(), &mut None)?);
        }
        self.session.as_mut().ok_or(Trouble::Gone)
    }

    /// Runs one step with the mailbox, and turns what goes wrong into words.
    fn with<T>(&mut self, step: impl FnOnce(&mut Session) -> imap::error::Result<T>) -> Result<T, Trouble> {
        let result = step(self.session()?);
        result.map_err(|error| trouble(error, &self.account))
    }

    fn open(&mut self, place: &Place) -> Result<(), Trouble> {
        if self.session.is_some() && self.here.as_ref() == Some(place) {
            return Ok(());
        }
        let (now, _) = self.select(&place.folder)?;
        // After this number changes, the old ones mean different emails.
        if now == *place { Ok(()) } else { Err(Trouble::Gone) }
    }

    fn select(&mut self, folder: &str) -> Result<(Place, u32), Trouble> {
        self.here = None;
        let about = self.with(|session| session.select(folder))?;
        let place = Place { folder: folder.into(), stamp: about.uid_validity.unwrap_or(0) };
        self.here = Some(place.clone());
        Ok((place, about.exists))
    }

    fn do_it(&mut self, ask: &Ask) -> Result<Answer, Trouble> {
        match ask {
            Ask::Folders => {
                self.folders = self.find_folders()?;
                self.keep("folders", &serde_json::to_vec(&self.folders).unwrap_or_default());
                Ok(Answer::Folders(self.folders.clone()))
            }
            Ask::List { folder, page, search } => self.list(folder, *page, search.as_deref()).map(Answer::List),
            Ask::Read { place, uid } => {
                self.open(place)?;
                let message = self.read(place, *uid)?;
                Ok(Answer::Message { place: place.clone(), uid: *uid, message: Box::new(message) })
            }
            Ask::Find { place, uid, id, have } => self.find(place, *uid, id, *have),
            Ask::Mark { place, uid, new } => {
                self.open(place)?;
                let change = if *new { "-FLAGS.SILENT (\\Seen)" } else { "+FLAGS.SILENT (\\Seen)" };
                self.with(|session| session.uid_store(uid.to_string(), change))?;
                Ok(Answer::Changed)
            }
            Ask::Move { place, uid, to } => {
                self.open(place)?;
                self.shift(*uid, to)?;
                Ok(Answer::Changed)
            }
            Ask::PutBack { from, to, id } => {
                self.select(from)?;
                let found = self.with_id(id)?.ok_or(Trouble::Gone)?;
                self.shift(found, to)?;
                Ok(Answer::Changed)
            }
            Ask::Erase { place, uid } => {
                self.open(place)?;
                self.erase(*uid)?;
                Ok(Answer::Changed)
            }
            Ask::Make(label) => {
                let label: String = label.chars().filter(|c| !c.is_control() && !"/\\.%*\"".contains(*c)).take(60).collect();
                let name = utf7_imap::encode_utf7_imap(label.trim().to_owned());
                self.with(|session| session.create(&name))?;
                let _ = self.with(|session| session.subscribe(&name));
                self.folders = self.find_folders()?;
                Ok(Answer::Folders(self.folders.clone()))
            }
            Ask::Send(_) | Ask::Seen { .. } | Ask::Look | Ask::Close => Err(Trouble::Gone),
        }
    }

    /// Where it was last seen is tried first, then every folder but Spam and the Bin.
    fn find(&mut self, place: &Place, uid: u32, id: &str, have: bool) -> Result<Answer, Trouble> {
        let there = self.open(place).and_then(|()| self.fetch(place, uid, place, uid, have));
        if !matches!(there, Err(Trouble::Gone | Trouble::Other(_))) {
            return there;
        }
        if self.folders.is_empty() {
            self.folders = self.find_folders()?;
        }
        let others = self.folders.iter().filter(|folder| !matches!(folder.kind, Folder::Spam | Folder::Bin) && folder.name != place.folder).map(|folder| folder.name.clone());
        let all: Vec<String> = std::iter::once(place.folder.clone()).chain(others).chain(self.everything.clone()).collect();
        // It is only called missing when every folder could be looked in.
        let mut unsure = None;
        for folder in all {
            match self.select(&folder).and_then(|(now, _)| Ok((now, self.with_id(id)?))) {
                Ok((now, Some(found))) => return self.fetch(place, uid, &now, found, have),
                Ok((_, None)) => {}
                // A folder that was renamed or removed is not a reason to stop.
                Err(Trouble::Other(_)) if folder == place.folder => {}
                Err(trouble @ Trouble::Other(_)) => unsure = Some(trouble),
                Err(trouble) => return Err(trouble),
            }
        }
        unsure.map_or_else(|| Ok(Answer::Missing { place: place.clone(), uid }), Err)
    }

    /// The email that was looked for, from the folder that is open now.
    fn fetch(&mut self, place: &Place, uid: u32, now: &Place, now_uid: u32, have: bool) -> Result<Answer, Trouble> {
        let found = Answer::Found { place: place.clone(), uid, now: now.clone(), now_uid };
        if have {
            if self.with(|session| session.uid_search(format!("UID {now_uid} UNDELETED")))?.is_empty() {
                return Err(Trouble::Gone);
            }
            let _ = self.with(|session| session.uid_store(now_uid.to_string(), "+FLAGS.SILENT (\\Seen)"));
            return Ok(found);
        }
        if (now, now_uid) != (place, uid) {
            self.tell(found);
        }
        let message = self.read(now, now_uid)?;
        Ok(Answer::Message { place: now.clone(), uid: now_uid, message: Box::new(message) })
    }

    fn find_folders(&mut self) -> Result<Vec<Folders>, Trouble> {
        let names = self.with(|session| session.list(Some(""), Some("*")))?;
        let mut found: Vec<Folders> = Vec::new();
        for name in names.iter() {
            let marks: Vec<String> = name.attributes().iter().map(|mark| format!("{mark:?}").to_lowercase()).collect();
            let marked = |word: &str| marks.iter().any(|mark| mark.contains(word));
            if marked("noselect") || marked("nonexistent") {
                continue;
            }
            let whole = utf7_imap::decode_utf7_imap(name.name().to_owned());
            let label = name.delimiter().and_then(|mark| whole.rsplit(mark).next()).unwrap_or(&whole).to_owned();
            // Gmail's view of everything would show each email twice.
            if marked("\\\\all") || marked("(all") || marks.iter().any(|mark| mark == "all") {
                self.everything = Some(name.name().to_owned());
                continue;
            }
            if marked("flagged") || marked("important") {
                continue;
            }
            let kind = if name.name().eq_ignore_ascii_case("INBOX") {
                Folder::Inbox
            } else if marked("sent") {
                Folder::Sent
            } else if marked("drafts") {
                Folder::Drafts
            } else if marked("junk") {
                Folder::Spam
            } else if marked("trash") {
                Folder::Bin
            } else if marked("archive") {
                Folder::Archive
            } else {
                Folder::Own
            };
            found.push(Folders { kind, name: name.name().to_owned(), label });
        }
        // Not every company marks them, so the usual names are tried as well.
        const NAMES: &[(Folder, &[&str])] = &[
            (Folder::Sent, &["sent", "sent items", "sent messages", "sent mail"]),
            (Folder::Drafts, &["drafts", "draft"]),
            (Folder::Spam, &["spam", "junk", "bulk", "bulk mail", "junk email", "junk e-mail"]),
            (Folder::Bin, &["trash", "bin", "deleted items", "deleted messages", "deleted"]),
            (Folder::Archive, &["archive"]),
        ];
        for (kind, names) in NAMES {
            if found.iter().any(|folder| folder.kind == *kind) {
                continue;
            }
            let place = names.iter().find_map(|name| found.iter().position(|folder| folder.kind == Folder::Own && folder.label.to_lowercase() == *name));
            if let Some(at) = place {
                found[at].kind = *kind;
            }
        }
        for folder in &mut found {
            folder.label = match folder.kind {
                Folder::Inbox => "Inbox".into(),
                Folder::Sent => "Sent".into(),
                Folder::Drafts => "Drafts".into(),
                Folder::Spam => "Spam".into(),
                Folder::Bin => "Bin".into(),
                Folder::Archive => "Archive".into(),
                Folder::Own => std::mem::take(&mut folder.label),
            };
        }
        found.sort_by_key(|folder| (folder.kind as u8, folder.label.to_lowercase()));
        Ok(found)
    }

    fn list(&mut self, folder: &str, page: u32, search: Option<&str>) -> Result<Page, Trouble> {
        let (place, exists) = self.select(folder)?;
        if self.known.is_empty() {
            let last: Option<Page> = self.drawer.as_ref().and_then(|drawer| remembered(drawer, &list_name(folder)));
            self.know(last.into_iter().filter(|page| page.place == place).flat_map(|page| page.glances));
        }
        let empty = Page { place: place.clone(), search: search.map(str::to_owned), ..Page::default() };
        let (total, number, glances) = match search {
            None => {
                if exists == 0 {
                    return Ok(Page { pages: 1, ..empty });
                }
                let number = page.min((exists - 1) / PAGE);
                let last = exists - number * PAGE;
                let first = last.saturating_sub(PAGE - 1).max(1);
                (exists, number, self.glances(&place, &format!("{first}:{last}"), false)?)
            }
            Some(words) => {
                let words: String = words.chars().filter(|c| !c.is_control()).map(|c| if matches!(c, '"' | '\\') { ' ' } else { c }).collect();
                let mut query: Vec<String> = words.split_whitespace().take(8).map(|word| format!("TEXT \"{word}\"")).collect();
                if query.is_empty() {
                    return Ok(Page { pages: 1, ..empty });
                }
                query.insert(0, "UNDELETED".into());
                if !words.is_ascii() {
                    query.insert(0, "CHARSET UTF-8".into());
                }
                let found = self.with(|session| session.uid_search(query.join(" ")))?;
                let mut found: Vec<u32> = found.into_iter().collect();
                found.sort_unstable_by(|a, b| b.cmp(a));
                if found.is_empty() {
                    return Ok(Page { pages: 1, ..empty });
                }
                let total = found.len() as u32;
                let number = page.min((total - 1) / PAGE);
                let wanted: Vec<String> = found.iter().skip((number * PAGE) as usize).take(PAGE as usize).map(u32::to_string).collect();
                (total, number, self.glances(&place, &wanted.join(","), true)?)
            }
        };
        let page = Page { number, pages: total.div_ceil(PAGE).max(1), total, glances, ..empty };
        if search.is_none() && number == 0 {
            self.keep(&list_name(folder), &serde_json::to_vec(&page).unwrap_or_default());
        }
        // The newest is fetched first, so it goes at the end.
        if search.is_none() {
            self.ahead = page.glances.iter().rev().map(|glance| (place.clone(), glance.uid)).collect();
        }
        Ok(page)
    }

    fn know(&mut self, glances: impl Iterator<Item = Glance>) {
        if self.known.len() > 5_000 {
            self.known.clear();
        }
        if let Some(place) = self.here.clone() {
            self.known.extend(glances.map(|glance| ((place.clone(), glance.uid), glance)));
        }
    }

    /// The lines for these emails, newest first. Only what can have changed is
    /// asked for again.
    fn glances(&mut self, place: &Place, which: &str, by_uid: bool) -> Result<Vec<Glance>, Trouble> {
        const WHAT: &str = "(UID FLAGS INTERNALDATE BODY.PEEK[HEADER.FIELDS (FROM TO SUBJECT DATE CONTENT-TYPE)])";
        const SHORT: &str = "(UID FLAGS)";
        let ask = |session: &mut Session, which: &str, by_uid: bool, what: &str| if by_uid { session.uid_fetch(which, what) } else { session.fetch(which, what) };
        let mut found: Vec<Glance> = Vec::new();
        let mut missing = Vec::new();
        if self.known.keys().any(|(known, _)| known == place) {
            let fetched = self.with(|session| ask(session, which, by_uid, SHORT))?;
            for fetch in fetched.iter().filter(|fetch| !fetch.flags().contains(&Flag::Deleted)) {
                let Some(uid) = fetch.uid else { continue };
                match self.known.get(&(place.clone(), uid)) {
                    Some(known) => found.push(Glance { new: !fetch.flags().contains(&Flag::Seen), answered: fetch.flags().contains(&Flag::Answered), ..known.clone() }),
                    None => missing.push(uid.to_string()),
                }
            }
        }
        let fetched = match (found.is_empty(), missing.is_empty()) {
            (false, true) => None,
            (_, false) => Some(self.with(|session| ask(session, &missing.join(","), true, WHAT))?),
            (true, true) => Some(self.with(|session| ask(session, which, by_uid, WHAT))?),
        };
        let fresh: Vec<Glance> = fetched
            .iter()
            .flat_map(|fetched| fetched.iter())
            .filter(|fetch| !fetch.flags().contains(&Flag::Deleted))
            .filter_map(|fetch| {
                let (from, to, subject, date, files) = read::top(fetch.header().unwrap_or_default());
                let arrived = fetch.internal_date().map(|date| date.timestamp());
                // A date far in the future is a trick to stay at the top.
                let date = date.filter(|date| arrived.is_none_or(|arrived| *date <= arrived + 86_400)).or(arrived);
                Some(Glance { uid: fetch.uid?, from, to, subject, date, new: !fetch.flags().contains(&Flag::Seen), answered: fetch.flags().contains(&Flag::Answered), files })
            })
            .collect();
        self.know(fresh.iter().cloned());
        found.extend(fresh);
        found.sort_by_key(|glance| std::cmp::Reverse(glance.uid));
        Ok(found)
    }

    /// Part of an email and the size of the whole, in one step.
    fn part(&mut self, uid: u32, from: u32, length: u32) -> Result<(Vec<u8>, u32), Trouble> {
        let fetched = self.with(|session| session.uid_fetch(uid.to_string(), format!("(UID RFC822.SIZE BODY.PEEK[]<{from}.{length}>)")))?;
        let fetch = fetched.iter().find(|fetch| fetch.uid == Some(uid)).ok_or(Trouble::Gone)?;
        let bytes = fetch.body().map(<[u8]>::to_vec).unwrap_or_default();
        Ok((bytes, fetch.size.unwrap_or(0)))
    }

    /// The words come first. Files can be large, so they follow.
    fn read(&mut self, place: &Place, uid: u32) -> Result<Message, Trouble> {
        let (mut bytes, size) = self.part(uid, 0, FIRST)?;
        if size > MOST {
            return Err(Trouble::Other("this email is too big to open here".into()));
        }
        if (bytes.len() as u32) < size && !bytes.is_empty() {
            if let Some(message) = read::read(&bytes).filter(|message| !message.blocks.is_empty()) {
                let message = Box::new(Message { partly: true, ..message });
                self.tell(Answer::Message { place: place.clone(), uid, message });
            }
            while (bytes.len() as u32) < size {
                let (more, _) = self.part(uid, bytes.len() as u32, CHUNK)?;
                // Some companies give a size that is a little wrong.
                if more.is_empty() {
                    break;
                }
                bytes.extend(more);
            }
        }
        if bytes.is_empty() {
            return Err(Trouble::Gone);
        }
        let message = read::read(&bytes).ok_or(Trouble::Gone)?;
        if bytes.len() < KEPT {
            self.keep(&letter_name(place, uid), &bytes);
        }
        Ok(message)
    }

    fn can(&mut self, what: &'static str) -> bool {
        if let Some(can) = self.can.get(what) {
            return *can;
        }
        let can = self.with(|session| session.capabilities()).is_ok_and(|can| can.has_str(what));
        self.can.insert(what, can);
        can
    }

    fn shift(&mut self, uid: u32, to: &str) -> Result<(), Trouble> {
        let uid_text = uid.to_string();
        if self.can("MOVE") {
            return self.with(|session| session.uid_mv(&uid_text, to));
        }
        // Copied first, so there is never a moment when it is nowhere.
        self.with(|session| session.uid_copy(&uid_text, to))?;
        self.erase(uid)
    }

    fn erase(&mut self, uid: u32) -> Result<(), Trouble> {
        self.with(|session| session.uid_store(uid.to_string(), "+FLAGS.SILENT (\\Deleted)"))?;
        // The general command would also clear emails marked by other programs.
        // Without the exact one, it stays marked, and lists leave it out.
        if self.can("UIDPLUS") {
            self.with(|session| session.uid_expunge(uid.to_string()))?;
        }
        Ok(())
    }

    /// The email with this name of its own, in the open folder.
    fn with_id(&mut self, id: &str) -> Result<Option<u32>, Trouble> {
        let id: String = id.trim_matches(['<', '>']).chars().filter(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\\')).collect();
        if id.is_empty() {
            return Ok(None);
        }
        Ok(self.with(|session| session.uid_search(format!("HEADER Message-ID \"{id}\"")))?.into_iter().max())
    }

    fn send(&mut self, draft: &Draft) {
        let result = write::pack_up(draft, &self.account).and_then(|packed| {
            let pass = self.pass()?;
            write::send(&packed, &self.account, pass.as_deref())?;
            Ok(packed)
        });
        let packed = match result {
            Ok(packed) => packed,
            Err(trouble) => return self.tell(Answer::NotSent(trouble)),
        };
        self.tell(Answer::Sent);
        if let Some((place, uid)) = &draft.place {
            if self.open(place).is_ok() {
                let _ = self.with(|session| session.uid_store(uid.to_string(), "+FLAGS.SILENT (\\Answered)"));
            }
        }
        if self.account.keeps_sent() {
            return;
        }
        // Some companies keep a copy by themselves, a moment later. Another is
        // added only when they have not.
        std::thread::sleep(Duration::from_secs(2));
        if self.folders.is_empty() {
            self.folders = self.find_folders().unwrap_or_default();
        }
        let Some(sent) = self.folders.iter().find(|folder| folder.kind == Folder::Sent).map(|folder| folder.name.clone()) else { return };
        if self.select(&sent).is_ok() && matches!(self.with_id(&packed.id), Ok(None)) {
            let _ = self.with(|session| session.append(&sent, &packed.letter.formatted()).flag(Flag::Seen).finish());
        }
    }
}

fn sign_in_to(account: &Account, pass: Option<&str>, plug: &mut Option<TcpStream>) -> Result<Session, Trouble> {
    let host = account.incoming.host.clone();
    let away = || Trouble::Offline(host.clone());
    let line = door::open(&account.incoming, false)?;
    *plug = line.plug().ok();
    let mut client = imap::Client::new(line);
    // When the connection was upgraded, the greeting has already been read.
    if account.incoming.safety == crate::Safety::Always {
        client.read_greeting().map_err(|_| away())?;
    }
    let user = &account.incoming.user;
    let result = match (&account.secret, pass) {
        (Secret::Password(password), _) => client.login(user, password),
        (Secret::Token { .. }, pass) => {
            let text = format!("user={user}\x01auth=Bearer {}\x01\x01", pass.unwrap_or_default());
            client.authenticate("XOAUTH2", &Bearer { text, said: false.into() })
        }
    };
    result.inspect_err(|(error, _)| log::fault("signing in to email", error)).map_err(|(error, _)| match (error, &account.secret) {
        (error, _) if is_lost(&error) => away(),
        (_, Secret::Token { company, .. }) => Trouble::SignInAgain(*company),
        _ => Trouble::Refused,
    })
}

/// Signs in both ways, for reading and for sending, before an account is kept.
/// The account that comes back may have been put right.
pub fn check(mut account: Account, apps: &Apps) -> Result<Account, Trouble> {
    let mut word = None;
    if let Secret::Token { company, refresh } = &account.secret {
        let pass = sign_in::pass(*company, refresh, apps)?;
        if let Some(refresh) = pass.refresh {
            account.secret = Secret::Token { company: *company, refresh };
        }
        word = Some(pass.word);
    }
    let mut session = match sign_in_to(&account, word.as_deref(), &mut None) {
        // Some companies want only the name, and some the whole address.
        Err(Trouble::Refused) if account.incoming.user != account.address => {
            account.incoming.user = account.address.clone();
            sign_in_to(&account, word.as_deref(), &mut None)?
        }
        result => result?,
    };
    let _ = session.logout();
    write::may_send(&account, word.as_deref())?;
    Ok(account)
}

/// How many new emails there are, for the Home screen, and a new token if one
/// was given. Nothing in them is read.
pub fn count_new(account: &Account, apps: &Apps) -> Result<(u32, Option<String>), Trouble> {
    let (word, new) = match &account.secret {
        Secret::Token { company, refresh } => {
            let pass = sign_in::pass(*company, refresh, apps)?;
            (Some(pass.word), pass.refresh)
        }
        Secret::Password(_) => (None, None),
    };
    let mut session = sign_in_to(account, word.as_deref(), &mut None)?;
    let inbox = session.status("INBOX", "(UNSEEN)").map_err(|error| trouble(error, account));
    let _ = session.logout();
    Ok((inbox?.unseen.unwrap_or(0), new))
}
