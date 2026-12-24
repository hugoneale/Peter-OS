use crate::{
    page::{self, Block},
    providers::domain,
};
use companion_core::{browse::host, safety};
use mail_parser::{Address, Addr, MessageParser, MessagePart, MimeHeaders, PartType};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct Person {
    pub name: String,
    pub address: String,
}

impl Person {
    /// The name if there is one, and otherwise the address.
    pub fn shown(&self) -> &str {
        if !self.name.is_empty() {
            &self.name
        } else if !self.address.is_empty() {
            &self.address
        } else {
            "Nobody"
        }
    }

    /// The form that can be typed in the To box and read back.
    pub fn typed(&self) -> String {
        let name = self.name.replace(['"', '<', '>', ',', ';'], " ");
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name == self.address { self.address.clone() } else { format!("{name} <{}>", self.address) }
    }
}

/// Reads what was typed in the To box. The error is the part that is wrong.
pub fn people(typed: &str) -> Result<Vec<Person>, String> {
    let mut found: Vec<Person> = Vec::new();
    for part in typed.split([',', ';', '\n']).map(str::trim).filter(|part| !part.is_empty()) {
        let person = match part.split_once('<') {
            Some((name, address)) => Person { name: name.trim().trim_matches('"').into(), address: address.trim_end().trim_end_matches('>').trim().into() },
            None => Person { name: String::new(), address: part.into() },
        };
        if domain(&person.address).is_none() {
            return Err(part.into());
        }
        if !found.iter().any(|other| other.address.eq_ignore_ascii_case(&person.address)) {
            found.push(person);
        }
    }
    Ok(found)
}

#[derive(Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub kind: String,
    pub bytes: Vec<u8>,
}

impl File {
    /// Kinds that can take over a computer when they are opened.
    pub fn is_risky(&self) -> bool {
        const RISKY: &[&str] = &[
            "exe", "scr", "com", "bat", "cmd", "msi", "msp", "js", "jse", "vbs", "vbe", "wsf", "hta", "lnk", "iso", "img", "vhd", "ps1", "jar", "reg",
            "cpl", "pif", "dll", "sh", "run", "desktop", "appimage", "rpm", "deb", "docm", "xlsm", "pptm", "dotm", "one", "url", "chm", "html", "htm",
            "shtml", "xhtml", "svg", "apk", "appx", "msix",
        ];
        let end = self.name.rsplit('.').next().unwrap_or_default().trim().to_lowercase();
        RISKY.contains(&end.as_str())
    }
}

#[derive(Clone)]
pub struct Message {
    pub from: Person,
    pub reply_to: Option<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub subject: String,
    /// Seconds since 1970.
    pub date: Option<i64>,
    pub blocks: Vec<Block>,
    pub files: Vec<File>,
    pub id: String,
    pub references: Vec<String>,
    /// The words are here, and its files are still on their way.
    pub partly: bool,
}

impl Message {
    pub fn text(&self) -> String {
        self.blocks.iter().map(Block::text).collect::<Vec<_>>().join("\n\n")
    }
}

fn person(mailbox: &Addr<'_>) -> Person {
    // Hidden letters can turn a name back to front, so they are taken out.
    let clean = |text: &str| text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}')).collect::<String>().trim().to_owned();
    let address = clean(mailbox.address().unwrap_or_default());
    let name = clean(mailbox.name().unwrap_or_default());
    Person { name: if name == address { String::new() } else { name }, address }
}

fn line(text: Option<&str>) -> String {
    text.unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).take(300).collect::<String>().trim().to_owned()
}

/// Who, about what and when, from the top of an email. The last part is whether
/// it is likely to have files with it.
pub(crate) fn top(bytes: &[u8]) -> (Person, Person, String, Option<i64>, bool) {
    let Some(message) = MessageParser::default().parse(bytes) else { return Default::default() };
    let first = |list: Option<&Address<'_>>| list.and_then(|list| list.first()).map(person).unwrap_or_default();
    let mixed = message.content_type().is_some_and(|kind| kind.ctype().eq_ignore_ascii_case("multipart") && kind.subtype().is_some_and(|sub| sub.eq_ignore_ascii_case("mixed")));
    (first(message.from()), first(message.to()), line(message.subject()), message.date().map(|date| date.to_timestamp()), mixed)
}

