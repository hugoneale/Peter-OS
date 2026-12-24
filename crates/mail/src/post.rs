//! One mailbox, looked after on its own thread so that the screen never waits.

use crate::{
    account::{Account, Apps, Secret, Trouble, said},
    door::{self, Line},
    read::{self, Message, Person},
    sign_in,
    write::{self, Draft},
};
use imap::types::Flag;
use serde::{Deserialize, Serialize};
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};

pub const PAGE: u32 = 20;
/// Larger than any company allows, so nothing real is refused.
const MOST: u32 = 60_000_000;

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
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Place {
    pub folder: String,
    pub stamp: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Folders {
    pub kind: Folder,
    /// The company's own name for it, used to open it.
    pub name: String,
    pub label: String,
}

/// One line in a list of emails.
#[derive(Clone, PartialEq, Eq, Debug)]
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

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Page {
    pub place: Place,
    pub search: Option<String>,
    /// From 0, newest first.
    pub number: u32,
    pub pages: u32,
    pub total: u32,
    pub glances: Vec<Glance>,
}

pub enum Ask {
    Folders,
    List { folder: String, page: u32, search: Option<String> },
    Read { place: Place, uid: u32 },
    Mark { place: Place, uid: u32, new: bool },
    Move { place: Place, uid: u32, to: String },
    /// Finds an email that was moved and brings it back.
    PutBack { from: String, to: String, id: String },
    Erase { place: Place, uid: u32 },
    Make(String),
    Send(Box<Draft>),
}

pub enum Answer {
    Folders(Vec<Folders>),
    List(Page),
    Message { place: Place, uid: u32, message: Box<Message> },
    /// Something in this folder has changed, so its list is out of date.
    Changed,
    Sent,
    /// How many new emails are in the inbox.
    New(u32),
    /// A new token to keep instead of the old one.
    Token(String),
    NotSent(Trouble),
    Trouble(Trouble),
}

/// The way to talk to one mailbox. Dropping it signs out.
pub struct Post {
    ask: Sender<Ask>,
    answers: Receiver<Answer>,
}

impl Post {
    pub fn open(account: Account, apps: Apps, wake: impl Fn() + Send + 'static) -> Self {
        let (ask, asked) = channel();
        let (send, answers) = channel();
        std::thread::spawn(move || {
            let mut office = Office { account, apps, session: None, here: None, pass: None, folders: Vec::new(), answers: send, wake: Box::new(wake), seen: None };
            office.work(&asked);
        });
        Self { ask, answers }
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.ask.send(ask);
    }

    pub fn answer(&self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}

type Session = imap::Session<Line>;

struct Office {
    account: Account,
    apps: Apps,
    session: Option<Session>,
    /// The folder that is open now.
    here: Option<Place>,
    pass: Option<(String, Instant)>,
    folders: Vec<Folders>,
    answers: Sender<Answer>,
    wake: Box<dyn Fn() + Send>,
    /// How the inbox was when it was last counted.
    seen: Option<(u32, u32)>,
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
    match error {
        imap::Error::No(no) => Trouble::Other(said(&no.information)),
        imap::Error::Bad(bad) => Trouble::Other(said(&bad.information)),
        error if is_lost(&error) => Trouble::Offline(account.incoming.host.clone()),
        _ => Trouble::Other(String::new()),
    }
}

impl Office {
    fn work(&mut self, asked: &Receiver<Ask>) {
        loop {
            match asked.recv_timeout(Duration::from_secs(60)) {
                Ok(ask) => self.answer(ask),
                Err(RecvTimeoutError::Timeout) => self.count(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if let Some(mut session) = self.session.take() {
            let _ = session.logout();
        }
    }

    fn tell(&self, answer: Answer) {
        let _ = self.answers.send(answer);
        (self.wake)();
    }

    /// Nothing is said when this fails, because the user did not ask for it.
    fn count(&mut self) {
        if self.session.is_none() {
            return;
        }
        match self.session().and_then(|session| Ok(session.status("INBOX", "(MESSAGES UNSEEN)"))) {
            Ok(Ok(inbox)) => {
                let now = (inbox.exists, inbox.unseen.unwrap_or(0));
                if self.seen.replace(now) != Some(now) {
                    self.tell(Answer::New(now.1));
                }
            }
            _ => self.session = None,
        }
    }

    fn answer(&mut self, ask: Ask) {
        if let Ask::Send(draft) = ask {
            return self.send(&draft);
        }
        let mut result = self.do_it(&ask);
        // A connection left alone for a while may have been closed.
        if let Err(Trouble::Offline(_)) = result {
            self.session = None;
            self.here = None;
            result = self.do_it(&ask);
        }
        match result {
            Ok(answer) => {
                let list = matches!(answer, Answer::List(_) | Answer::Changed | Answer::Message { .. });
                self.tell(answer);
                if list {
                    self.count();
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
            self.session = Some(sign_in_to(&self.account, pass.as_deref())?);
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
                Ok(Answer::Folders(self.folders.clone()))
            }
            Ask::List { folder, page, search } => self.list(folder, *page, search.as_deref()).map(Answer::List),
            Ask::Read { place, uid } => {
                self.open(place)?;
                let message = self.read(*uid)?;
                // Marked as read on a best effort: some folders can't be changed.
                let _ = self.with(|session| session.uid_store(uid.to_string(), "+FLAGS.SILENT (\\Seen)"));
                Ok(Answer::Message { place: place.clone(), uid: *uid, message: Box::new(message) })
            }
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
            Ask::Send(_) => Err(Trouble::Gone),
        }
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
            if marked("\\\\all") || marked("(all") || marks.iter().any(|mark| mark == "all") || marked("flagged") || marked("important") {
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
        const WHAT: &str = "(UID FLAGS INTERNALDATE BODY.PEEK[HEADER.FIELDS (FROM TO SUBJECT DATE CONTENT-TYPE)])";
        let (place, exists) = self.select(folder)?;
        let empty = Page { place: place.clone(), search: search.map(str::to_owned), ..Page::default() };
        let (total, number, fetched) = match search {
            None => {
                if exists == 0 {
                    return Ok(Page { pages: 1, ..empty });
                }
                let number = page.min((exists - 1) / PAGE);
                let last = exists - number * PAGE;
                let first = last.saturating_sub(PAGE - 1).max(1);
                (exists, number, self.with(|session| session.fetch(format!("{first}:{last}"), WHAT))?)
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
                (total, number, self.with(|session| session.uid_fetch(wanted.join(","), WHAT))?)
            }
        };
        let mut glances: Vec<Glance> = fetched
            .iter()
            .filter(|fetch| !fetch.flags().contains(&Flag::Deleted))
            .filter_map(|fetch| {
                let (from, to, subject, date, files) = read::top(fetch.header().unwrap_or_default());
                let arrived = fetch.internal_date().map(|date| date.timestamp());
                // A date far in the future is a trick to stay at the top.
                let date = date.filter(|date| arrived.is_none_or(|arrived| *date <= arrived + 86_400)).or(arrived);
                Some(Glance { uid: fetch.uid?, from, to, subject, date, new: !fetch.flags().contains(&Flag::Seen), answered: fetch.flags().contains(&Flag::Answered), files })
            })
            .collect();
        glances.sort_by_key(|glance| std::cmp::Reverse(glance.uid));
        Ok(Page { number, pages: total.div_ceil(PAGE).max(1), total, glances, ..empty })
    }

    fn read(&mut self, uid: u32) -> Result<Message, Trouble> {
        let about = self.with(|session| session.uid_fetch(uid.to_string(), "(UID RFC822.SIZE)"))?;
        let size = about.iter().find(|fetch| fetch.uid == Some(uid)).ok_or(Trouble::Gone)?.size.unwrap_or(0);
        if size > MOST {
            return Err(Trouble::Other("this email is too big to open here".into()));
        }
        let whole = self.with(|session| session.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])"))?;
        let bytes = whole.iter().find(|fetch| fetch.uid == Some(uid)).and_then(|fetch| fetch.body()).ok_or(Trouble::Gone)?;
        read::read(bytes).ok_or(Trouble::Gone)
    }

    fn can(&mut self, what: &str) -> bool {
        self.with(|session| session.capabilities()).is_ok_and(|can| can.has_str(what))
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

fn sign_in_to(account: &Account, pass: Option<&str>) -> Result<Session, Trouble> {
    let host = account.incoming.host.clone();
    let away = || Trouble::Offline(host.clone());
    let mut client = imap::Client::new(door::open(&account.incoming, false)?);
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
    result.map_err(|(error, _)| match (error, &account.secret) {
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
    let mut session = match sign_in_to(&account, word.as_deref()) {
        // Some companies want only the name, and some the whole address.
        Err(Trouble::Refused) if account.incoming.user != account.address => {
            account.incoming.user = account.address.clone();
            sign_in_to(&account, word.as_deref())?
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
    let mut session = sign_in_to(account, word.as_deref())?;
    let inbox = session.status("INBOX", "(UNSEEN)").map_err(|error| trouble(error, account));
    let _ = session.logout();
    Ok((inbox?.unseen.unwrap_or(0), new))
}
