use companion_core::log;
use crate::{
    account::{Account, Safety, Secret, Trouble, said},
    post::Place,
    providers::domain,
    read::{Message, Person, people},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use lettre::{
    SmtpTransport, Transport,
    message::{Attachment as Part, Mailbox, MultiPart, SinglePart, header::ContentType},
    transport::smtp::{
        authentication::{Credentials, Mechanism},
        client::{Tls, TlsParameters},
        extension::ClientId,
    },
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{path::PathBuf, time::Duration};

/// Most companies refuse anything larger than about 25 MB once it is packed,
/// and packing adds a third.
const MOST: u64 = 18_000_000;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub enum Attachment {
    /// A file on this computer, read when the email is sent.
    Here(PathBuf),
    /// A file that came with an email being passed on.
    Inside {
        name: String,
        kind: String,
        #[serde(serialize_with = "pack", deserialize_with = "unpack")]
        bytes: Vec<u8>,
    },
}

fn pack<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&STANDARD.encode(bytes))
}

fn unpack<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
    STANDARD.decode(String::deserialize(from)?).map_err(serde::de::Error::custom)
}

impl Attachment {
    pub fn name(&self) -> String {
        match self {
            Attachment::Here(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Attachment::Inside { name, .. } => name.clone(),
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Attachment::Here(path) => std::fs::metadata(path).map_or(0, |about| about.len()),
            Attachment::Inside { bytes, .. } => bytes.len() as u64,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Draft {
    /// The address it is sent from.
    pub from: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    /// What the user has written.
    pub body: String,
    /// The email being answered or passed on, which goes underneath.
    pub quoted: String,
    pub files: Vec<Attachment>,
    /// The email this one answers.
    pub answers: Option<String>,
    pub references: Vec<String>,
    /// Where that email is, so it can be marked as answered.
    pub place: Option<(Place, u32)>,
}

fn quoted(message: &Message, start: &str) -> String {
    let lines: String = message.text().lines().map(|line| format!("> {line}\n")).collect();
    format!("{start}\n{lines}")
}

fn when(message: &Message) -> String {
    let date = message.date.and_then(|at| chrono::DateTime::from_timestamp(at, 0));
    date.map(|date| date.with_timezone(&chrono::Local).format("on %-d %B %Y at %-I:%M %p").to_string()).unwrap_or_default()
}

fn prefixed(start: &str, subject: &str) -> String {
    if subject.to_lowercase().starts_with(&start.to_lowercase()) { subject.into() } else { format!("{start} {subject}") }
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        [&self.to, &self.cc, &self.bcc, &self.subject].iter().all(|text| text.trim().is_empty()) && self.files.is_empty() && self.body.trim().is_empty()
    }

    pub fn reply(message: &Message, account: &Account, everyone: bool) -> Self {
        let own = |person: &Person| person.address.eq_ignore_ascii_case(&account.address);
        let main = message.reply_to.clone().unwrap_or_else(|| message.from.clone());
        // An answer to something the user sent goes to the same people again.
        let mut to: Vec<Person> = if own(&main) { message.to.clone() } else { vec![main] };
        let mut cc = Vec::new();
        if everyone {
            to.extend(message.to.iter().filter(|person| !own(person)).cloned());
            cc.extend(message.cc.iter().filter(|person| !own(person)).cloned());
        }
        let list = |people: Vec<Person>| {
            let mut seen = std::collections::HashSet::new();
            people.iter().filter(|person| seen.insert(person.address.to_lowercase())).map(Person::typed).collect::<Vec<_>>().join(", ")
        };
        let mut references = message.references.clone();
        references.push(message.id.clone());
        references.retain(|id| !id.is_empty());
        let start = format!("{} wrote {}:", message.from.shown(), when(message));
        Self {
            from: account.address.clone(),
            to: list(to),
            cc: list(cc),
            subject: prefixed("Re:", &message.subject),
            body: signed(account),
            quoted: quoted(message, &start),
            answers: (!message.id.is_empty()).then(|| message.id.clone()),
            references: references.split_off(references.len().saturating_sub(20)),
            ..Self::default()
        }
    }

    pub fn pass_on(message: &Message, account: &Account) -> Self {
        let start = format!("Passed on from {} ({}), sent {}:\nSubject: {}\n", message.from.shown(), message.from.address, when(message), message.subject);
        let inside = |file: &crate::File| Attachment::Inside { name: file.name.clone(), kind: file.kind.clone(), bytes: file.bytes.clone() };
        Self {
            from: account.address.clone(),
            subject: prefixed("Fwd:", &message.subject),
            body: signed(account),
            quoted: quoted(message, &start),
            files: message.files.iter().map(inside).collect(),
            ..Self::default()
        }
    }

    pub fn new(account: &Account) -> Self {
        Self { from: account.address.clone(), body: signed(account), ..Self::default() }
    }

    /// Everybody it goes to, or the first address that is wrong.
    pub fn everybody(&self) -> Result<Vec<Person>, Trouble> {
        let mut all = Vec::new();
        for typed in [&self.to, &self.cc, &self.bcc] {
            all.extend(people(typed).map_err(Trouble::Address)?);
        }
        Ok(all)
    }
}

fn signed(account: &Account) -> String {
    if account.ending.trim().is_empty() { String::new() } else { format!("\n\n{}", account.ending.trim_end()) }
}

fn random() -> String {
    companion_ai::login::secret().unwrap_or_default()
}

pub(crate) struct Packed {
    pub letter: lettre::Message,
    pub id: String,
}

pub(crate) fn pack_up(draft: &Draft, account: &Account) -> Result<Packed, Trouble> {
    let mailbox = |person: &Person| -> Result<Mailbox, Trouble> {
        let wrong = || Trouble::Address(person.address.clone());
        let name = (!person.name.is_empty()).then(|| person.name.clone());
        Ok(Mailbox::new(name, person.address.parse().map_err(|_| wrong())?))
    };
    let own = Person { name: account.name.trim().into(), address: account.address.clone() };
    let id = format!("<{}@{}>", random(), domain(&account.address).unwrap_or("localhost"));
    let mut letter = lettre::Message::builder().from(mailbox(&own)?).subject(draft.subject.trim()).message_id(Some(id.clone()));
    let wrap = |id: &str| if id.starts_with('<') { id.to_owned() } else { format!("<{id}>") };
    if let Some(answers) = &draft.answers {
        letter = letter.in_reply_to(wrap(answers));
        letter = letter.references(draft.references.iter().map(|id| wrap(id)).collect::<Vec<_>>().join(" "));
    }
    for person in people(&draft.to).map_err(Trouble::Address)? {
        letter = letter.to(mailbox(&person)?);
    }
    for person in people(&draft.cc).map_err(Trouble::Address)? {
        letter = letter.cc(mailbox(&person)?);
    }
    for person in people(&draft.bcc).map_err(Trouble::Address)? {
        letter = letter.bcc(mailbox(&person)?);
    }
    let mut words = draft.body.trim_end().to_owned() + "\n";
    if !draft.quoted.is_empty() {
        words += &format!("\n{}", draft.quoted);
    }
    let words = SinglePart::plain(words);
    if draft.files.iter().map(Attachment::size).sum::<u64>() > MOST {
        return Err(Trouble::TooBig);
    }
    let other = |error: lettre::error::Error| Trouble::NotSent(said(&error.to_string()));
    let letter = if draft.files.is_empty() {
        letter.singlepart(words)
    } else {
        let mut all = MultiPart::mixed().singlepart(words);
        for file in &draft.files {
            let missing = || Trouble::NotSent(format!("I can't find “{}”", file.name()));
            let (bytes, kind) = match file {
                Attachment::Here(path) => (std::fs::read(path).map_err(|_| missing())?, kind_from(&file.name())),
                Attachment::Inside { bytes, kind, .. } => (bytes.clone(), kind.as_str()),
            };
            let kind = ContentType::parse(kind).or_else(|_| ContentType::parse("application/octet-stream")).map_err(|_| missing())?;
            all = all.singlepart(Part::new(file.name()).body(bytes, kind));
        }
        letter.multipart(all)
    };
    Ok(Packed { letter: letter.map_err(other)?, id })
}

fn kind_from(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default().to_lowercase().as_str() {
        "pdf" => "application/pdf",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "mp4" => "video/mp4",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn door(account: &Account, pass: Option<&str>) -> Result<SmtpTransport, Trouble> {
    let server = &account.outgoing;
    let private = TlsParameters::builder(server.host.clone()).build_rustls().map_err(|_| Trouble::NotPrivate(server.host.clone()))?;
    let tls = if server.safety == Safety::Always { Tls::Wrapper(private) } else { Tls::Required(private) };
    let (word, ways) = match (&account.secret, pass) {
        (Secret::Password(password), _) => (password.as_str(), vec![Mechanism::Plain, Mechanism::Login]),
        (Secret::Token { .. }, pass) => (pass.unwrap_or_default(), vec![Mechanism::Xoauth2]),
    };
    Ok(SmtpTransport::builder_dangerous(&server.host)
        .port(server.port)
        .tls(tls)
        // The name of the user's computer is nobody's business.
        .hello_name(ClientId::Domain("localhost".into()))
        .credentials(Credentials::new(server.user.clone(), word.to_owned()))
        .authentication(ways)
        .timeout(Some(Duration::from_secs(60)))
        .build())
}

fn trouble(error: &lettre::transport::smtp::Error, account: &Account) -> Trouble {
    if let Some(code) = error.status() {
        log::number("FAILED sending email, and the server answered with", u16::from(code));
    } else {
        log::fault("sending email", error);
    }
    let host = account.outgoing.host.clone();
    match error.status().map(|code| u16::from(code)) {
        Some(530 | 534 | 535 | 538) => match account.secret {
            Secret::Password(_) => Trouble::Refused,
            Secret::Token { company, .. } => Trouble::SignInAgain(company),
        },
        Some(552) => Trouble::TooBig,
        Some(_) => Trouble::NotSent(said(&error.to_string())),
        None if error.is_tls() => Trouble::NotPrivate(host),
        None => Trouble::Offline(host),
    }
}

pub(crate) fn may_send(account: &Account, pass: Option<&str>) -> Result<(), Trouble> {
    match door(account, pass)?.test_connection() {
        Ok(true) => Ok(()),
        Ok(false) => Err(Trouble::Offline(account.outgoing.host.clone())),
        Err(error) => Err(trouble(&error, account)),
    }
}

pub(crate) fn send(packed: &Packed, account: &Account, pass: Option<&str>) -> Result<(), Trouble> {
    door(account, pass)?.send(&packed.letter).map(|_| ()).map_err(|error| trouble(&error, account))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{account::Server, read::read};

    pub fn account() -> Account {
        let server = |port| Server { host: "localhost".into(), port, safety: Safety::Always, user: "jean@example.com".into() };
        Account { label: "Test".into(), address: "jean@example.com".into(), name: "Jean Smith".into(), ending: "Jean".into(), incoming: server(993), outgoing: server(465), secret: Secret::Password("x".into()) }
    }

    #[test]
    fn a_reply_goes_to_the_right_people() {
        let text = "From: Ann <ann@example.org>\r\nTo: jean@example.com, Bob <bob@example.org>\r\nCc: ann@example.org, Cat <cat@example.org>\r\nSubject: Re: Sunday\r\nMessage-ID: <2@x>\r\nReferences: <1@x>\r\n\r\nLunch?\r\n";
        let message = read(text.as_bytes()).unwrap();
        let one = Draft::reply(&message, &account(), false);
        assert_eq!((one.to.as_str(), one.cc.as_str(), one.subject.as_str()), ("Ann <ann@example.org>", "", "Re: Sunday"));
        assert!(one.quoted.contains("\n> Lunch?"));
        assert_eq!(one.body.trim(), "Jean");
        let all = Draft::reply(&message, &account(), true);
        assert_eq!(all.to, "Ann <ann@example.org>, Bob <bob@example.org>");
        let packed = pack_up(&all, &account()).unwrap();
        let sent = String::from_utf8(packed.letter.formatted()).unwrap();
        assert!(sent.contains("\r\n> Lunch?") && sent.contains("In-Reply-To: <2@x>") && sent.contains("References: <1@x> <2@x>"), "{sent}");
    }

    #[test]
    fn hidden_people_and_files_are_packed_properly() {
        let mut draft = Draft { to: "ann@example.org".into(), bcc: "secret@example.org".into(), subject: "Hello £\r\nBcc: bad@example.org".into(), body: "Hi".into(), ..Draft::new(&account()) };
        draft.files.push(Attachment::Inside { name: "Tea £.pdf".into(), kind: "application/pdf".into(), bytes: b"hello".to_vec() });
        let packed = pack_up(&draft, &account()).unwrap();
        let bytes = packed.letter.formatted();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("secret@example.org") && !text.contains("\r\nBcc:"));
        assert_eq!(packed.letter.envelope().to().len(), 2);
        let back = read(&bytes).unwrap();
        assert_eq!((back.files[0].name.as_str(), back.files[0].bytes.as_slice(), back.from.name.as_str()), ("Tea £.pdf", b"hello".as_slice(), "Jean Smith"));
        let kept: Draft = serde_json::from_slice(&serde_json::to_vec(&draft).unwrap()).unwrap();
        assert!(kept == draft);
        assert!(matches!(pack_up(&Draft { to: "ann".into(), ..draft }, &account()), Err(Trouble::Address(_))));
    }
}
