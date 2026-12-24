//! What the screen and the web browser say to each other. The browser is a
//! separate program, so a fault in a web page can never take the desktop down.
//! Each message is one line of JSON over a private pipe.

use serde::{Deserialize, Serialize};

pub type Tab = u32;

/// Tabs opened by the user have odd numbers, and tabs opened by a page even ones,
/// so the two sides never choose the same number.
pub const FIRST_TAB: Tab = 1;
pub const FIRST_PAGE_TAB: Tab = 2;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Command {
    /// `accepted` means the user has seen the warning about this address.
    Open { tab: Tab, address: String, accepted: bool },
    /// Puts the page over this part of the screen, in real pixels.
    Show { tab: Tab, x: i32, y: i32, width: i32, height: i32, zoom: f64 },
    Hide,
    Close { tab: Tab },
    Back { tab: Tab },
    Forward { tab: Tab },
    Reload { tab: Tab },
    Print { tab: Tab },
    Fill { tab: Tab, host: String, user: String, password: String },
    ReadText { tab: Tab },
    TakePicture { tab: Tab },
    /// How to answer the cookie questions that websites ask, from now on.
    Cookies(Cookies),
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
    /// The page has a place to type a password, or no longer does.
    PasswordBox { tab: Tab, there: bool },
    SignedIn { tab: Tab, login: Login },
    /// The page was not opened. `can_accept` is false when it must not be.
    Stopped { tab: Tab, address: String, why: String, can_accept: bool },
    Warning { tab: Tab, why: String },
    Text { tab: Tab, text: String },
    /// A JPEG in base64, or nothing if it could not be taken.
    Picture { tab: Tab, jpeg: Option<String> },
    Saved { name: String },
    NotSaved { name: String },
    Focus(bool),
    /// This page is asking about cookies, and nothing has been pressed.
    CookieQuestion { tab: Tab, question: CookieQuestion },
    Copied(String),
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
