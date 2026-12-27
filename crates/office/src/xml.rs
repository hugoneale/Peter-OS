//! A document's XML as a tree that can be changed and written out again.
//! Whatever Companion does not understand stays in it exactly as it came.

use quick_xml::{Reader, events::Event};

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Element(Element),
    Text(String),
}

/// Files that say the same thing with other prefixes are read as if they had these.
const PREFIXES: [(&str, &str); 16] = [
    ("w", "wordprocessingml/2006/main"),
    ("w", "wordprocessingml/main"),
    ("", "spreadsheetml/2006/main"),
    ("", "spreadsheetml/main"),
    ("p", "presentationml/2006/main"),
    ("p", "presentationml/main"),
    ("a", "drawingml/2006/main"),
    ("a", "drawingml/main"),
    ("r", "officeDocument/2006/relationships"),
    ("r", "officeDocument/relationships"),
    ("wp", "drawingml/2006/wordprocessingDrawing"),
    ("xdr", "drawingml/2006/spreadsheetDrawing"),
    ("c", "drawingml/2006/chart"),
    ("pic", "drawingml/2006/picture"),
    ("mc", "markup-compatibility/2006"),
    ("wps", "word/2010/wordprocessingShape"),
];

/// Deeper than any real document. A file made to break programs may go on for ever.
const DEEPEST: usize = 400;

