//! Television and films from the services the user has: what a programme is,
//! which service has it, and where they had got to. Every address that is opened
//! is built here from a service's own website, so nothing that comes back from
//! the internet can lead anywhere else.
//!
//! The programmes themselves are always played by the service, signed in as the
//! user. None of them lets another program play what they lock.

use crate::{browse::host, web::encode};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

/// Shown by name alone, because their logos belong to them.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Service {
    Iplayer,
    Itvx,
    Channel4,
    Five,
    YouTube,
    Disney,
    Netflix,
    Prime,
    Facebook,
}

impl Service {
    pub const ALL: [Self; 9] = [Self::Iplayer, Self::Itvx, Self::Channel4, Self::Five, Self::YouTube, Self::Disney, Self::Netflix, Self::Prime, Self::Facebook];

    pub fn name(self) -> &'static str {
        match self {
            Self::Iplayer => "BBC iPlayer",
            Self::Itvx => "ITVX",
            Self::Channel4 => "Channel 4",
            Self::Five => "5",
            Self::YouTube => "YouTube",
            Self::Disney => "Disney+",
            Self::Netflix => "Netflix",
            Self::Prime => "Prime Video",
            Self::Facebook => "Facebook videos",
        }
    }

    /// What it has, and what it needs from the user.
    pub fn about(self) -> &'static str {
        match self {
            Self::Iplayer => "Every BBC channel. Needs a TV licence and a free account",
            Self::Itvx => "ITV's channels and dramas. Free, with adverts",
            Self::Channel4 => "Channel 4, More4 and Film4. Free, with adverts",
            Self::Five => "Channel 5, to catch up. Free, with adverts",
            Self::YouTube => "Short films about almost anything. Free, with adverts",
            Self::Disney => "Family films, nature and series. Paid for each month",
            Self::Netflix => "Films and series. Paid for each month",
            Self::Prime => "Films and series. Part of Amazon Prime",
            Self::Facebook => "Videos from people and pages. Needs a Facebook account",
        }
    }

    /// Whether it has whole programmes, and not only short videos.
    pub fn has_programmes(self) -> bool {
        !matches!(self, Self::YouTube | Self::Facebook)
    }

    pub fn home(self) -> &'static str {
        match self {
            Self::Iplayer => "https://www.bbc.co.uk/iplayer",
            Self::Itvx => "https://www.itv.com/",
            Self::Channel4 => "https://www.channel4.com/",
            Self::Five => "https://www.channel5.com/",
            Self::YouTube => "https://www.youtube.com/",
            Self::Disney => "https://www.disneyplus.com/",
            Self::Netflix => "https://www.netflix.com/",
            Self::Prime => "https://www.primevideo.com/",
            Self::Facebook => "https://www.facebook.com/watch/",
        }
    }

    /// The service's own search with these words in it. 5 has no address for one.
    pub fn search(self, words: &str) -> String {
        let words = words.trim();
        let start = match self {
            Self::Iplayer => "https://www.bbc.co.uk/iplayer/search?q=",
            Self::Itvx => "https://www.itv.com/watch/search?q=",
            Self::Channel4 => "https://www.channel4.com/search?q=",
            Self::Five => return self.home().into(),
            Self::YouTube => "https://www.youtube.com/results?search_query=",
            Self::Disney => "https://www.disneyplus.com/browse/search?q=",
            Self::Netflix => "https://www.netflix.com/search?q=",
            Self::Prime => "https://www.primevideo.com/search?phrase=",
            Self::Facebook => "https://www.facebook.com/watch/search/?q=",
        };
        if words.is_empty() { self.home().into() } else { format!("{start}{}", encode(words)) }
    }

    /// The service somebody has named, however they say it.
    fn said(words: &[String]) -> Option<(Self, usize, usize)> {
        const SAID: [(&str, Service); 24] = [
            ("bbc iplayer", Service::Iplayer), ("bbc i player", Service::Iplayer), ("iplayer", Service::Iplayer), ("i player", Service::Iplayer), ("the bbc", Service::Iplayer), ("bbc", Service::Iplayer),
            ("itvx", Service::Itvx), ("itv x", Service::Itvx), ("itv", Service::Itvx), ("channel 4", Service::Channel4), ("channel four", Service::Channel4), ("all 4", Service::Channel4),
            ("channel 5", Service::Five), ("channel five", Service::Five), ("my5", Service::Five), ("youtube", Service::YouTube), ("you tube", Service::YouTube),
            ("disney plus", Service::Disney), ("disney", Service::Disney), ("netflix", Service::Netflix), ("amazon prime", Service::Prime), ("prime video", Service::Prime),
            ("facebook", Service::Facebook), ("face book", Service::Facebook),
        ];
        SAID.iter().find_map(|(name, service)| {
            let name: Vec<&str> = name.split(' ').collect();
            let at = words.windows(name.len()).rposition(|part| part == name)?;
            Some((*service, at, name.len()))
        })
    }

    /// The service that is named somewhere in these words.
    pub fn named(text: &str) -> Option<Self> {
        Self::said(&crate::intent::words(text)).map(|found| found.0)
    }

    /// The one that shows what was made for this channel.
    pub fn of_channel(channel: &str) -> Option<Self> {
        let name = channel.trim().to_lowercase();
        let starts = |list: &[&str]| list.iter().any(|one| name.starts_with(one));
        Some(match name.as_str() {
            _ if starts(&["bbc america", "bbc first", "bbc canada", "itv choice"]) => return None,
            _ if starts(&["bbc", "cbbc", "cbeebies"]) => Self::Iplayer,
            _ if starts(&["itv", "citv"]) => Self::Itvx,
            "channel 4" | "e4" | "more4" | "film4" | "all 4" => Self::Channel4,
            "channel 5" | "5" | "my5" | "5star" | "5usa" | "5 usa" | "5select" => Self::Five,
            _ if starts(&["youtube"]) => Self::YouTube,
            _ if starts(&["disney+", "disney plus"]) => Self::Disney,
            _ if starts(&["netflix"]) => Self::Netflix,
            _ if starts(&["prime video", "amazon prime", "amazon video"]) => Self::Prime,
            _ => return None,
        })
    }
}

