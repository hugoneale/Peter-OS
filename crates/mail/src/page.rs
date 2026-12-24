//! Turns the inside of an email into plain paragraphs. Nothing in an email is
//! ever run or fetched: no scripts, and no pictures that tell the sender it was
//! opened.

use scraper::{Html, Node};
use std::ops::AddAssign;

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Span {
    pub text: String,
    pub link: Option<String>,
    pub bold: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Block {
    pub spans: Vec<Span>,
    pub heading: bool,
    /// Words from an earlier email.
    pub quoted: bool,
}

impl Block {
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }
}

/// A very long email is cut here, so that it can't stop the program.
const MOST: usize = 400_000;

pub(crate) fn from_text(text: &str) -> Vec<Block> {
    let text: String = text.chars().take(MOST).collect::<String>().replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks: Vec<Block> = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut quoted = false;
    let mut close = |lines: &mut Vec<&str>, quoted: bool| {
        let words = lines.join("\n");
        lines.clear();
        if !words.trim().is_empty() {
            blocks.push(Block { spans: with_links(words.trim_end()), heading: false, quoted });
        }
    };
    for line in text.lines() {
        let bare = line.trim_start_matches(['>', ' ']);
        let now = line.starts_with('>');
        if bare.trim().is_empty() || now != quoted {
            close(&mut lines, quoted);
            quoted = now;
        }
        if !bare.trim().is_empty() {
            lines.push(if now { bare } else { line.trim_end() });
        }
    }
    close(&mut lines, quoted);
    blocks
}

/// Web addresses written out in ordinary words.
fn with_links(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some(at) = ["https://", "http://", "www."].iter().filter_map(|start| rest.find(start)).min() {
        let (before, from) = rest.split_at(at);
        let end = from.find(|c: char| c.is_whitespace() || "<>\"'".contains(c)).unwrap_or(from.len());
        let link = from[..end].trim_end_matches(['.', ',', ')', ';', ':', '!', '?', ']']);
        if !before.is_empty() {
            spans.push(Span { text: before.into(), ..Span::default() });
        }
        let address = if link.starts_with("www.") { format!("https://{link}") } else { link.to_owned() };
        spans.push(Span { text: link.into(), link: (link.len() > 10).then_some(address), bold: false });
        rest = &from[link.len()..];
    }
    if !rest.is_empty() {
        spans.push(Span { text: rest.into(), ..Span::default() });
    }
    spans
}

#[derive(Default)]
struct Writer {
    blocks: Vec<Block>,
    now: Block,
    hidden: u32,
    heading: u32,
    bold: u32,
    quoted: u32,
    as_typed: u32,
    links: Vec<Option<String>>,
    length: usize,
}

impl Writer {
    fn close(&mut self) {
        let mut block = std::mem::take(&mut self.now);
        if let Some(last) = block.spans.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        block.spans.retain(|span| !span.text.is_empty());
        if block.spans.iter().any(|span| span.text.chars().any(|c| !c.is_whitespace() && !unseen(c))) {
            self.blocks.push(block);
        }
    }

    fn add(&mut self, text: &str) {
        if self.hidden > 0 || self.length > MOST {
            return;
        }
        let last = self.now.spans.iter().rev().find_map(|span| span.text.chars().last());
        let mut words = String::new();
        if self.as_typed > 0 {
            words.push_str(text);
        } else {
            // Any run of spaces and new lines is one space.
            let mut space = last.is_none_or(char::is_whitespace);
            for c in text.chars().filter(|c| !unseen(*c)) {
                if c.is_whitespace() {
                    if !space {
                        words.push(' ');
                    }
                    space = true;
                } else {
                    words.push(c);
                    space = false;
                }
            }
        }
        if words.is_empty() {
            return;
        }
        self.length.add_assign(words.len());
        self.now.heading = self.heading > 0;
        self.now.quoted = self.quoted > 0;
        let link = self.links.last().cloned().flatten();
        let bold = self.bold > 0;
        match self.now.spans.last_mut() {
            Some(span) if span.link == link && span.bold == bold => span.text += &words,
            _ => self.now.spans.push(Span { text: words, link, bold }),
        }
    }
}

