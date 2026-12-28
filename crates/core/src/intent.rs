//! Works out what somebody is asking for, on this computer and without AI.
//!
//! This is deliberately a small set of plain rules. It is the fallback that
//! keeps the computer usable offline once a language model is connected.

use crate::map::How;
use crate::files::{Kind, Search};
use chrono::{Datelike, Days, Local, NaiveDate, Weekday};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Internet,
    Money,
    Documents,
    Spreadsheets,
    Presentations,
    Photos,
    Email,
    Files,
    Help,
    Settings,
    Scam,
    Weather,
    News,
    Calendar,
    /// Family, friends and helpers.
    People,
    /// The store and the guides from it, and later games and music.
    Hobbies,
    /// Music and films.
    Player,
    Games,
    /// Places, journeys and notes about them.
    Map,
    /// Programmes and films from the services the user has.
    Watch,
}

/// What may be asked of whatever is playing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Playing {
    /// Something with these words in its name, or any music at all.
    Some(String),
    Pause,
    GoOn,
    Next,
    Before,
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct When {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl When {
    pub fn contains(self, day: NaiveDate) -> bool {
        self.from <= day && day <= self.to
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    Louder,
    Quieter,
    Off,
    On,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Intent {
    Go(Page),
    Find(Search),
    NewLetter,
    /// A new spreadsheet or slides.
    NewWork(crate::office::Sort),
    /// Something for the calendar, as it was understood.
    Remember(Box<crate::calendar::Event>),
    SearchWeb(String),
    /// The Shopping page, or one of the shops on it.
    Shop(Option<crate::shopping::Shop>),
    Bank,
    SpentThisMonth,
    WhatWasIDoing,
    TextSize { bigger: bool },
    WhatTime,
    /// Somebody to call or to ask for help. The words are looked up among the people the user knows.
    Call(String),
    /// Louder, quieter, or no sound at all.
    Sound(Sound),
    /// Something in a guide, with what to look for in it.
    Guide(crate::guides::Guide, String),
    /// Music and films.
    Play(Playing),
    /// Programmes and films from the services the user has.
    Watch(crate::watch::Watching),
    /// A puzzle to go on with, or to make.
    Game(crate::games::Kind),
    /// Somewhere to go to, or only to be shown on the map when nobody said how.
    Journey(Option<How>, String),
    /// Joining the internet.
    Network,
    ReturnToWindows,
    TurnOff,
    Unknown,
}

/// Whether somebody wants to finish a spoken conversation. Only short, clear
/// phrases count, so "stop my newspaper delivery" does not.
pub fn ends_talk(text: &str) -> bool {
    let said = words(text).into_iter().filter(|w| !["ok", "okay", "please", "thank", "thanks", "you", "now", "bye", "goodbye", "companion"].contains(&w.as_str()));
    let left = said.collect::<Vec<_>>().join(" ");
    let farewell = words(text).iter().any(|w| w == "bye" || w == "goodbye");
    farewell && left.is_empty() || ["stop", "stop listening", "stop talking", "that's all", "that is all", "good night", "finish"].contains(&left.as_str())
}

/// What somebody says to a question with a yes, a no and a change.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Yes,
    Change,
    No,
    /// It began as an answer, and then said something else as well.
    Unsure,
}

/// The whole of it has to be an answer, because a yes that was only part of
/// something else would agree to what nobody meant.
pub fn answer(text: &str) -> Option<Answer> {
    const YES: [&str; 6] = ["yes", "yeah", "yep", "yup", "aye", "yes yes"];
    const NO: [&str; 4] = ["no", "nope", "nah", "no no"];
    const AFTER_YES: [&str; 17] = [
        "", "it is", "do", "you can", "remind me", "do remind me", "that's right", "that is right", "it's right", "it is right", "that's correct", "that is correct", "correct", "right", "go ahead", "add it", "save it",
    ];
    const AFTER_NO: [&str; 12] = ["", "don't", "do not", "don't remind me", "do not remind me", "don't add it", "do not add it", "cancel", "cancel it", "cancel that", "never mind", "forget it"];
    const WRONG: [&str; 17] = [
        "change it", "change that", "change", "wrong", "that's wrong", "that is wrong", "it's wrong", "it is wrong", "not right", "that's not right", "that is not right", "that isn't right", "it's not right", "it isn't right", "it's not", "it isn't", "not quite",
    ];
    let said = words(&text.to_lowercase().replace('’', "'").replace("thank you", "thanks"));
    let said: Vec<_> = said.into_iter().filter(|word| !["please", "thanks", "companion", "oh", "er", "um", "ah", "well", "ok", "okay"].contains(&word.as_str())).collect();
    let whole = said.join(" ");
    let after = |firsts: &[&str]| firsts.iter().filter_map(|first| whole.strip_prefix(first)).filter(|rest| rest.is_empty() || rest.starts_with(' ')).map(|rest| rest.trim().to_owned()).min_by_key(String::len);
    if let Some(rest) = after(&NO) {
        return Some(if AFTER_NO.contains(&rest.as_str()) { Answer::No } else if WRONG.contains(&rest.as_str()) { Answer::Change } else { Answer::Unsure });
    }
    if let Some(rest) = after(&YES) {
        return Some(if AFTER_YES.contains(&rest.as_str()) { Answer::Yes } else { Answer::Unsure });
    }
    if whole.is_empty() {
        // "Okay" by itself agrees, and "thank you" by itself does not.
        return words(text).iter().any(|word| word == "ok" || word == "okay").then_some(Answer::Yes);
    }
    let whole = whole.as_str();
    if WRONG.contains(&whole) {
        Some(Answer::Change)
    } else if AFTER_NO.contains(&whole) {
        Some(Answer::No)
    } else {
        (AFTER_YES.contains(&whole) && !["it is", "do", "you can"].contains(&whole)).then_some(Answer::Yes)
    }
}

pub fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .map(|word| word.trim_matches(['\'', '’']).to_owned())
        .filter(|word| !word.is_empty())
        .collect()
}

pub fn understand(text: &str, today: NaiveDate) -> Intent {
    let words = words(text);
    let has = |options: &[&str]| words.iter().any(|word| options.contains(&word.as_str()));
    let sentence = format!(" {} ", words.join(" "));
    let says = |phrases: &[&str]| phrases.iter().any(|p| sentence.contains(&format!(" {p} ")));

    if words.is_empty() {
        return Intent::Unknown;
    }
    if let Some(watching) = crate::watch::understand(&words) {
        return Intent::Watch(watching);
    }
    if says(&["what was i doing", "where was i", "carry on", "what were we doing"]) {
        return Intent::WhatWasIDoing;
    }
    if says(&["normal windows", "normal desktop", "usual desktop", "back to windows", "return to windows", "windows desktop", "close companion", "exit companion"]) {
        return Intent::ReturnToWindows;
    }
    if says(&["address book", "phone book", "my contacts"]) && words.len() <= 6 {
        return Intent::Go(Page::People);
    }
    let sound = |phrases: &[&str]| says(phrases) && words.len() <= 7;
    if sound(&["louder", "turn it up", "turn up the sound", "turn the sound up", "turn up the volume", "turn the volume up", "volume up", "can't hear you", "can't hear it", "too quiet"]) {
        return Intent::Sound(Sound::Louder);
    }
    if sound(&["quieter", "turn it down", "turn down the sound", "turn the sound down", "turn down the volume", "turn the volume down", "volume down", "too loud"]) {
        return Intent::Sound(Sound::Quieter);
    }
    if sound(&["mute", "sound off", "turn off the sound", "turn the sound off", "no sound please"]) {
        return Intent::Sound(Sound::Off);
    }
    if sound(&["unmute", "sound on", "turn on the sound", "turn the sound on"]) {
        return Intent::Sound(Sound::On);
    }
    if let Some(playing) = playing(&words) {
        return Intent::Play(playing);
    }
    if words.len() <= 8 {
        use crate::games::Kind;
        let game = if has(&["sudoku", "sudokus"]) {
            Some(Kind::Sudoku)
        } else if has(&["crossword", "crosswords"]) {
            Some(Kind::Crossword)
        } else if says(&["word search", "wordsearch", "word searches"]) {
            Some(Kind::Search)
        } else if says(&["jumbled words", "anagrams", "anagram"]) {
            Some(Kind::Jumble)
        } else if says(&["matching pairs", "pairs game", "memory game"]) {
            Some(Kind::Pairs)
        } else {
            None
        };
        if let Some(game) = game.filter(|_| !has(&["buy", "website", "online", "letter", "email"])) {
            return Intent::Game(game);
        }
        if has(&["game", "games", "puzzle", "puzzles"]) && (words.len() <= 2 || has(&["play", "open", "show", "want", "like"])) && !has(&["football", "result", "results", "score", "online", "buy"]) {
            return Intent::Go(Page::Games);
        }
    }
    if has(&["wifi", "wi"]) && (words.contains(&"wifi".into()) || says(&["wi fi"])) || says(&["internet is not working", "internet isn't working", "no internet", "connect to the internet", "internet has stopped"]) {
        return Intent::Network;
    }
    if words.len() <= 8 && (matches!(words[0].as_str(), "call" | "ring" | "phone") || says(&["video call", "please call", "please ring", "talk to my"]) || says(&["ask my helper", "ask for help from", "get help from"])) {
        return Intent::Call(text.to_owned());
    }
    if let Some((how, to)) = journey(&words) {
        return Intent::Journey(how, to);
    }
    if let Some((guide, sought)) = in_a_guide(&words) {
        return Intent::Guide(guide, sought);
    }
    if says(&["remind me"]) {
        return crate::calendar::read(text, today).map_or(Intent::Go(Page::Calendar), |event| Intent::Remember(Box::new(event)));
    }
    let machine = has(&["computer", "pc", "laptop", "machine"]);
    if says(&["shut down", "turn off", "switch off", "shutdown"]) && (machine || words.len() <= 3)
        || has(&["turn", "switch", "shut"]) && has(&["off", "down"]) && machine
    {
        return Intent::TurnOff;
    }
    let sizing = has(&["text", "writing", "letters", "words", "print", "everything", "screen", "it"]);
    if says(&["can't read", "cannot read", "can't see", "too small"]) || has(&["bigger", "larger"]) && sizing {
        return Intent::TextSize { bigger: true };
    }
    if says(&["too big"]) || has(&["smaller"]) && sizing {
        return Intent::TextSize { bigger: false };
    }
    if says(&["what time", "the time", "what day", "what's the date", "the date", "today's date"]) {
        return Intent::WhatTime;
    }
    if has(&["scam", "scams", "scammer", "fraud", "fraudster", "suspicious", "conned"]) || says(&["is this real", "is it real", "is this genuine", "is this a con"]) {
        return Intent::Go(Page::Scam);
    }
    if has(&["spent", "spend", "spending"]) {
        return Intent::SpentThisMonth;
    }
    if has(&["bank", "banking"]) {
        return Intent::Bank;
    }

    // "Dentist on Tuesday at 3" is for the calendar when it says what and when.
    if has(&["appointment", "birthday"]) && !has(&["find", "show", "when", "photo", "photos", "what"])
        && let Some(event) = crate::calendar::read(text, today)
    {
        return Intent::Remember(Box::new(event));
    }
    let kind = if has(&["photo", "photos", "photograph", "photographs", "picture", "pictures"]) {
        Some(Kind::Photo)
    } else if has(&["spreadsheet", "spreadsheets", "excel"]) {
        Some(Kind::Spreadsheet)
    } else if has(&["presentation", "presentations", "powerpoint", "slideshow", "slides"]) {
        Some(Kind::Presentation)
    } else if has(&["letter", "letters", "document", "documents", "word"]) {
        Some(Kind::Document)
    } else if has(&["film", "films", "video", "videos"]) {
        Some(Kind::Film)
    } else if has(&["music", "song", "songs"]) {
        Some(Kind::Music)
    } else {
        None
    };

    if words.len() <= 6 {
        // Only when it is asked for by name. "Tesco £42" belongs to the budget.
        let going = first_is(&words, &["open", "go", "visit", "shop"]) || words.len() == 1;
        if let Some(shop) = words.iter().find_map(|word| crate::shopping::Shop::named(word)).filter(|_| going && kind.is_none()) {
            return Intent::Shop(Some(shop));
        }
        if says(&["online shopping", "go shopping", "do some shopping", "do my shopping", "shop online", "shopping online"]) || sentence == " shopping " {
            return Intent::Shop(None);
        }
    }

    let web = has(&["website", "websites", "internet", "online", "web", "google", "browse", "buy"]);
    let looking = has(&["find", "search", "where", "look", "show", "open", "see", "get", "view"]);
    if web {
        let topic = topic(&words, WEB_WORDS);
        return if topic.is_empty() { Intent::Go(Page::Internet) } else { Intent::SearchWeb(topic) };
    }
    let writing = has(&["write", "type", "start", "new", "make", "create"]);
    if writing && matches!(kind, Some(Kind::Document)) || words[0] == "write" {
        return Intent::NewLetter;
    }
    if writing && !looking {
        match kind {
            Some(Kind::Spreadsheet) => return Intent::NewWork(crate::office::Sort::Sheet),
            Some(Kind::Presentation) => return Intent::NewWork(crate::office::Sort::Slides),
            _ => {}
        }
    }
    let when = when(&words, today);
    if looking || kind.is_some() && when.is_some() {
        let search = Search { text: topic(&words, FILE_WORDS), kind, when };
        if when.is_some() || !search.text.is_empty() && page_named(&words).is_none() {
            return Intent::Find(search);
        }
    }
    match (kind, page_named(&words)) {
        (Some(Kind::Photo), _) => Intent::Go(Page::Photos),
        (Some(Kind::Spreadsheet), _) => Intent::Go(Page::Spreadsheets),
        (Some(Kind::Presentation), _) => Intent::Go(Page::Presentations),
        (Some(Kind::Document), _) => Intent::Go(Page::Documents),
        (Some(Kind::Film | Kind::Music), _) => Intent::Go(Page::Player),
        (None, Some(page)) => Intent::Go(page),
        (None, None) => something_on(text, &words, today).map_or(Intent::Unknown, |event| Intent::Remember(Box::new(event))),
    }
}

/// "Dentist on Tuesday at 2:30", said without asking to be reminded. It needs both
/// a day and a time, and the user sees it before it is kept.
fn something_on(text: &str, words: &[String], today: NaiveDate) -> Option<crate::calendar::Event> {
    const ASKING: [&str; 25] = ["what", "whats", "when", "where", "who", "why", "which", "how", "is", "are", "was", "will", "can", "could", "do", "does", "did", "should", "show", "find", "search", "look", "open", "times", "tickets"];
    if words.len() > 12 || text.contains('?') || words.iter().any(|word| ["times", "tickets"].contains(&word.as_str())) || first_is(words, &ASKING) {
        return None;
    }
    let event = crate::calendar::read(text, today)?;
    let day = event.date != today || words.iter().any(|word| ["today", "tonight"].contains(&word.as_str()));
    (day && event.time.is_some()).then_some(event)
}

/// "A recipe for banana bread", "how do I grow roses" or "watch television".
fn in_a_guide(words: &[String]) -> Option<(crate::guides::Guide, String)> {
    use crate::guides::Guide;
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    let starts = |list: &[&str]| list.contains(&words[0].as_str());
    let asks = has(&["how", "when"]) || words.len() <= 4;
    if words.len() > 10 || has(&["letter", "email", "photo", "photos", "picture", "pictures", "file", "buy", "order", "remind"]) {
        return None;
    }
    let (guide, known): (Guide, &[&str]) = if has(&["recipe", "recipes", "cookbook"]) || asks && has(&["cook", "bake"]) || words.join(" ") == "cook book" {
        (Guide::Cooking, &["recipe", "recipes", "cook", "bake", "cookbook", "book", "simple", "easy", "make", "cooking"])
    } else if asks && has(&["grow", "prune", "plant", "plants", "gardening"]) || has(&["garden"]) && has(&["jobs"]) {
        (Guide::Plants, &["grow", "prune", "plant", "plants", "gardening", "garden", "jobs", "guide", "when", "after"])
    } else if (starts(&["watch", "listen"]) || words.len() <= 2) && has(&["tv", "television", "telly", "radio", "iplayer", "itvx", "netflix"]) || starts(&["watch"]) && has(&["youtube", "disney", "facebook", "itv", "bbc", "prime"]) {
        (Guide::Entertainment, &["watch", "listen", "tv", "television", "telly"])
    } else {
        return None;
    };
    let sought = words.iter().filter(|word| !known.contains(&word.as_str()) && !COMMON.contains(&word.as_str()) && !["how", "when", "should", "best", "way", "my"].contains(&word.as_str()));
    Some((guide, sought.cloned().collect::<Vec<_>>().join(" ")))
}

/// Only what plainly means music or a film, because "play" and "stop" are said
/// about other things too.
fn playing(words: &[String]) -> Option<Playing> {
    let all = words.join(" ");
    let polite = all.trim_start_matches("please ").trim_start_matches("can you ").trim_start_matches("could you ").trim_end_matches(" please");
    Some(match polite {
        "pause" | "pause it" | "pause the music" | "pause the film" | "pause the video" | "stop the music for a moment" => Playing::Pause,
        "play" | "resume" | "play it again" | "go on with the film" | "go on with the music" | "carry on playing" | "unpause" => Playing::GoOn,
        "next song" | "next one" | "play the next one" | "play the next song" | "skip this" | "skip this song" => Playing::Next,
        "previous song" | "song before" | "play the last one again" | "play the one before" => Playing::Before,
        "stop the music" | "stop the film" | "stop playing" | "stop the song" | "stop the video" | "turn off the music" | "turn the music off" => Playing::Stop,
        _ => {
            let (first, rest) = polite.split_once(' ')?;
            let named = rest.starts_with("the film ") || rest.starts_with("my film ") || rest.starts_with("the video ");
            // A game is played as well.
            if !(first == "play" || first == "watch" && named) || rest.contains("game") || words.len() > 9 {
                return None;
            }
            let plain = ["some", "any", "a", "the", "my", "me", "us", "of", "by", "from", "called", "music", "song", "songs", "tune", "tunes", "film", "video", "album", "something"];
            Playing::Some(rest.split(' ').filter(|word| !plain.contains(word)).collect::<Vec<_>>().join(" "))
        }
    })
}

fn first_is(words: &[String], options: &[&str]) -> bool {
    words.first().is_some_and(|word| options.contains(&word.as_str()))
}

/// "Directions to the hospital", "walk to the park" or "where is Whitby on the map".
fn journey(words: &[String]) -> Option<(Option<How>, String)> {
    if words.len() > 14 {
        return None;
    }
    let all = words.join(" ");
    let place = |text: &str| {
        let text = text.trim_end_matches(" please").trim();
        text.strip_prefix("the ").or(text.strip_prefix("my ")).unwrap_or(text).to_owned()
    };
    let map = |word: &String| word == "map" || word == "maps";
    if let Some(end) = words.iter().rposition(map).filter(|at| *at > 1 && ["on the", "on a", "on my"].contains(&words[at - 2..*at].join(" ").as_str())) {
        let sought = words[..end - 2].iter().skip_while(|word| COMMON.contains(&word.as_str()) || word.as_str() == "where's");
        let sought = sought.cloned().collect::<Vec<_>>().join(" ");
        return (!sought.is_empty()).then(|| (None, place(&sought)));
    }
    let hows = [("drive", How::Drive), ("walk", How::Walk), ("cycle", How::Cycle), ("bus", How::Ride), ("train", How::Ride), ("journey", How::Drive), ("route", How::Drive)];
    let named = hows.iter().find(|(word, _)| words.iter().any(|said| said == word)).map(|(_, how)| *how);
    let polite = ["please ", "can you ", "could you ", "i want to ", "i would like to ", "i'd like to ", "give me ", "get me ", "show me ", "find me ", "find "].iter().fold(all.as_str(), |said, start| said.strip_prefix(start).unwrap_or(said));
    for start in ["plan a ", "plan my ", "plan the "] {
        if let Some((what, to)) = polite.strip_prefix(start).map(|rest| rest.split_once(" to ").unwrap_or((rest, "")))
            && hows.iter().any(|(word, _)| what.split(' ').next() == Some(*word))
        {
            return Some((named, place(to)));
        }
    }
    let how = named.unwrap_or_default();
    let starts = ["directions to ", "walk to ", "drive to ", "cycle to ", "how do i get to ", "how can i get to ", "how do i walk to ", "how do i drive to ", "the bus to ", "the train to ", "a bus to ", "a train to "];
    let to = starts.iter().find_map(|start| polite.strip_prefix(start))?;
    // "How do I get to my email" is not a journey.
    let here = page_named(words).is_some() || words.iter().any(|word| FILE_WORDS.contains(&word.as_str()) || WEB_WORDS[..6].contains(&word.as_str()));
    let to = [" by bus", " by train", " by car", " on foot", " by bicycle"].iter().fold(place(to), |to, end| to.strip_suffix(end).unwrap_or(&to).to_owned());
    let how = if all.contains(" on foot") { How::Walk } else if all.contains(" by bicycle") { How::Cycle } else { how };
    (!here && !to.is_empty()).then_some((Some(how), to))
}

fn page_named(words: &[String]) -> Option<Page> {
    words.iter().find_map(|word| {
        Some(match word.as_str() {
            "home" => Page::Home,
            "safeserf" => Page::Internet,
            "email" | "emails" | "mail" | "inbox" => Page::Email,
            "money" | "budget" | "budgets" | "accounts" | "finances" => Page::Money,
            "file" | "files" | "folder" | "folders" => Page::Files,
            "help" | "stuck" | "confused" => Page::Help,
            "settings" | "setting" => Page::Settings,
            "weather" | "forecast" | "rain" | "raining" | "sunny" => Page::Weather,
            "calendar" | "diary" | "appointment" | "appointments" | "reminder" | "reminders" | "birthday" | "birthdays" => Page::Calendar,
            "news" | "headlines" => Page::News,
            "map" | "maps" => Page::Map,
            "hobbies" | "hobby" | "guide" | "guides" | "store" => Page::Hobbies,
            "contacts" | "people" | "family" | "friends" | "helper" | "helpers" => Page::People,
            _ => return None,
        })
    })
}

const COMMON: &[&str] = &[
    "a", "about", "all", "an", "and", "any", "at", "can", "could", "did", "do", "find", "for", "from",
    "get", "has", "have", "help", "i", "i'd", "in", "is", "it", "like", "look", "me", "my", "need",
    "of", "on", "one", "open", "please", "save", "saved", "search", "see", "show", "some", "that",
    "the", "their", "them", "there", "this", "to", "understand", "view", "want", "was", "we", "where",
    "which", "will", "with", "would", "write", "wrote", "you",
];
const FILE_WORDS: &[&str] = &[
    "photo", "photos", "photograph", "photographs", "picture", "pictures", "letter", "letters",
    "document", "documents", "spreadsheet", "spreadsheets", "presentation", "presentations", "excel",
    "film", "films", "video", "videos", "music", "song", "songs",
    "word", "powerpoint", "slides", "slideshow", "today", "yesterday", "last", "week", "month",
    "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
];
const WEB_WORDS: &[&str] = &["website", "websites", "internet", "online", "web", "google", "browse", "safe", "safely", "where"];

/// What is left once the ordinary words of a request are taken away.
fn topic(words: &[String], also_ignore: &[&str]) -> String {
    let kept: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|word| !COMMON.contains(word) && !also_ignore.contains(word))
        .collect();
    kept.join(" ")
}

