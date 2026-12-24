use serde::{Deserialize, Serialize};
use std::path::Path;

/// How the connection is made private. There is no choice without it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Safety {
    /// Private from the first word.
    Always,
    /// Begins openly, and is made private before anything is said.
    Upgraded,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub safety: Safety,
    pub user: String,
}

/// The companies that want people to sign in on their own page.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Company {
    Google,
    Microsoft,
}

impl Company {
    pub fn name(self) -> &'static str {
        match self {
            Company::Google => "Google",
            Company::Microsoft => "Microsoft",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub enum Secret {
    Password(String),
    /// Lets this program ask for a pass that lasts an hour.
    Token { company: Company, refresh: String },
}

/// Never shows what it holds, even in a fault report.
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(secret)")
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Account {
    /// What the user calls it, such as "BT".
    pub label: String,
    pub address: String,
    /// The name that people they write to will see.
    pub name: String,
    #[serde(default)]
    pub ending: String,
    pub incoming: Server,
    pub outgoing: Server,
    pub secret: Secret,
}

impl Account {
    /// Gmail keeps its own copy of everything that is sent.
    pub(crate) fn keeps_sent(&self) -> bool {
        self.incoming.host == "imap.gmail.com"
    }
}

/// What Google and Microsoft call this program. Neither is a secret in a program
/// that runs on the user's own computer: the user's own sign-in is what matters.
/// They are given when the program is built, or in a file only the owner of the
/// computer can change.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Apps {
    pub google_id: String,
    pub google_secret: String,
    pub microsoft_id: String,
}

impl Apps {
    pub fn load() -> Self {
        let folder = if cfg!(windows) { r"C:\ProgramData\Companion Desktop" } else { "/etc/companion-desktop" };
        let file = std::fs::read(Path::new(folder).join("email-sign-in.json")).ok();
        let mut apps: Self = file.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let built = |own: &mut String, value: Option<&str>| {
            if own.trim().is_empty() {
                *own = value.unwrap_or_default().to_owned();
            }
        };
        built(&mut apps.google_id, option_env!("COMPANION_GOOGLE_ID"));
        built(&mut apps.google_secret, option_env!("COMPANION_GOOGLE_SECRET"));
        built(&mut apps.microsoft_id, option_env!("COMPANION_MICROSOFT_ID"));
        apps
    }

    pub fn knows(&self, company: Company) -> bool {
        !match company {
            Company::Google => &self.google_id,
            Company::Microsoft => &self.microsoft_id,
        }
        .trim()
        .is_empty()
    }
}

/// What went wrong, for the user. The server's own words are never shown as if
/// they were ours.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// Nothing answered.
    Offline(String),
    /// Something answered, but it could not prove who it was.
    NotPrivate(String),
    Refused,
    SignInAgain(Company),
    /// The email or folder is no longer there.
    Gone,
    TooBig,
    /// The company would not send it, with their reason.
    NotSent(String),
    Address(String),
    Other(String),
}

impl Trouble {
    pub fn words(&self) -> String {
        match self {
            Trouble::Offline(host) => format!("I could not reach {host}. Please check that the internet is working, then try again."),
            Trouble::NotPrivate(host) => format!("I could not make a private connection to {host}, so I stopped before sending your password."),
            Trouble::Refused => "The email company did not accept that password. Please check it and try again.".into(),
            Trouble::SignInAgain(company) => format!("{} needs you to sign in again.", company.name()),
            Trouble::Gone => "That email is not there any more. It may have been moved or deleted somewhere else.".into(),
            Trouble::TooBig => "That is too big to send by email. Please choose fewer or smaller files.".into(),
            Trouble::NotSent(why) if why.is_empty() => "Your email was not sent. I have kept it, so you can try again.".into(),
            Trouble::NotSent(why) => format!("Your email was not sent. The email company said: “{why}”. I have kept it, so you can try again."),
            Trouble::Address(address) => format!("“{address}” does not look like an email address. Please check it."),
            Trouble::Other(why) if why.is_empty() => "The email company could not do that just now. Please try again.".into(),
            Trouble::Other(why) => format!("The email company could not do that. They said: “{why}”."),
        }
    }
}

/// The server's words, made short and safe to show.
pub(crate) fn said(text: &str) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = clean.chars().take(160).collect();
    if short.len() < clean.len() {
        short.push('…');
    }
    short
}