/// Letters that take no room, used to pad the line shown in lists of emails.
fn unseen(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}' | '\u{ad}' | '\u{34f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_hidden(style: &str) -> bool {
    let style: String = style.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let zero = |name: &str| {
        style.split(';').filter_map(|rule| rule.split_once(':')).any(|(rule, value)| rule == name && value.trim_end_matches("!important").trim_end_matches("px") == "0")
    };
    style.contains("display:none") || style.contains("visibility:hidden") || style.contains("mso-hide:all") || zero("font-size") || zero("max-height") || zero("opacity")
}

const APART: &[&str] = &[
    "p", "div", "table", "tr", "ul", "ol", "li", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "section", "article", "header", "footer",
    "center", "pre", "dl", "dt", "dd", "address", "form", "figure", "figcaption", "hr",
];

pub(crate) fn from_html(html: &str) -> Vec<Block> {
    let mut end = html.len().min(4_000_000);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    let page = Html::parse_document(&html[..end]);
    let mut writer = Writer::default();
    // Walked step by step, because a deep email could use up the stack.
    for edge in page.tree.root().traverse() {
        let (node, open) = match edge {
            ego_tree::iter::Edge::Open(node) => (node, true),
            ego_tree::iter::Edge::Close(node) => (node, false),
        };
        match node.value() {
            Node::Text(text) if open => writer.add(text),
            Node::Element(element) => {
                let name = element.name();
                let count = |number: &mut u32| if open { *number += 1 } else { *number = number.saturating_sub(1) };
                if APART.contains(&name) {
                    writer.close();
                }
                match name {
                    "script" | "style" | "head" | "title" | "template" | "noscript" | "select" | "textarea" | "object" | "svg" => count(&mut writer.hidden),
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => count(&mut writer.heading),
                    "b" | "strong" => count(&mut writer.bold),
                    "blockquote" => count(&mut writer.quoted),
                    "pre" => count(&mut writer.as_typed),
                    "a" if open => {
                        let link = element.attr("href").map(str::trim).filter(|link| {
                            let link = link.to_lowercase();
                            ["https://", "http://", "mailto:", "tel:"].iter().any(|start| link.starts_with(start))
                        });
                        writer.links.push(link.map(str::to_owned));
                    }
                    "a" => {
                        writer.links.pop();
                    }
                    "br" if open => {
                        writer.as_typed += 1;
                        writer.add("\n");
                        writer.as_typed -= 1;
                    }
                    "li" if open => writer.add("• "),
                    "td" | "th" if !open => writer.add(" "),
                    "img" if open => {
                        let about = element.attr("alt").unwrap_or_default().trim();
                        // Tiny pictures are only there to see who opened the email.
                        let tiny = [element.attr("width"), element.attr("height")].iter().flatten().any(|size| matches!(size.trim(), "0" | "1" | "1px"));
                        if !about.is_empty() && !tiny && about.chars().count() < 200 {
                            writer.add(&format!("{about} "));
                        }
                    }
                    _ => {}
                }
                if name != "br" && name != "img" && element.attr("style").is_some_and(is_hidden) {
                    count(&mut writer.hidden);
                }
            }
            _ => {}
        }
    }
    writer.close();
    writer.blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_style_emails_become_paragraphs() {
        let html = r#"<html><head><title>x</title><style>p{}</style></head><body>
            <div style="display:none; max-height:0">Hidden words</div>
            <table><tr><td><h1>Your  bill</h1></td></tr><tr><td>Total</td><td><b>£42.10</b></td></tr></table>
            <p>Dear Jean,<br>Please <a href="https://example.com/pay">see your bill</a>.</p>
            <ul><li>One</li><li>Two</li></ul><img src="https://spy.example/x.gif" width=1 height=1 alt="spy">
            <script>alert(1)</script><a href="javascript:bad()">Press</a><blockquote>Earlier</blockquote></body></html>"#;
        let blocks = from_html(html);
        let words: Vec<String> = blocks.iter().map(Block::text).collect();
        assert_eq!(words, ["Your bill", "Total £42.10", "Dear Jean,\nPlease see your bill.", "• One", "• Two", "Press", "Earlier"]);
        assert!(blocks[0].heading && blocks[6].quoted && blocks[1].spans[1].bold);
        assert_eq!(blocks[2].spans[1].link.as_deref(), Some("https://example.com/pay"));
        assert_eq!(blocks[5].spans[0].link, None);
    }

    #[test]
    fn a_very_deep_email_is_survived() {
        let deep = "<div>".repeat(50_000) + "Hello";
        assert_eq!(from_html(&deep).last().map(Block::text).as_deref(), Some("Hello"));
    }

    #[test]
    fn plain_emails_keep_their_lines() {
        let blocks = from_text("Hello Jean\r\nSee www.example.com/tea.\r\n\r\nLove, Ann\r\n> Are you coming?\r\n> On Sunday\r\n");
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].text(), "Hello Jean\nSee www.example.com/tea.");
        assert_eq!(blocks[0].spans[1].link.as_deref(), Some("https://www.example.com/tea"));
        assert!(blocks[2].quoted && blocks[2].text() == "Are you coming?\nOn Sunday");
    }
}