fn when(words: &[String], today: NaiveDate) -> Option<When> {
    let one = |day| Some(When { from: day, to: day });
    let has = |word: &str| words.iter().any(|w| w == word);
    let monday = today - Days::new(u64::from(today.weekday().num_days_from_monday()));
    if has("today") {
        return one(today);
    }
    if has("yesterday") {
        return one(today - Days::new(1));
    }
    if has("week") {
        return if has("last") {
            Some(When { from: monday - Days::new(7), to: monday - Days::new(1) })
        } else {
            Some(When { from: monday, to: today })
        };
    }
    if has("month") {
        let first = today.with_day(1)?;
        return if has("last") {
            let end = first - Days::new(1);
            Some(When { from: end.with_day(1)?, to: end })
        } else {
            Some(When { from: first, to: today })
        };
    }
    // "Last Tuesday" means the most recent one before today.
    let day = words.iter().find_map(|word| {
        (word.len() > 5 && word.ends_with("day")).then(|| word.parse::<Weekday>().ok())?
    })?;
    let back = (7 + today.weekday().num_days_from_monday() - day.num_days_from_monday()) % 7;
    one(today - Days::new(if back == 0 { 7 } else { u64::from(back) }))
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(text: &str) -> Intent {
        // A Wednesday.
        understand(text, NaiveDate::from_ymd_opt(2026, 12, 23).unwrap())
    }

    fn find(text: &str, kind: Option<Kind>) -> Intent {
        Intent::Find(Search { text: text.into(), kind, when: None })
    }

    #[test]
    fn a_yes_is_only_a_yes_when_that_is_all_that_was_said() {
        for yes in ["Yes please.", "yes", "Yeah, that's right", "Yes, thank you", "Okay.", "That’s right", "yes yes", "Remind me, please", "Yes, you can"] {
            assert_eq!(answer(yes), Some(Answer::Yes), "{yes}");
        }
        for no in ["No thank you", "no", "No, don't", "Never mind", "cancel that"] {
            assert_eq!(answer(no), Some(Answer::No), "{no}");
        }
        for change in ["Change it", "No, that's wrong", "that isn’t right"] {
            assert_eq!(answer(change), Some(Answer::Change), "{change}");
        }
        for unsure in ["yes but at nine", "No, on Tuesday"] {
            assert_eq!(answer(unsure), Some(Answer::Unsure), "{unsure}");
        }
        for other in ["thank you", "remind me to ring Susan at 3", "note this down", "yesterday", "what is the weather", "it is", ""] {
            assert_eq!(answer(other), None, "{other}");
        }
    }

    #[test]
    fn journeys_and_places_on_the_map() {
        let go = |how, to: &str| Intent::Journey(how, to.into());
        assert_eq!(ask("Directions to York Hospital, please"), go(Some(How::Drive), "york hospital"));
        assert_eq!(ask("How do I get to the railway station by bus?"), go(Some(How::Ride), "railway station"));
        assert_eq!(ask("I want to walk to the park"), go(Some(How::Walk), "park"));
        assert_eq!(ask("Plan a walk"), go(Some(How::Walk), ""));
        assert_eq!(ask("Plan a journey to Leeds"), go(Some(How::Drive), "leeds"));
        assert_eq!(ask("Where is Whitby on the map?"), go(None, "whitby"));
        for open in ["Open the map", "map", "Show me a map"] {
            assert_eq!(ask(open), Intent::Go(Page::Map), "{open}");
        }
        for other in ["How do I get to my email", "How do I get to my photos", "What is the best way to grow roses", "Find a website with train times", "Write a letter about the walk to school"] {
            assert!(!matches!(ask(other), Intent::Journey(..)), "{other}");
        }
    }

    #[test]
    fn requests_from_the_brief() {
        assert_eq!(ask("I want to look at my bank accounts."), Intent::Bank);
        assert_eq!(ask("Find me that photograph of my grandchildren."), find("grandchildren", Some(Kind::Photo)));
        assert_eq!(ask("Write a letter to the council."), Intent::NewLetter);
        assert_eq!(ask("Please turn the volume up"), Intent::Sound(Sound::Louder));
        use crate::guides::Guide;
        assert_eq!(ask("Find me a recipe for banana bread"), Intent::Guide(Guide::Cooking, "banana bread".into()));
        assert_eq!(ask("How do I grow tomatoes?"), Intent::Guide(Guide::Plants, "tomatoes".into()));
        assert_eq!(ask("Watch television"), Intent::Guide(Guide::Entertainment, String::new()));
        assert_eq!(ask("Watch YouTube"), Intent::Guide(Guide::Entertainment, "youtube".into()));
        assert!(!matches!(ask("Find the photo of the plant"), Intent::Guide(..)));
        assert_eq!(ask("My Wi-Fi has stopped"), Intent::Network);
        assert!(matches!(ask("Call Anna"), Intent::Call(_)));
        assert!(!matches!(ask("How do I find a letter from the phone company about my contract"), Intent::Call(_)));
        assert!(matches!(ask("Appointment at the dentist on Monday at 3pm"), Intent::Remember(_)));
        use crate::shopping::Shop;
        assert_eq!(ask("Open Amazon"), Intent::Shop(Some(Shop::Amazon)));
        assert_eq!(ask("I want to go shopping"), Intent::Shop(None));
        assert!(!matches!(ask("Open the Argos letter"), Intent::Shop(_)));
        assert!(!matches!(ask("How much have I spent at Tesco"), Intent::Shop(_)));
        assert_eq!(ask("Make a new spreadsheet"), Intent::NewWork(crate::office::Sort::Sheet));
        assert!(matches!(ask("Find my new spreadsheet"), Intent::Find(_) | Intent::Go(_)));
        assert_eq!(
            ask("Find a safe website where I can buy a replacement washing machine."),
            Intent::SearchWeb("buy replacement washing machine".into())
        );
        assert_eq!(ask("Show me how much money I have spent this month."), Intent::SpentThisMonth);
        assert_eq!(ask("Open my spreadsheet and help me understand it."), Intent::Go(Page::Spreadsheets));
        assert_eq!(ask("Where did I save my electricity bill?"), find("electricity bill", None));
        assert_eq!(ask("Show me all of my holiday photographs."), find("holiday", Some(Kind::Photo)));
        assert_eq!(ask("What was I doing?"), Intent::WhatWasIDoing);
        assert_eq!(ask("I need to write a letter to my energy provider because my bill is wrong"), Intent::NewLetter);
        let tuesday = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let Intent::Find(search) = ask("Find the letter I wrote last Tuesday.") else { panic!() };
        assert_eq!(search.when, Some(When { from: tuesday, to: tuesday }));
        assert_eq!((search.kind, search.text.as_str()), (Some(Kind::Document), ""));
    }

    #[test]
    fn everyday_requests() {
        assert_eq!(ask("open my photos"), Intent::Go(Page::Photos));
        assert_eq!(ask("help"), Intent::Go(Page::Help));
        assert_eq!(ask("Is this email a scam?"), Intent::Go(Page::Scam));
        assert_eq!(ask("open my files"), Intent::Go(Page::Files));
        assert_eq!(ask("make the text bigger"), Intent::TextSize { bigger: true });
        assert_eq!(ask("switch off the computer"), Intent::TurnOff);
        assert_eq!(ask("turn the computer off please"), Intent::TurnOff);
        assert_eq!(ask("go back to normal windows"), Intent::ReturnToWindows);
        assert_eq!(ask("go back to the normal desktop"), Intent::ReturnToWindows);
        assert_eq!(ask("what time is it"), Intent::WhatTime);
        assert_eq!(ask("go home"), Intent::Go(Page::Home));
        assert_eq!(ask("fzzt blorp"), Intent::Unknown);
        assert_eq!(ask("???"), Intent::Unknown);
    }

    #[test]
    fn only_clear_farewells_end_a_talk() {
        for yes in ["Goodbye.", "OK, thank you, bye bye", "Stop listening please.", "That's all, thanks"] {
            assert!(ends_talk(yes), "{yes}");
        }
        for no in ["Thank you", "Stop my newspaper", "How do I say goodbye in French?", ""] {
            assert!(!ends_talk(no), "{no}");
        }
        assert_eq!(ask("open my email"), Intent::Go(Page::Email));
    }

    #[test]
    fn switching_something_else_off_does_not_turn_off_the_computer() {
        assert_ne!(ask("how do I turn off the kitchen radio"), Intent::TurnOff);
    }

    #[test]
    fn music_is_asked_for_in_ordinary_words() {
        let play = |text: &str| match ask(text) {
            Intent::Play(playing) => Some(playing),
            _ => None,
        };
        assert_eq!(play("Play some music please"), Some(Playing::Some(String::new())));
        assert_eq!(play("play the hymns"), Some(Playing::Some("hymns".into())));
        assert_eq!(play("can you pause the film"), Some(Playing::Pause));
        assert_eq!(play("stop the music"), Some(Playing::Stop));
        assert_eq!(play("next song"), Some(Playing::Next));
        for other in ["play a game", "stop", "watch out for scams", "what was the next one about", "turn off the computer"] {
            assert_eq!(play(other), None, "{other}");
        }
        assert_eq!(ask("open my music"), Intent::Go(Page::Player));
    }

    #[test]
    fn a_day_and_a_time_go_in_the_calendar() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        match understand("dentist on Tuesday at 2:30", today) {
            Intent::Remember(event) => assert_eq!((event.title.to_lowercase().as_str(), event.date.to_string().as_str(), event.time.is_some()), ("dentist", "2026-12-29", true)),
            other => panic!("{other:?}"),
        }
        for text in ["what is on tomorrow at 3", "train times to Leeds tomorrow at 9", "dentist on Tuesday", "bus to town at 9"] {
            assert!(!matches!(understand(text, today), Intent::Remember(_)), "{text}");
        }
    }
}