fn kind_of(part: &MessagePart<'_>) -> String {
    part.content_type().map(|kind| format!("{}/{}", kind.ctype(), kind.subtype().unwrap_or("octet-stream")).to_lowercase()).unwrap_or_else(|| "application/octet-stream".into())
}

/// A name that is safe to use for a file.
fn file_name(part: &MessagePart<'_>, kind: &str, number: usize) -> String {
    let given = part.attachment_name().unwrap_or_default();
    let clean: String = given.chars().filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
    if !clean.is_empty() {
        // The end says what kind it is, so the middle of a long name goes.
        let letters: Vec<char> = clean.chars().collect();
        return if letters.len() <= 90 { clean.into() } else { letters[..70].iter().chain(&letters[letters.len() - 15..]).collect() };
    }
    let end = match kind {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "application/pdf" => "pdf",
        "text/calendar" => "ics",
        "message/rfc822" => "eml",
        "text/plain" => "txt",
        _ => "bin",
    };
    format!("{} {number}.{end}", if kind.starts_with("image/") { "Picture" } else { "File" })
}

pub(crate) fn read(bytes: &[u8]) -> Option<Message> {
    let message = MessageParser::default().parse(bytes)?;
    let all = |list: Option<&Address<'_>>| list.map(|list| list.iter().map(person).filter(|p| !p.address.is_empty()).collect::<Vec<_>>()).unwrap_or_default();
    let mut blocks = Vec::new();
    // The company's own layout has the links, and plain words are used only
    // when that is all there is.
    let mut used = HashSet::new();
    for id in &message.html_body {
        blocks.extend(match message.parts.get(*id as usize).map(|part| &part.body) {
            Some(PartType::Html(text)) => page::from_html(text),
            Some(PartType::Text(text)) => page::from_text(text),
            _ => continue,
        });
        used.insert(*id);
    }
    if blocks.is_empty() {
        let plain = message.text_body.iter().filter_map(|id| message.parts.get(*id as usize)).filter_map(|part| part.text_contents());
        blocks = plain.flat_map(page::from_text).collect();
    }
    let mut files = Vec::new();
    for part in message.attachments.iter().filter(|id| !used.contains(*id)).filter_map(|id| message.parts.get(*id as usize)) {
        let kind = if part.is_message() { "message/rfc822".into() } else { kind_of(part) };
        let name = file_name(part, &kind, files.len() + 1);
        files.push(File { name, bytes: part.contents().to_vec(), kind });
    }
    let references = message.references();
    let references = match (references.as_text_list(), references.as_text()) {
        (Some(list), _) => list.iter().map(ToString::to_string).collect(),
        (None, Some(one)) => vec![one.to_owned()],
        _ => Vec::new(),
    };
    Some(Message {
        from: message.from().and_then(|list| list.first()).map(person).unwrap_or_default(),
        reply_to: message.reply_to().and_then(|list| list.first()).map(person),
        to: all(message.to()),
        cc: all(message.cc()),
        subject: line(message.subject()),
        date: message.date().map(|date| date.to_timestamp()),
        id: message.message_id().unwrap_or_default().to_owned(),
        references,
        blocks,
        files,
        partly: false,
    })
}

fn root(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').collect();
    let short = parts.len() >= 3 && parts[parts.len() - 1].len() == 2 && parts[parts.len() - 2].len() <= 3;
    parts[parts.len().saturating_sub(if short { 3 } else { 2 })..].join(".").to_lowercase()
}