fn usual_prefix(address: &str) -> Option<&'static str> {
    PREFIXES.iter().find(|(_, ending)| address.ends_with(ending) && address.len() - ending.len() < 48).map(|(prefix, _)| *prefix)
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    /// `a("w:sz", &[("w:val", "24")])`
    pub fn with(name: &str, attrs: &[(&str, &str)]) -> Self {
        Self { name: name.into(), attrs: attrs.iter().map(|(name, value)| ((*name).into(), (*value).into())).collect(), kids: Vec::new() }
    }

    pub fn holding(mut self, kids: impl IntoIterator<Item = Element>) -> Self {
        self.kids.extend(kids.into_iter().map(Node::Element));
        self
    }

    pub fn saying(mut self, text: &str) -> Self {
        self.kids.push(Node::Text(text.into()));
        self
    }

    pub fn read(bytes: &[u8]) -> Option<Self> {
        let text = decoded(bytes)?;
        let mut reader = Reader::from_str(&text);
        reader.config_mut().check_end_names = false;
        let mut open: Vec<(Element, usize)> = Vec::new();
        // Prefixes that are not the usual ones, and what they are read as.
        let mut renamed: Vec<(String, &'static str)> = Vec::new();
        let mut root = None;
        loop {
            match reader.read_event().ok()? {
                Event::Start(tag) => {
                    if open.len() > DEEPEST {
                        return None;
                    }
                    let before = renamed.len();
                    let element = begun(&tag, &mut renamed)?;
                    open.push((element, before));
                }
                Event::Empty(tag) => {
                    let before = renamed.len();
                    let element = begun(&tag, &mut renamed)?;
                    renamed.truncate(before);
                    match open.last_mut() {
                        Some((parent, _)) => parent.kids.push(Node::Element(element)),
                        None => root = root.or(Some(element)),
                    }
                }
                Event::End(_) => {
                    let (element, before) = open.pop()?;
                    renamed.truncate(before);
                    match open.last_mut() {
                        Some((parent, _)) => parent.kids.push(Node::Element(element)),
                        None => root = root.or(Some(element)),
                    }
                }
                Event::Text(text) => add_text(&mut open, &String::from_utf8_lossy(&text)),
                Event::CData(text) => add_text(&mut open, &String::from_utf8_lossy(&text)),
                Event::GeneralRef(name) => {
                    let name = String::from_utf8_lossy(&name).into_owned();
                    if let Some(letter) = entity(&name) {
                        add_text(&mut open, letter.encode_utf8(&mut [0; 4]));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        root.filter(|_| open.is_empty())
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        self.write_to(&mut out);
        out.into_bytes()
    }

    pub fn write_to(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for (name, value) in &self.attrs {
            out.push(' ');
            out.push_str(name);
            out.push_str("=\"");
            escape(value, true, out);
            out.push('"');
        }
        if self.kids.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for kid in &self.kids {
            match kid {
                Node::Element(element) => element.write_to(out),
                Node::Text(text) => escape(text, false, out),
            }
        }
        out.push_str("</");
        out.push_str(&self.name);
        out.push('>');
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str())
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.attr(name)?.trim().parse().ok().filter(|number: &f64| number.is_finite())
    }

    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self.attrs.iter_mut().find(|(own, _)| own == name) {
            Some((_, old)) => *old = value,
            None => self.attrs.push((name.into(), value)),
        }
    }

    pub fn unset(&mut self, name: &str) {
        self.attrs.retain(|(own, _)| own != name);
    }

    pub fn elements(&self) -> impl DoubleEndedIterator<Item = &Element> {
        self.kids.iter().filter_map(|kid| if let Node::Element(element) = kid { Some(element) } else { None })
    }

    pub fn elements_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut Element> {
        self.kids.iter_mut().filter_map(|kid| if let Node::Element(element) = kid { Some(element) } else { None })
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl DoubleEndedIterator<Item = &'a Element> {
        self.elements().filter(move |element| element.name == name)
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|element| element.name == name)
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut Element> {
        self.elements_mut().find(|element| element.name == name)
    }

    /// "p:spPr/a:xfrm/a:off"
    pub fn at(&self, path: &str) -> Option<&Element> {
        path.split('/').try_fold(self, |element, name| element.child(name))
    }

    pub fn at_mut(&mut self, path: &str) -> Option<&mut Element> {
        path.split('/').try_fold(self, |element, name| element.child_mut(name))
    }

    /// The first with this name, however deep.
    pub fn find(&self, name: &str) -> Option<&Element> {
        self.elements().find_map(|element| if element.name == name { Some(element) } else { element.find(name) })
    }

    pub fn each(&self, what: &mut dyn FnMut(&Element)) {
        what(self);
        self.elements().for_each(|element| element.each(what));
    }

    pub fn remove(&mut self, name: &str) {
        self.kids.retain(|kid| !matches!(kid, Node::Element(element) if element.name == name));
    }

    pub fn push(&mut self, element: Element) {
        self.kids.push(Node::Element(element));
    }

    /// Puts it in place of the one with the same name, or where `order` says it
    /// belongs. Word refuses files with these in another order.
    pub fn put(&mut self, element: Element, order: &[&str]) {
        if let Some(old) = self.child_mut(&element.name) {
            *old = element;
            return;
        }
        let rank = |name: &str| order.iter().position(|known| *known == name);
        let own = rank(&element.name).unwrap_or(usize::MAX);
        let at = self.kids.iter().position(|kid| matches!(kid, Node::Element(other) if rank(&other.name).unwrap_or(usize::MAX) > own)).unwrap_or(self.kids.len());
        self.kids.insert(at, Node::Element(element));
    }

    /// The one with this name, made if it is missing.
    pub fn need(&mut self, name: &str, order: &[&str]) -> &mut Element {
        if self.child(name).is_none() {
            self.put(Element::new(name), order);
        }
        self.child_mut(name).expect("it was just put in")
    }

    /// All the writing inside.
    pub fn text(&self) -> String {
        let mut all = String::new();
        self.gather(&mut all);
        all
    }

    fn gather(&self, all: &mut String) {
        for kid in &self.kids {
            match kid {
                Node::Text(text) => all.push_str(text),
                Node::Element(element) => element.gather(all),
            }
        }
    }
}

fn begun(tag: &quick_xml::events::BytesStart, renamed: &mut Vec<(String, &'static str)>) -> Option<Element> {
    let mut attrs: Vec<(String, String)> = Vec::new();
    for attr in tag.attributes().with_checks(false) {
        let attr = attr.ok()?;
        attrs.push((String::from_utf8_lossy(attr.key.as_ref()).into_owned(), unescape(&String::from_utf8_lossy(&attr.value))));
    }
    for (name, value) in &mut attrs {
        let own = match name.strip_prefix("xmlns") {
            Some("") => "",
            Some(rest) => rest.strip_prefix(':').unwrap_or(rest),
            None => continue,
        };
        if let Some(usual) = usual_prefix(value) {
            if usual != own || renamed.iter().any(|(from, _)| from == own) {
                renamed.push((own.to_owned(), usual));
            }
            *name = if usual.is_empty() { "xmlns".into() } else { format!("xmlns:{usual}") };
        }
    }
    let usual = |name: &str, is_attr: bool| {
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        if is_attr && prefix.is_empty() || name.starts_with("xmlns") {
            return None;
        }
        let (_, to) = renamed.iter().rev().find(|(from, _)| from == prefix).filter(|(from, to)| from != to)?;
        Some(if to.is_empty() { local.to_owned() } else { format!("{to}:{local}") })
    };
    let name = String::from_utf8_lossy(tag.name().as_ref()).into_owned();
    let name = usual(&name, false).unwrap_or(name);
    for (name, _) in &mut attrs {
        if let Some(to) = usual(name, true) {
            *name = to;
        }
    }
    Some(Element { name, attrs, kids: Vec::new() })
}

fn add_text(open: &mut [(Element, usize)], text: &str) {
    let Some((parent, _)) = open.last_mut() else { return };
    match parent.kids.last_mut() {
        Some(Node::Text(last)) => last.push_str(text),
        _ => parent.kids.push(Node::Text(text.into())),
    }
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = number.strip_prefix(['x', 'X']).map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok())?;
            char::from_u32(code)?
        }
    })
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        match rest.find(';').filter(|end| *end < 12).and_then(|end| Some((end, entity(&rest[..end])?))) {
            Some((end, letter)) => {
                out.push(letter);
                rest = &rest[end + 1..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

fn escape(text: &str, attribute: bool, out: &mut String) {
    for letter in text.chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\n' if attribute => out.push_str("&#10;"),
            '\t' if attribute => out.push_str("&#9;"),
            '\r' => out.push_str("&#13;"),
            // Not allowed in XML at all, and it would spoil the whole file.
            '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            letter => out.push(letter),
        }
    }
}

fn decoded(bytes: &[u8]) -> Option<String> {
    let wide = |little: bool| {
        let units = bytes[2..].as_chunks::<2>().0.iter().map(|two| if little { u16::from_le_bytes(*two) } else { u16::from_be_bytes(*two) });
        char::decode_utf16(units).map(|letter| letter.unwrap_or('\u{fffd}')).collect()
    };
    Some(match bytes {
        [0xff, 0xfe, ..] => wide(true),
        [0xfe, 0xff, ..] => wide(false),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_read_is_written_again() {
        let text = r#"<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" a="1 &amp; &quot;2&quot;"><w:t xml:space="preserve"> Tea &amp; cake &lt;now&gt; </w:t><odd:thing/></w:p>"#;
        let read = Element::read(text.as_bytes()).unwrap();
        assert_eq!(read.child("w:t").unwrap().text(), " Tea & cake <now> ");
        assert!(String::from_utf8(read.write()).unwrap().ends_with(text));
    }

    #[test]
    fn other_prefixes_are_read_as_the_usual_ones() {
        let read = Element::read(br#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:c r="A1"/></x:worksheet>"#).unwrap();
        assert_eq!((read.name.as_str(), read.child("c").unwrap().attr("r")), ("worksheet", Some("A1")));
        assert_eq!(read.attrs[0].0, "xmlns");
        let read = Element::read(br#"<document xmlns="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><body val="1"/></document>"#).unwrap();
        assert_eq!(read.child("w:body").unwrap().attr("val"), Some("1"));
    }

    #[test]
    fn damaged_or_endless_files_are_refused() {
        assert!(Element::read(b"<a><b></a").is_none());
        assert!(Element::read("<a>".repeat(5000).as_bytes()).is_none());
        assert!(Element::read(b"").is_none());
    }

    #[test]
    fn order_is_kept_when_something_is_put_in() {
        let mut element = Element::new("w:rPr").holding([Element::new("w:rFonts"), Element::new("w:sz")]);
        element.put(Element::new("w:b"), &["w:rFonts", "w:b", "w:sz"]);
        assert_eq!(element.elements().map(|kid| kid.name.as_str()).collect::<Vec<_>>(), ["w:rFonts", "w:b", "w:sz"]);
    }
}
