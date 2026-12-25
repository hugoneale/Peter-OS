//! What the screen and the web browser say to each other. The browser is a
//! separate program, so a fault in a web page can never take the desktop down.
//! Each message is one line of JSON over a private pipe.

use crate::details::{Ask, Form};
use serde::{Deserialize, Serialize};

pub type Tab = u32;

/// Tabs opened by the user have odd numbers, and tabs opened by a page even ones,
/// so the two sides never choose the same number.
pub const FIRST_TAB: Tab = 1;
pub const FIRST_PAGE_TAB: Tab = 2;

/// One thing on a web page that can be read out or used.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Part {
    /// Its name in `Command::Reach` and `Command::Use`.
    pub id: u32,
    pub kind: PartKind,
    pub text: String,
    /// What is typed in it, or whether it is ticked. Never a password.
    #[serde(default)]
    pub value: String,
    /// Its words are also part of the writing just before it.
    #[serde(default)]
    pub inside: bool,
    /// Left, top, right and bottom, where 1 is the size of the page's window.
    pub at: [f32; 4],
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartKind {
    /// 1 is the title of the page.
    Heading(u8),
    Words,
    Link,
    Button,
    Tick,
    Box,
    /// A box for a password. What is in it is never told.
    Secret,
    List,
    Picture,
}

