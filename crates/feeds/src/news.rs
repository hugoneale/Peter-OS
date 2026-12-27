//! Headlines from the outlets the user chooses, by the lists that each of them
//! gives out for this. Only headlines and summaries are shown here. The story
//! itself is always read on the outlet's own website.

use companion_core::log;
use crate::{NO_ANSWER, Trouble, agent, body};
use chrono::{DateTime, Utc};
use companion_core::browse::host;
use quick_xml::{Reader, events::Event};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Outlet {
    Bbc,
    Guardian,
    Sky,
    Independent,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Topic {
    Top,
    Uk,
    World,
    Health,
    Science,
    Arts,
    Sport,
}

impl Topic {
    pub const ALL: [Self; 7] = [Self::Top, Self::Uk, Self::World, Self::Health, Self::Science, Self::Arts, Self::Sport];

    pub fn name(self) -> &'static str {
        match self {
            Self::Top => "Top stories",
            Self::Uk => "UK",
            Self::World => "World",
            Self::Health => "Health",
            Self::Science => "Science and nature",
            Self::Arts => "Entertainment",
            Self::Sport => "Sport",
        }
    }
}

impl Outlet {
    pub const ALL: [Self; 4] = [Self::Bbc, Self::Guardian, Self::Sky, Self::Independent];

    pub fn name(self) -> &'static str {
        match self {
            Self::Bbc => "BBC News",
            Self::Guardian => "The Guardian",
            Self::Sky => "Sky News",
            Self::Independent => "The Independent",
        }
    }

    pub fn site(self) -> &'static str {
        match self {
            Self::Bbc => "bbc.co.uk",
            Self::Guardian => "theguardian.com",
            Self::Sky => "news.sky.com",
            Self::Independent => "independent.co.uk",
        }
    }

    /// Where its list is, if it has one for this.
    fn list(self, topic: Topic) -> Option<String> {
        use Topic::{Arts, Health, Science, Sport, Top, Uk, World};
        Some(match self {
            Self::Bbc => {
                let part = match topic {
                    Top => "news",
                    Uk => "news/uk",
                    World => "news/world",
                    Health => "news/health",
                    Science => "news/science_and_environment",
                    Arts => "news/entertainment_and_arts",
                    Sport => "sport",
                };
                format!("https://feeds.bbci.co.uk/{part}/rss.xml")
            }
            Self::Guardian => {
                let part = match topic {
                    Top => "uk",
                    Uk => "uk-news",
                    World => "world",
                    Health => "society/health",
                    Science => "science",
                    Arts => "uk/culture",
                    Sport => "uk/sport",
                };
                format!("https://www.theguardian.com/{part}/rss")
            }
            Self::Sky => {
                let part = match topic {
                    Top => "home",
                    Uk => "uk",
                    World => "world",
                    Arts => "entertainment",
                    Health | Science | Sport => return None,
                };
                format!("https://feeds.skynews.com/feeds/rss/{part}.xml")
            }
            Self::Independent => {
                let part = match topic {
                    Top => "news",
                    Uk => "news/uk",
                    World => "news/world",
                    Health => "news/health",
                    Science => "news/science",
                    Arts => "arts-entertainment",
                    Sport => "sport",
                };
                format!("https://www.independent.co.uk/{part}/rss")
            }
        })
    }

    /// Stories are only opened on the outlet's own website.
    fn owns(self, address: &str) -> bool {
        let sites: &[&str] = match self {
            Self::Bbc => &["bbc.co.uk", "bbc.com"],
            _ => &[self.site()],
        };
        let Some(host) = host(address).filter(|_| address.starts_with("https://")) else { return false };
        sites.iter().any(|site| host == *site || host.strip_suffix(site).is_some_and(|rest| rest.ends_with('.')))
    }
}

/// Which news the user would like.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Choice {
    pub outlets: Vec<Outlet>,
    pub topic: Topic,
}