/// Reasons to be careful with this email, in plain words. No reasons does not
/// mean that it is safe, and nothing shown to the user says that it does.
pub fn signs(message: &Message) -> Vec<String> {
    let mut signs = Vec::new();
    let from = domain(&message.from.address).unwrap_or_default().to_lowercase();
    if let Some(shown) = message.from.name.split_whitespace().map(|word| word.trim_matches(['<', '>', '(', ')', '"', '\''])).find(|word| domain(word).is_some()) {
        if !shown.eq_ignore_ascii_case(&message.from.address) {
            signs.push(format!("It says it is from {shown}, but it really came from {}.", message.from.address));
        }
    }
    if let Some(sign) = safety::name_warning(&message.from.name, &from) {
        signs.push(sign);
    }
    if let Some(reply) = message.reply_to.as_ref().and_then(|person| domain(&person.address)) {
        const ANYBODY: &[&str] = &["gmail.com", "outlook.com", "hotmail.com", "yahoo.com", "proton.me", "protonmail.com", "aol.com", "mail.com", "gmx.com"];
        let reply = reply.to_lowercase();
        if ANYBODY.contains(&reply.as_str()) && root(&reply) != root(&from) && !ANYBODY.contains(&from.as_str()) {
            signs.push(format!("If you reply, it will go to a different address, at {reply}."));
        }
    }
    for span in message.blocks.iter().filter(|block| !block.quoted).flat_map(|block| &block.spans) {
        let Some(real) = span.link.as_deref().and_then(host) else { continue };
        let real = real.trim_start_matches("www.").to_lowercase();
        // The words look like one website, and the link goes to another.
        let words = span.text.trim().to_lowercase();
        let looks = words.split_once("://").map_or(words.as_str(), |(_, rest)| rest).trim_start_matches("www.");
        let looks = looks.split(['/', '?']).next().unwrap_or_default();
        let site = looks.contains('.') && !looks.contains(char::is_whitespace) && domain(&format!("x@{looks}")).is_some() && looks.rsplit('.').next().is_some_and(|end| end.len() >= 2 && end.chars().all(|c| c.is_ascii_alphabetic()));
        if site && root(looks) != root(&real) {
            signs.push(format!("A link says {looks}, but it really goes to {real}."));
        } else if let Some(why) = safety::site_warning(&real) {
            signs.push(format!("It has a link to {real}. {why}"));
        }
    }
    if let Some(file) = message.files.iter().find(|file| file.is_risky()) {
        signs.push(format!("The file “{}” is a kind that can harm a computer, so I will not open it.", file.name));
    }
    if let Some(sign) = safety::message_warning(&message.text()) {
        signs.push(sign.into());
    }
    let mut seen = HashSet::new();
    signs.retain(|sign| seen.insert(sign.clone()));
    signs.truncate(3);
    signs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_people_are_understood() {
        let found = people("Ann Lee <ann@example.com>; bob@example.org, ANN@example.com").unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].name.as_str(), found[1].address.as_str()), ("Ann Lee", "bob@example.org"));
        assert_eq!(people("ann@example.com, bob"), Err("bob".into()));
        assert_eq!(people(&found[0].typed()).unwrap()[0], found[0]);
    }

    const LETTER: &str = "From: \"service@paypal.com\" <x@odd-place.example>\r\nReply-To: helper@gmail.com\r\nTo: Jean <jean@btinternet.com>\r\nSubject: =?utf-8?q?Your_=C2=A35_refund?=\r\nMessage-ID: <1@odd>\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: multipart/alternative; boundary=c\r\n\r\n--c\r\nContent-Type: text/plain\r\n\r\nplain\r\n--c\r\nContent-Type: text/html\r\n\r\n<p>Hello <a href=\"https://bad.example/x\">www.paypal.com</a></p>\r\n--c--\r\n--b\r\nContent-Type: application/pdf; name=\"../../bill.pdf\"\r\nContent-Disposition: attachment\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8=\r\n--b\r\nContent-Type: application/x-msdownload; name=\"photo.jpg.exe\"\r\nContent-Disposition: attachment\r\n\r\nMZ\r\n--b--\r\n";

    #[test]
    fn an_email_is_read_and_its_tricks_are_noticed() {
        let message = read(LETTER.as_bytes()).unwrap();
        assert_eq!(message.subject, "Your £5 refund");
        assert_eq!(message.text(), "Hello www.paypal.com");
        assert_eq!(message.files.len(), 2);
        assert!(!message.files[0].name.contains('/') && message.files[0].name.ends_with("bill.pdf") && message.files[0].bytes == b"Hello");
        let signs = signs(&message);
        assert!(signs[0].contains("really came from x@odd-place.example"), "{signs:?}");
        assert_eq!(signs.len(), 3);
        let (from, to, subject, _, files) = top((LETTER.split("\r\n\r\n").next().unwrap().to_owned() + "\r\n\r\n").as_bytes());
        assert_eq!((from.address.as_str(), to.name.as_str(), subject.as_str(), files), ("x@odd-place.example", "Jean", "Your £5 refund", true));
    }

    #[test]
    fn an_ordinary_email_has_no_signs() {
        let text = "From: Ann <ann@example.com>\r\nSubject: Sunday\r\n\r\nLunch at one? The menu is at https://www.example.com/menu\r\n";
        assert_eq!(signs(&read(text.as_bytes()).unwrap()), Vec::<String>::new());
        assert!(read(b"\xff\xfe\x00nonsense").is_none_or(|message| message.files.is_empty()));
    }
}