/// How the colours of web pages are changed for somebody who needs it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PageColours {
    #[default]
    AsMade,
    Stronger,
    /// Light writing on dark. Pictures stay as they are.
    Dark,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Command {
    /// `accepted` means the user has seen the warning about this address.
    Open { tab: Tab, address: String, accepted: bool },
    /// Draws this page, at this size in real pixels, into the shared file.
    Show { tab: Tab, width: u32, height: u32, zoom: f64 },
    Hide,
    /// The last picture has been taken, so the next may be drawn.
    Taken,
    Mouse { x: f64, y: f64, what: Mouse },
    Key(Key),
    Type(String),
    /// Copy, Cut, Paste or SelectAll.
    Edit(String),
    /// Whether the keyboard is being used in the page.
    Focus(bool),
    /// The choice made from the list of a page, if any.
    Pick(Option<u32>),
    /// The files to give to a page that asked for some. Empty means none.
    GiveFiles(Vec<std::path::PathBuf>),
    /// The answer to a question a page asked in a box of its own.
    Reply { yes: bool, text: String },
    /// Saves the page as it would be printed.
    SavePdf { tab: Tab, path: std::path::PathBuf },
    Close { tab: Tab },
    Back { tab: Tab },
    Forward { tab: Tab },
    Reload { tab: Tab },
    Fill { tab: Tab, host: String, user: String, password: String },
    /// Puts these answers in the form on this page, and a new password if there is
    /// one. It is never sent off: the user does that.
    FillForm { tab: Tab, host: String, answers: Vec<(Ask, String)>, password: Option<String> },
    ReadText { tab: Tab },
    /// Which page's parts are wanted, for a screen reader or for reading aloud.
    Watch(Option<Tab>),
    /// Moves the page so that this part of it can be seen.
    Reach { tab: Tab, part: u32 },
    /// Presses this part, or puts the keyboard in it.
    Use { tab: Tab, part: u32 },
    /// Puts this in a box that was pressed, and then presses Enter if asked to.
    Put { tab: Tab, part: u32, text: String, enter: bool },
    /// The colours of pages, and the smallest writing allowed on them.
    Looks { colours: PageColours, smallest: u32 },
    TakePicture { tab: Tab },
    /// How to answer the cookie questions that websites ask, from now on.
    Cookies(Cookies),
    /// Websites whose robot checks may keep cookies. Every other website inside a
    /// page still may not.
    AllowChecks(Vec<String>),
    /// Presses the button of the cookie question on this page.
    AnswerCookies { tab: Tab, yes: bool },
    /// While on, tells the screen about text the user copies.
    WatchCopying(bool),
    ClearCopied,
    ForgetEverything,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Event {
    NewTab { tab: Tab },
    Closed { tab: Tab },
    Changed { tab: Tab, address: String, title: String, loading: bool, back: bool, forward: bool },
    /// A box for one line has been pressed. Never one for a password.
    Typing { tab: Tab, place: PageBox },
    /// The page has a place to type a password, or no longer does.
    PasswordBox { tab: Tab, there: bool },
    /// The page has a form for the user's own details, or no longer does.
    Form { tab: Tab, form: Option<Form> },
    /// How many boxes were filled in, and whether the new password went in.
    Filled { tab: Tab, boxes: u32, password: bool },
    SignedIn { tab: Tab, login: Login },
    /// The page was not opened. `can_accept` is false when it must not be.
    Stopped { tab: Tab, address: String, why: String, can_accept: bool },
    Warning { tab: Tab, why: String },
    Text { tab: Tab, text: String },
    /// A JPEG in base64, or nothing if it could not be taken.
    Picture { tab: Tab, jpeg: Option<String> },
    Saved { name: String },
    NotSaved { name: String },
    /// These rows of the picture of the page have changed in the shared file.
    /// `whole` means that the picture before is no use any more. `place` says
    /// which of the pictures in the file it is, counted from 0.
    Frame { tab: Tab, top: u32, bottom: u32, width: u32, height: u32, whole: bool, place: u32 },
    /// What is on the page, in the order it is read. Only while it is watched.
    Outline { tab: Tab, parts: Vec<Part> },
    Cursor(Cursor),
    /// A list to choose from, below this place on the page.
    List { items: Vec<Choice> },
    /// The page would like some files, such as for an attachment.
    WantsFiles { many: bool },
    Question { kind: Question, text: String, start: String },
    PdfSaved { tab: Tab, path: std::path::PathBuf, ok: bool },
    /// A button on the page asked to print it.
    WantsPrint { tab: Tab },
    /// This page is asking about cookies, and nothing has been pressed.
    CookieQuestion { tab: Tab, question: CookieQuestion },
    /// The page is asking whether the user is a robot, or no longer is.
    RobotCheck { tab: Tab, check: Option<RobotCheck> },
    Copied(String),
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RobotCheck {
    /// By another website inside the page, which may need cookies to remember it.
    Inside,
    /// By the website itself, which can keep cookies already.
    Own,
}

/// A box for one line on a website.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct PageBox {
    pub id: u32,
    pub label: String,
    pub text: String,
    /// What it held before it was pressed.
    #[serde(default)]
    pub before: String,
    /// Enter does something here, such as looking for the words.
    pub search: bool,
    /// Whether ordinary words belong in it, and not a card number or a code.
    pub words: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Mouse {
    Move,
    Press,
    Release,
    Leave,
    /// In clicks of a mouse wheel.
    Wheel { right: f64, down: f64 },
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Key {
    /// The name that the X Window System uses, such as "Left".
    pub name: String,
    pub down: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Choice {
    pub name: String,
    /// Some lines are only titles, or can't be chosen now.
    pub on: bool,
    pub chosen: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Question {
    Tell,
    YesOrNo,
    Type,
    /// The page has something that is not saved.
    Leave,
}

/// What to say when a website asks about cookies.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cookies {
    /// Nobody has chosen yet, so Companion asks the first time.
    #[default]
    NotChosen,
    Essential,
    Accept,
    AskEachTime,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum CookieQuestion {
    /// Both answers can be given.
    YesOrNo,
    /// The website gives no way to say no.
    OnlyYes,
    /// Pressing its buttons did not work.
    Stuck,
    Gone,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Login {
    pub host: String,
    pub user: String,
    pub password: String,
}

/// Never writes the password, even into a fault report.
impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Login for {}", self.host)
    }
}

/// Saved passwords. Kept only in the vault.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Logins(pub Vec<Login>);

impl Logins {
    /// Exact match only. A lookalike address never gets a password.
    pub fn for_host<'a>(&'a self, host: &str) -> impl Iterator<Item = &'a Login> {
        let host = host.to_owned();
        self.0.iter().filter(move |login| login.host == host)
    }

    pub fn keep(&mut self, login: Login) {
        self.0.retain(|old| old.host != login.host || old.user != login.user);
        self.0.push(login);
        self.0.sort_by(|a, b| (&a.host, &a.user).cmp(&(&b.host, &b.user)));
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Favourite {
    pub name: String,
    pub address: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Favourites(pub Vec<Favourite>);

impl Default for Favourites {
    fn default() -> Self {
        let start = [
            ("BBC News", "https://www.bbc.co.uk/news"),
            ("BBC Weather", "https://www.bbc.co.uk/weather"),
            ("NHS", "https://www.nhs.uk/"),
            ("GOV.UK", "https://www.gov.uk/"),
            ("Age UK", "https://www.ageuk.org.uk/"),
            ("BBC iPlayer", "https://www.bbc.co.uk/iplayer"),
        ];
        Self(start.map(|(name, address)| Favourite { name: name.into(), address: address.into() }).into())
    }
}

impl Favourites {
    pub fn has(&self, address: &str) -> bool {
        self.0.iter().any(|f| same(&f.address, address))
    }

    pub fn add(&mut self, title: &str, address: &str) {
        if self.has(address) {
            return;
        }
        let title = title.split([" | ", " - ", " – "].map(str::to_owned).iter().find(|mark| title.contains(mark.as_str())).map_or("\n", |m| m)).next();
        let name: String = title.unwrap_or_default().trim().chars().take(40).collect();
        let name = if name.is_empty() { host(address).unwrap_or(address).trim_start_matches("www.").to_owned() } else { name };
        self.0.push(Favourite { name, address: address.to_owned() });
    }

    pub fn remove(&mut self, address: &str) {
        self.0.retain(|f| !same(&f.address, address));
    }
}

fn same(a: &str, b: &str) -> bool {
    let tidy = |text: &str| text.trim_end_matches('/').to_owned();
    tidy(a) == tidy(b)
}

/// The site an address belongs to, such as "www.bbc.co.uk".
pub fn host(address: &str) -> Option<&str> {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favourites_are_kept_once_with_a_short_name() {
        let mut list = Favourites(vec![]);
        list.add("Garden plants - Royal Horticultural Society", "https://rhs.org.uk/plants");
        list.add("Again", "https://rhs.org.uk/plants/");
        list.add("", "https://www.example.com/a");
        assert_eq!(list.0.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Garden plants", "example.com"]);
        list.remove("https://rhs.org.uk/plants/");
        assert_eq!(list.0.len(), 1);
    }

    #[test]
    fn passwords_belong_to_one_exact_site_and_are_never_printed() {
        let login = |host: &str, password: &str| Login { host: host.into(), user: "jo".into(), password: password.into() };
        let mut logins = Logins::default();
        logins.keep(login("bank.co.uk", "old"));
        logins.keep(login("bank.co.uk", "new"));
        assert_eq!(logins.for_host("bank.co.uk").map(|l| l.password.as_str()).collect::<Vec<_>>(), ["new"]);
        assert_eq!(logins.for_host("bank.co.uk.evil.com").count() + logins.for_host("www.bank.co.uk").count(), 0);
        assert!(!format!("{logins:?}").contains("new"));
        assert_eq!(host("https://bank.co.uk@evil.com/x"), Some("evil.com"));
    }
}