impl Default for Choice {
    fn default() -> Self {
        Self { outlets: vec![Outlet::Bbc, Outlet::Guardian, Outlet::Sky], topic: Topic::Top }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Story {
    pub outlet: Outlet,
    pub headline: String,
    pub summary: String,
    pub address: String,
    pub at: Option<DateTime<Utc>>,
}

/// The stories, newest first and one outlet after another, and which outlets
/// did not answer.
pub fn stories(choice: &Choice) -> Result<(Vec<Story>, Vec<Outlet>), Trouble> {
    let asked: Vec<_> = choice
        .outlets
        .iter()
        .filter_map(|outlet| Some((*outlet, outlet.list(choice.topic)?)))
        .map(|(outlet, address)| (outlet, std::thread::spawn(move || fetch(outlet, &address))))
        .collect();
    let (mut lists, mut missing) = (Vec::new(), Vec::new());
    for (outlet, answer) in asked {
        match answer.join() {
            Ok(Ok(stories)) if !stories.is_empty() => lists.push(stories),
            _ => missing.push(outlet),
        }
    }
    if lists.is_empty() && !missing.is_empty() { Err(NO_ANSWER) } else { Ok((mix(lists), missing)) }
}

fn fetch(outlet: Outlet, address: &str) -> Result<Vec<Story>, Trouble> {
    let answer = agent(3).get(address).call().inspect_err(log::because("asking for the news")).map_err(|_| NO_ANSWER)?;
    if answer.status().as_u16() != 200 {
        return Err(NO_ANSWER);
    }
    Ok(read(outlet, &body(answer)?))
}

/// Each outlet's own first choice comes first, taking turns, so no one of them
/// fills the page.
fn mix(lists: Vec<Vec<Story>>) -> Vec<Story> {
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut all: Vec<Story> = Vec::new();
    loop {
        let round: Vec<Story> = lists.iter_mut().filter_map(Iterator::next).collect();
        if round.is_empty() {
            return all;
        }
        for story in round {
            if !all.iter().any(|old| old.address == story.address || old.headline == story.headline) {
                all.push(story);
            }
        }
    }
}

/// Reads an RSS list. Anything that is not a plain headline with a link to the
/// outlet's own website is left out.
pub fn read(outlet: Outlet, text: &str) -> Vec<Story> {
    let mut reader = Reader::from_str(text);
    let config = reader.config_mut();
    config.check_end_names = false;
    let (mut stories, mut inside, mut depth) = (Vec::new(), Vec::<String>::new(), 0);
    let mut parts: [String; 4] = Default::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => {
                let name = String::from_utf8_lossy(tag.name().as_ref()).into_owned();
                if name == "item" {
                    parts = Default::default();
                    depth = inside.len() + 1;
                }
                inside.push(name);
            }
            Ok(Event::End(_)) => {
                if inside.pop().as_deref() == Some("item") {
                    let [headline, summary, address, at] = std::mem::take(&mut parts);
                    let (headline, address) = (plain(&headline, 200), address.trim().to_owned());
                    // Links to audio and video pages are fine; other websites are not.
                    if !headline.is_empty() && outlet.owns(&address) && stories.len() < 40 {
                        let at = DateTime::parse_from_rfc2822(at.trim()).ok().map(|at| at.to_utc());
                        // Where the reader came from is nobody's business.
                        let address = address.split(['?', '#']).next().unwrap_or_default().to_owned();
                        stories.push(Story { outlet, headline, summary: plain(&summary, 400), address, at });
                    }
                    depth = 0;
                }
            }
            Ok(event @ (Event::Text(_) | Event::CData(_) | Event::GeneralRef(_))) if depth > 0 && inside.len() == depth + 1 => {
                let which = match inside.last().map(String::as_str) {
                    Some("title") => 0,
                    Some("description") => 1,
                    Some("link") => 2,
                    Some("pubDate") => 3,
                    _ => continue,
                };
                match event {
                    Event::GeneralRef(name) => {
                        let name = String::from_utf8_lossy(&name).into_owned();
                        parts[which] += &sign(&name);
                    }
                    Event::Text(text) => parts[which] += &String::from_utf8_lossy(&text),
                    Event::CData(text) => parts[which] += &String::from_utf8_lossy(&text),
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => return stories,
            _ => {}
        }
    }
}

/// "amp" is "&", and "#8217" is "’".
fn sign(name: &str) -> String {
    let number = name.strip_prefix('#').and_then(|number| match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => number.parse().ok(),
    });
    let sign = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" | "rsquo" => "’",
        "lsquo" => "‘",
        "ldquo" => "“",
        "rdquo" => "”",
        "nbsp" => " ",
        "pound" => "£",
        "ndash" | "mdash" => "–",
        "hellip" => "…",
        _ => return number.and_then(char::from_u32).map(String::from).unwrap_or_default(),
    };
    sign.to_owned()
}