/// The page of a programme on its service, from the website that the catalogue
/// gives for it. It is built again from its parts, and never used as it came.
pub fn own_page(official: &str) -> Option<(Service, String)> {
    let site = host(official)?;
    let path = official.split_once(site)?.1.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if !parts.iter().all(|part| part.len() < 120 && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.@".contains(&b)) && !part.starts_with('.')) {
        return None;
    }
    // Some addresses begin with a country or a language.
    let parts = if parts.first().is_some_and(|first| first.len() == 2 || first.len() == 5 && first.as_bytes()[2] == b'-') { &parts[1..] } else { &parts[..] };
    let digits = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    Some(match (site.trim_start_matches("www."), parts) {
        ("bbc.co.uk" | "bbc.com", ["programmes", pid, ..] | ["iplayer", "episodes", pid, ..]) if is_pid(pid) => (Service::Iplayer, format!("https://www.bbc.co.uk/iplayer/episodes/{pid}")),
        ("bbc.co.uk", ["iplayer", "episode", pid, ..]) if is_pid(pid) => (Service::Iplayer, format!("https://www.bbc.co.uk/iplayer/episode/{pid}")),
        ("itv.com", ["watch", name, id, ..]) => (Service::Itvx, format!("https://www.itv.com/watch/{name}/{id}")),
        ("channel4.com", ["programmes", name, ..]) => (Service::Channel4, format!("https://www.channel4.com/programmes/{name}")),
        ("channel5.com", ["show", name, ..]) => (Service::Five, format!("https://www.channel5.com/show/{name}")),
        ("netflix.com", ["title", id]) if digits(id) => (Service::Netflix, format!("https://www.netflix.com/title/{id}")),
        ("disneyplus.com", [kind @ ("series" | "movies"), name, id]) => (Service::Disney, format!("https://www.disneyplus.com/{kind}/{name}/{id}")),
        ("disneyplus.com", ["browse", entity]) if entity.starts_with("entity-") => (Service::Disney, format!("https://www.disneyplus.com/browse/{entity}")),
        ("primevideo.com", ["detail", id, ..]) => (Service::Prime, format!("https://www.primevideo.com/detail/{id}")),
        ("youtube.com", [kind @ ("channel" | "user" | "c"), name, ..]) => (Service::YouTube, format!("https://www.youtube.com/{kind}/{name}")),
        ("youtube.com", [name]) if name.starts_with('@') => (Service::YouTube, format!("https://www.youtube.com/{name}")),
        _ => return None,
    })
}