/// Only the words: no tags, no odd signs, and not too many.
fn plain(text: &str, most: usize) -> String {
    let mut words = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&']) {
        words += &rest[..at];
        let end = if rest[at..].starts_with('<') { '>' } else { ';' };
        let length = rest[at..].find(end);
        match length {
            Some(length) if end == ';' && length <= 10 => {
                words += &sign(&rest[at + 1..at + length]);
                rest = &rest[at + length + 1..];
            }
            Some(length) if end == '>' => {
                // The end of a paragraph is also the end of a word.
                words.push(' ');
                rest = &rest[at + length + 1..];
            }
            _ => {
                words += &rest[at..=at];
                rest = &rest[at + 1..];
            }
        }
    }
    words += rest;
    let words = words.replace("Continue reading...", "").chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= most {
        return words;
    }
    let cut: String = words.chars().take(most).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |(start, _)| start).trim_end_matches([',', '.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?><rss xmlns:media="http://search.yahoo.com/mrss/"><channel>
        <title>BBC News</title><link>https://www.bbc.co.uk/news</link>
        <item><title><![CDATA[Robins return to the park]]></title><description><![CDATA[Visitors say it is a "lovely" sight.]]></description>
          <link>https://www.bbc.co.uk/news/articles/abc?at_medium=RSS</link><pubDate>Thu, 24 Dec 2026 09:30:00 GMT</pubDate>
          <media:thumbnail url="https://ichef.bbci.co.uk/x.jpg"/><media:title>A bird</media:title></item>
        <item><title>Tea &amp; cake week</title><description>&lt;p&gt;It&#8217;s back.&lt;/p&gt;&lt;p&gt;Join in &lt;a href="https://x.test"&gt;here&lt;/a&gt;&lt;/p&gt; &lt;a&gt;Continue reading...&lt;/a&gt;</description><link>https://www.bbc.com/news/2</link></item>
        <item><title>Buy now</title><link>https://bbc.co.uk.shop.test/a</link></item>
        <item><title>Not secure</title><link>http://www.bbc.co.uk/news/3</link></item>
        <item><title></title><link>https://www.bbc.co.uk/news/4</link></item>
        </channel></rss>"#;

    #[test]
    fn headlines_are_read_and_only_the_outlets_own_links_are_kept() {
        let stories = read(Outlet::Bbc, LIST);
        assert_eq!(stories.len(), 2, "{stories:#?}");
        assert_eq!((stories[0].headline.as_str(), stories[0].address.as_str()), ("Robins return to the park", "https://www.bbc.co.uk/news/articles/abc"));
        assert_eq!(stories[0].at.unwrap().to_rfc3339(), "2026-12-24T09:30:00+00:00");
        assert_eq!((stories[1].headline.as_str(), stories[1].summary.as_str()), ("Tea & cake week", "It’s back. Join in here"));
        assert!(read(Outlet::Guardian, LIST).is_empty());
        assert!(read(Outlet::Bbc, "<html><b>oops").is_empty() && read(Outlet::Bbc, "").is_empty());
        // Cut short in the middle: what came is still shown.
        assert_eq!(read(Outlet::Bbc, &LIST[..LIST.find("Tea").unwrap()]).len(), 1);
    }

    #[test]
    fn outlets_take_turns_and_long_words_are_cut() {
        let story = |outlet, name: &str| Story { outlet, headline: name.into(), summary: String::new(), address: name.into(), at: None };
        let mixed = mix(vec![vec![story(Outlet::Bbc, "a"), story(Outlet::Bbc, "b")], vec![story(Outlet::Sky, "c"), story(Outlet::Sky, "a"), story(Outlet::Sky, "d")]]);
        assert_eq!(mixed.iter().map(|story| story.headline.as_str()).collect::<String>(), "acbd");
        assert_eq!(plain("one two three", 9), "one two…");
        assert_eq!(plain("5 < 6 & 7", 50), "5 < 6 & 7");
        for (outlet, topic) in Outlet::ALL.iter().flat_map(|outlet| Topic::ALL.map(|topic| (outlet, topic))) {
            assert!(outlet.list(topic).is_none_or(|list| list.starts_with("https://") && list.ends_with("xml") | list.ends_with("rss")));
        }
    }
}