/// How the BBC names programmes: a letter and at least seven more, without vowels.
fn is_pid(text: &str) -> bool {
    (8..=15).contains(&text.len()) && text.starts_with(|c: char| c.is_ascii_lowercase()) && text.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() && !b"aeiou".contains(&b))
}

/// Which catalogue a programme came from.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Source {
    /// TVmaze, for programmes. Needs no key.
    #[default]
    Programmes,
    /// The Movie Database, for films, with the user's own key.
    Films,
    /// A video on YouTube, with the user's own key.
    Video,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Show {
    pub source: Source,
    /// Its number in the catalogue, or the letters of a video.
    pub id: String,
    pub name: String,
    pub year: Option<i32>,
    pub about: String,
    pub sorts: Vec<String>,
    /// The channel or service it was made for, or whose video it is.
    pub channel: String,
    /// The address of its picture, small and large.
    pub picture: Option<String>,
    pub large: Option<String>,
    /// Its own page on a service.
    pub page: Option<(Service, String)>,
    /// Services that are known to have it here now.
    pub on: Vec<Service>,
}

impl Show {
    pub fn is(&self, other: &Self) -> bool {
        self.source == other.source && self.id == other.id
    }

    /// "2012, Drama, BBC One".
    pub fn line(&self) -> String {
        let year = self.year.map(|year| year.to_string());
        let kind = match self.source {
            Source::Films => "Film",
            Source::Video => "Video",
            Source::Programmes => "",
        };
        let parts = [Some(kind.to_owned()), year, self.sorts.first().cloned(), Some(self.channel.clone())];
        parts.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Episode {
    pub season: u32,
    pub number: u32,
    pub name: String,
    pub about: String,
    pub shown: Option<NaiveDate>,
    pub picture: Option<String>,
}

impl Episode {
    pub fn is_out(&self, today: NaiveDate) -> bool {
        self.shown.is_none_or(|day| day <= today)
    }
}

impl Wanted {
    /// Whether this is the very name that was asked for.
    pub fn is_called(&self, show: &Show) -> bool {
        let plain = |text: &str| crate::intent::words(text).into_iter().filter(|word| word != "the" && word != "and").collect::<Vec<_>>();
        !self.words.is_empty() && plain(&self.words) == plain(&show.name)
    }
}

/// Many programmes number their seasons by the year.
pub fn season_name(season: u32) -> String {
    if season > 1900 { season.to_string() } else { format!("Series {season}") }
}

/// How sure it is that a service has something.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Sure {
    /// Its own page there is known.
    Page,
    /// It is known to be there, or was made for it.
    There,
    /// The service has to be asked.
    Look,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Way {
    pub service: Service,
    pub sure: Sure,
    pub address: String,
}

/// Every service of the user's that may have it, the surest first.
pub fn ways(show: &Show, mine: &[Service]) -> Vec<Way> {
    if show.source == Source::Video {
        return show.page.iter().map(|(service, address)| Way { service: *service, sure: Sure::Page, address: address.clone() }).collect();
    }
    let made_for = Service::of_channel(&show.channel);
    let mut ways: Vec<Way> = Service::ALL
        .into_iter()
        .filter(|service| mine.contains(service))
        .map(|service| {
            let page = show.page.as_ref().filter(|(of, _)| *of == service).map(|(_, address)| address.clone());
            let there = made_for == Some(service) || show.on.contains(&service);
            let sure = if page.is_some() { Sure::Page } else if there { Sure::There } else { Sure::Look };
            Way { service, sure, address: page.unwrap_or_else(|| service.search(&show.name)) }
        })
        .collect();
    // Short videos come last, because a whole programme is seldom among them.
    ways.sort_by_key(|way| (way.sure, !way.service.has_programmes()));
    ways
}

/// A service that has it, but that the user has not chosen.
pub fn elsewhere(show: &Show, mine: &[Service]) -> Option<Service> {
    show.page.as_ref().map(|page| page.0).into_iter().chain(Service::of_channel(&show.channel)).chain(show.on.iter().copied()).find(|service| !mine.contains(service))
}

// ---- One episode on iPlayer ---------------------------------------------

/// What the page of a programme on iPlayer says about one episode.
#[derive(Clone, PartialEq, Debug)]
pub enum Found {
    Episode(String),
    /// It is on this page, for another series.
    Series(String),
}

/// Looks through the links on a programme's page for one episode. The address of
/// an episode ends in words such as "call-the-midwife-series-3-episode-2".
pub fn on_iplayer(page: &str, programme: &str, season: u32, episode: u32) -> Option<Found> {
    let links = page.split("/iplayer/episode/").skip(1).filter_map(|rest| {
        let mut parts = rest.split(['"', '\'', '?', '#', '<', ' ', '\\']).next()?.split('/');
        let (pid, words) = (parts.next()?, parts.next()?);
        (is_pid(pid) && is_episode(words, season, episode)).then_some(pid)
    });
    if let Some(pid) = links.into_iter().next() {
        return Some(Found::Episode(format!("https://www.bbc.co.uk/iplayer/episode/{pid}")));
    }
    page.split("seriesId=").skip(1).find_map(|rest| {
        let pid: String = rest.chars().take_while(char::is_ascii_alphanumeric).collect();
        // The words of the link come after its tag and end with it.
        let words = plain(rest.split_once('>')?.1.split("</a>").next()?);
        let words: Vec<String> = crate::intent::words(&words);
        let named = words.windows(2).any(|pair| ["series", "season"].contains(&pair[0].as_str()) && pair[1] == season.to_string());
        (is_pid(&pid) && named).then(|| Found::Series(format!("https://www.bbc.co.uk/iplayer/episodes/{programme}?seriesId={pid}")))
    })
}

fn is_episode(words: &str, season: u32, episode: u32) -> bool {
    let words: Vec<&str> = words.split('-').collect();
    let (season, episode) = (season.to_string(), episode.to_string());
    words.windows(2).enumerate().any(|(at, pair)| {
        let after = &words[at + 2..];
        // "series-3-episode-2", and "series-3-2-a-title" for one with a name.
        ["series", "season"].contains(&pair[0]) && pair[1] == season && match after {
            [first, second, ..] if *first == "episode" => *second == episode,
            [first, ..] => *first == episode,
            [] => false,
        }
    })
}

/// Only the words of something written for a web page.
pub fn plain(text: &str) -> String {
    let mut words = String::new();
    let mut inside = false;
    for letter in text.chars() {
        match letter {
            '<' => (inside, words) = (true, words + " "),
            '>' if inside => inside = false,
            _ if inside => {}
            _ => words.push(letter),
        }
    }
    for (code, letter) in [("&nbsp;", " "), ("&quot;", "\""), ("&#39;", "’"), ("&#039;", "’"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")] {
        words = words.replace(code, letter);
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- What is kept --------------------------------------------------------

/// Something that was begun.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Watched {
    pub show: Show,
    pub service: Service,
    pub address: String,
    #[serde(default)]
    pub episode: Option<Episode>,
    /// The one after it, when there is one.
    #[serde(default)]
    pub next: Option<Episode>,
    /// Seconds from the beginning, and how long it is. 0 until it is known.
    #[serde(default)]
    pub at: f64,
    #[serde(default)]
    pub length: f64,
    /// Whether the address is of this very episode or film.
    #[serde(default)]
    pub exact: bool,
    pub when: DateTime<Utc>,
}

/// Shorter than this is an advert, and not what was asked for.
const SHORTEST: f64 = 4.0 * 60.0;

/// What became of a programme since the last look.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gone {
    On,
    /// The service went on to the next episode by itself.
    ToNext,
}

impl Watched {
    /// Notes how far it has got.
    pub fn reached(&mut self, at: f64, length: f64) -> Gone {
        if !at.is_finite() || !length.is_finite() || length < SHORTEST && self.show.source != Source::Video || length <= 0.0 || at < 0.0 || at > length + 5.0 {
            return Gone::On;
        }
        let on = self.is_over() && at / length < 0.05 && self.next.is_some();
        (self.at, self.length) = (at, length);
        if on { Gone::ToNext } else { Gone::On }
    }

    /// Only the names at the end are left.
    pub fn is_over(&self) -> bool {
        self.length > 0.0 && self.at / self.length > 0.93
    }

    /// The address to open, at the place that was reached where that can be asked for.
    pub fn resume(&self) -> String {
        if self.service == Service::YouTube && self.at > 30.0 && !self.is_over() { format!("{}&t={}s", self.address, self.at as u64) } else { self.address.clone() }
    }

    /// "Series 3, episode 2".
    pub fn place(&self) -> String {
        self.episode.as_ref().map_or_else(String::new, |episode| format!("{}, episode {}", season_name(episode.season), episode.number))
    }

    /// What pressing it does, such as "Series 3, episode 2. 25 minutes left".
    pub fn said(&self) -> String {
        let left = ((self.length - self.at) / 60.0).round() as i64;
        let left = match left {
            _ if self.length <= 0.0 || self.at < 60.0 => String::new(),
            1 => "1 minute left".into(),
            left => format!("{left} minutes left"),
        };
        [self.place(), left, format!("on {}", self.service.name())].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

const MOST: usize = 24;

/// The user's services, what they have begun and what they mean to watch.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Shelf {
    /// Whether Watch is in the list on the left. Off until somebody asks for it.
    pub on: bool,
    pub services: Vec<Service>,
    pub begun: Vec<Watched>,
    pub later: Vec<Show>,
    /// The ones that have been opened before, and so may be signed in to.
    pub known: Vec<Service>,
    /// Only whether there are keys. They are in the password store.
    pub film_key: bool,
    pub video_key: bool,
}

impl Shelf {
    pub fn has(&self, service: Service) -> bool {
        self.services.contains(&service)
    }

    pub fn choose(&mut self, service: Service) {
        if self.has(service) { self.services.retain(|one| *one != service) } else { self.services.push(service) }
    }

    /// Puts what is being watched now first, once for each programme.
    pub fn begin(&mut self, mut watched: Watched) {
        if let Some(before) = self.begun.iter().find(|one| one.show.is(&watched.show)) {
            let same = before.episode.as_ref().map(|one| (one.season, one.number)) == watched.episode.as_ref().map(|one| (one.season, one.number));
            if same {
                (watched.at, watched.length) = (before.at, before.length);
            }
        }
        self.begun.retain(|one| !one.show.is(&watched.show));
        self.begun.insert(0, watched);
        self.begun.truncate(MOST);
    }

    pub fn forget(&mut self, show: &Show) {
        self.begun.retain(|one| !one.show.is(show));
    }

    pub fn keeps(&self, show: &Show) -> bool {
        self.later.iter().any(|one| one.is(show))
    }

    pub fn keep(&mut self, show: &Show) {
        if self.keeps(show) {
            self.later.retain(|one| !one.is(show));
        } else {
            self.later.insert(0, show.clone());
            self.later.truncate(100);
        }
    }

    /// The one to go on with. A film that was seen to the end is not one.
    pub fn carry_on(&self) -> impl Iterator<Item = &Watched> {
        self.begun.iter().filter(|one| !one.is_over() || one.next.is_some())
    }

    /// What suits somebody who has watched what is here, the best first. Nothing
    /// is added or left out, except what they have begun already.
    pub fn suits(&self, mut shows: Vec<Show>) -> Vec<Show> {
        shows.retain(|show| !self.begun.iter().any(|one| one.show.is(show)));
        let liked = |sort: &String| self.begun.iter().map(|one| &one.show).chain(&self.later).filter(|show| show.sorts.contains(sort)).count();
        let score = |show: &Show| {
            let here = ways(show, &self.services).first().is_some_and(|way| way.sure != Sure::Look);
            (here, show.sorts.iter().map(liked).sum::<usize>())
        };
        shows.sort_by_key(|show| std::cmp::Reverse(score(show)));
        shows
    }
}

// ---- Asking in words -----------------------------------------------------

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Wanted {
    pub words: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub service: Option<Service>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Watching {
    CarryOn,
    Suggest,
    Find(Wanted),
}

fn number(word: &str) -> Option<u32> {
    const NAMES: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    NAMES.iter().position(|name| *name == word).map(|at| at as u32).or_else(|| word.parse().ok()).filter(|number| *number < 3000)
}

/// "Watch series 3 of Call the Midwife on iPlayer". Only what is plainly about
/// watching something, because a watch is also worn, and Companion's own films
/// are asked for in the same way.
pub fn understand(words: &[String]) -> Option<Watching> {
    let mut words: Vec<String> = words.iter().filter(|word| !["please", "companion"].contains(&word.as_str())).cloned().collect();
    if words.is_empty() || words.len() > 18 {
        return None;
    }
    let all = format!(" {} ", words.join(" "));
    let says = |list: &[&str]| list.iter().any(|one| all.contains(&format!(" {one} ")));
    if says(&["carry on watching", "keep watching", "continue watching", "go on watching", "what was i watching", "what i was watching", "carry on with my programme", "carry on with my show", "finish my programme"]) {
        return Some(Watching::CarryOn);
    }
    if says(&["something to watch", "what can i watch", "what could i watch", "what should i watch", "what shall i watch", "what to watch", "good to watch", "things to watch", "what's on tv", "what is on tv", "what's on telly", "what is on telly", "what's on the telly", "what is on the telly", "what's on television", "what is on television", "watch something"]) {
        return Some(Watching::Suggest);
    }
    let service = Service::said(&words);
    let starts = ["i want to watch", "i would like to watch", "i'd like to watch", "can i watch", "can we watch", "could i watch", "can you find me", "let's watch", "let me watch", "help me watch", "put on", "watch"];
    let start = starts.iter().find(|start| all.trim_start().starts_with(&format!("{start} "))).map(|start| start.split(' ').count());
    let watching = start.is_some() && !all.trim_start().starts_with("can you find me ");
    let looking = matches!(words[0].as_str(), "find" | "search" | "look" | "show" | "open" | "play" | "can") && service.is_some();
    // "Watch out", "watch the birds" and a watch to wear are something else.
    if !watching && !looking || watching && matches!(words.get(start.unwrap_or(0)).map(String::as_str), None | Some("out" | "over" | "strap" | "battery" | "repair")) || all.starts_with(" put on ") && service.is_none() {
        return None;
    }
    let mut wanted = Wanted { service: service.map(|one| one.0), ..Wanted::default() };
    if let Some((_, at, count)) = service {
        words.drain(at..at + count);
        while words.last().is_some_and(|word| ["on", "in", "from", "at"].contains(&word.as_str())) {
            words.pop();
        }
    }
    let mut take = |names: &[&str]| {
        let at = words.windows(2).position(|pair| names.contains(&pair[0].as_str()) && number(&pair[1]).is_some())?;
        let found = number(&words[at + 1]);
        words.drain(at..at + 2);
        found
    };
    wanted.season = take(&["series", "season"]);
    wanted.episode = take(&["episode", "part"]);
    let skip = if watching { start.unwrap_or(0).min(words.len()) } else { 1 };
    const FILLER: [&str; 24] = ["for", "me", "the", "a", "an", "some", "of", "on", "programme", "program", "show", "film", "movie", "called", "video", "videos", "about", "and", "from", "in", "my", "to", "watch", "find"];
    let title: Vec<String> = words.split_off(skip);
    // "The Repair Shop" keeps its "the". Only words that come before a name go.
    let named = title.iter().position(|word| ["called", "about", "of"].contains(&word.as_str())).filter(|at| title[..*at].iter().all(|word| FILLER.contains(&word.as_str()))).map_or(0, |at| at + 1);
    let mut title = &title[named..];
    while let Some((_, rest)) = title.split_last().filter(|(last, _)| ["on", "of", "in", "for", "and", "from"].contains(&last.as_str())) {
        title = rest;
    }
    while let Some((_, rest)) = title.split_first().filter(|(first, _)| ["for", "me", "some", "on", "of", "and"].contains(&first.as_str())) {
        title = rest;
    }
    // Whatever is left has to be a name. "Watch television" is for the guide.
    if title.iter().all(|word| FILLER.contains(&word.as_str()) || ["tv", "television", "telly", "it", "this", "that", "something", "anything"].contains(&word.as_str())) {
        return None;
    }
    wanted.words = title.join(" ");
    Some(Watching::Find(wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(name: &str, channel: &str) -> Show {
        Show { id: name.into(), name: name.into(), channel: channel.into(), sorts: vec!["Drama".into()], ..Show::default() }
    }

    #[test]
    fn what_is_typed_can_never_change_which_website_opens() {
        for service in Service::ALL {
            for typed in ["tea cosy", "@evil.com/", "../../x", "\" --evil & co", "#?/\\", "café", ""] {
                let address = service.search(typed);
                assert_eq!(host(&address), host(service.home()), "{address}");
                assert!(address.is_ascii() && !address.contains(['"', ' ', '#', '\\', '@']), "{address}");
            }
        }
    }

    #[test]
    fn only_the_page_of_a_service_is_opened_and_it_is_written_again() {
        let is = |given: &str, service, address: &str| assert_eq!(own_page(given), Some((service, address.to_owned())), "{given}");
        is("http://www.bbc.co.uk/programmes/p0118t80", Service::Iplayer, "https://www.bbc.co.uk/iplayer/episodes/p0118t80");
        is("https://www.netflix.com/gb/title/80025678?s=i", Service::Netflix, "https://www.netflix.com/title/80025678");
        is("https://www.disneyplus.com/en-gb/series/the-mandalorian/3jLIGMDYINqD", Service::Disney, "https://www.disneyplus.com/series/the-mandalorian/3jLIGMDYINqD");
        is("https://www.disneyplus.com/browse/entity-1a1a2e21-d2cd-4707-ab95-db8ebf985771", Service::Disney, "https://www.disneyplus.com/browse/entity-1a1a2e21-d2cd-4707-ab95-db8ebf985771");
        is("https://www.itv.com/watch/vera/1a7314", Service::Itvx, "https://www.itv.com/watch/vera/1a7314");
        for bad in ["https://bbc.co.uk.evil.com/programmes/p0118t80", "https://evil.com/https://www.netflix.com/title/1", "https://www.netflix.com@evil.com/title/1", "https://www.bbc.co.uk/programmes/../../x", "https://www.bbc.co.uk/news", "javascript:alert(1)", "https://www.netflix.com/title/1\"x", ""] {
            assert_eq!(own_page(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_surest_service_comes_first_and_only_the_users_own_are_offered() {
        let mine = [Service::YouTube, Service::Netflix, Service::Iplayer];
        let midwife = show("Call the Midwife", "BBC One");
        let found = ways(&midwife, &mine);
        assert_eq!(found.iter().map(|way| (way.service, way.sure)).collect::<Vec<_>>(), [(Service::Iplayer, Sure::There), (Service::Netflix, Sure::Look), (Service::YouTube, Sure::Look)]);
        assert_eq!(found[0].address, "https://www.bbc.co.uk/iplayer/search?q=Call+the+Midwife");
        assert_eq!(elsewhere(&midwife, &mine), None);
        assert_eq!(elsewhere(&show("Loki", "Disney+"), &mine), Some(Service::Disney));
        let known = Show { page: own_page("https://www.bbc.co.uk/programmes/p0118t80"), ..midwife };
        assert_eq!(ways(&known, &mine)[0].sure, Sure::Page);
        for channel in ["BBC America", "HBO", ""] {
            assert_eq!(Service::of_channel(channel), None, "{channel}");
        }
    }

    #[test]
    fn an_episode_is_found_among_the_links_of_its_programme() {
        let page = r#"<a href="/iplayer/episodes/p0118t80/call-the-midwife?seriesId=p0118t7c"><span>Series 1</span></a>
            <a href="/iplayer/episodes/p0118t80/call-the-midwife?seriesId=p0118t7d"><span>Series 12</span></a>
            <a href="/iplayer/episode/m001h2x3/call-the-midwife-series-2-episode-11">x</a>
            <a href="/iplayer/episode/m001h2x4/call-the-midwife-series-2-episode-1">x</a>
            <a href="/iplayer/episode/m001h2x5/doctor-who-series-2-3-the-name?at=1">x</a>"#;
        let look = |season, episode| on_iplayer(page, "p0118t80", season, episode);
        assert_eq!(look(2, 1), Some(Found::Episode("https://www.bbc.co.uk/iplayer/episode/m001h2x4".into())));
        assert_eq!(look(2, 3), Some(Found::Episode("https://www.bbc.co.uk/iplayer/episode/m001h2x5".into())));
        assert_eq!(look(12, 1), Some(Found::Series("https://www.bbc.co.uk/iplayer/episodes/p0118t80?seriesId=p0118t7d".into())));
        assert_eq!(look(2, 4), None);
        assert_eq!(look(3, 1), None);
        assert_eq!(on_iplayer("seriesId=", "p0118t80", 1, 1), None);
    }

    #[test]
    fn the_place_is_kept_and_the_next_episode_follows() {
        let episode = |number| Some(Episode { season: 3, number, ..Episode::default() });
        let begun = |number, next| Watched { show: show("Vera", "ITV1"), service: Service::Itvx, address: "https://www.itv.com/".into(), episode: episode(number), next, at: 0.0, length: 0.0, exact: false, when: DateTime::UNIX_EPOCH };
        let mut shelf = Shelf { services: vec![Service::Itvx], ..Shelf::default() };
        shelf.begin(begun(2, episode(3)));
        let one = &mut shelf.begun[0];
        // An advert is not the programme.
        assert_eq!((one.reached(12.0, 30.0), one.at), (Gone::On, 0.0));
        assert_eq!(one.reached(1800.0, 3600.0), Gone::On);
        assert_eq!(one.said(), "Series 3, episode 2, 30 minutes left, on ITVX");
        // Opened again, it is still where it was. Another episode starts afresh.
        shelf.begin(begun(2, episode(3)));
        assert_eq!((shelf.begun.len(), shelf.begun[0].at), (1, 1800.0));
        let one = &mut shelf.begun[0];
        assert_eq!(one.reached(3500.0, 3600.0), Gone::On);
        assert!(one.is_over());
        assert_eq!(one.reached(f64::NAN, 3600.0), Gone::On);
        assert_eq!(one.reached(20.0, 3300.0), Gone::ToNext);
        shelf.begin(begun(4, None));
        assert_eq!(shelf.begun[0].at, 0.0);
        shelf.begun[0].reached(3590.0, 3600.0);
        assert_eq!(shelf.carry_on().count(), 0);
    }

    #[test]
    fn what_is_suggested_suits_what_was_watched() {
        let mut shelf = Shelf { services: vec![Service::Iplayer], ..Shelf::default() };
        shelf.keep(&show("Vera", "ITV1"));
        let quiz = Show { sorts: vec!["Quiz".into()], ..show("A quiz", "BBC Two") };
        let found = shelf.suits(vec![show("Elsewhere", "HBO"), quiz, show("A drama", "BBC One")]);
        assert_eq!(found.iter().map(|show| show.name.as_str()).collect::<Vec<_>>(), ["A drama", "A quiz", "Elsewhere"]);
        shelf.keep(&show("Vera", "ITV1"));
        assert!(shelf.later.is_empty());
    }

    #[test]
    fn asking_to_watch_is_understood() {
        let ask = |text: &str| understand(&crate::intent::words(text));
        let find = |words: &str, season, episode, service| Some(Watching::Find(Wanted { words: words.into(), season, episode, service }));
        assert_eq!(ask("Watch Call the Midwife"), find("call the midwife", None, None, None));
        assert_eq!(ask("I want to watch The Repair Shop, please"), find("the repair shop", None, None, None));
        assert_eq!(ask("watch Vera series 3 episode two on ITV"), find("vera", Some(3), Some(2), Some(Service::Itvx)));
        assert_eq!(ask("watch series 3 of Call the Midwife on iPlayer"), find("call the midwife", Some(3), None, Some(Service::Iplayer)));
        assert_eq!(ask("find Frozen on Disney Plus"), find("frozen", None, None, Some(Service::Disney)));
        assert_eq!(ask("search YouTube for knitting"), find("knitting", None, None, Some(Service::YouTube)));
        assert_eq!(ask("Watch a film called Paddington"), find("paddington", None, None, None));
        assert_eq!(ask("Carry on watching"), Some(Watching::CarryOn));
        assert_eq!(ask("What was I watching?"), Some(Watching::CarryOn));
        assert_eq!(ask("Suggest something to watch"), Some(Watching::Suggest));
        assert_eq!(ask("what's on telly tonight"), Some(Watching::Suggest));
        for other in ["watch television", "watch out for scams", "my watch is broken", "buy a watch strap", "open my spreadsheet", "find my letter", "watch iplayer", "put on the kettle", "watch the film", ""] {
            assert_eq!(ask(other), None, "{other}");
        }
    }

    #[test]
    fn words_for_a_web_page_become_plain() {
        assert_eq!(plain("<p>Tom &amp; <b>Jo</b>&#39;s  day</p>"), "Tom & Jo ’s day");
        assert_eq!(plain("&amp;lt;b"), "&lt;b");
    }
}
