//! Things that are easy to forget: where something was put, whether the tablets
//! were ticked off, how an everyday job goes, and what somebody who comes to help
//! has to know. Also what day it is, in words. No screen, and no AI.

use crate::{
    calendar::{Calendar, Event, Sort, clock},
    intent::words,
};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};

// ---- What day it is -------------------------------------------------------

/// "morning", "afternoon", "evening" or "night". The small hours are the night
/// still, for somebody who has woken up and wonders.
pub fn part_of_day(time: NaiveTime) -> &'static str {
    match time.hour() {
        5..=11 => "morning",
        12..=16 => "afternoon",
        17..=20 => "evening",
        _ => "night",
    }
}

/// "It is Sunday afternoon", or that it is the middle of the night.
pub fn day_in_words(now: NaiveDateTime) -> String {
    if now.hour() < 5 { "It is the middle of the night".into() } else { format!("It is {} {}", now.format("%A"), part_of_day(now.time())) }
}

// ---- Where things are -----------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Thing {
    /// "keys".
    pub what: String,
    /// "in the blue bowl".
    pub place: String,
    pub when: NaiveDateTime,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Things(pub Vec<Thing>);

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum About {
    /// Something, and where it was put.
    Put(String, String),
    /// Where something is. Certain when only a thing that was put away can be meant.
    Where { what: String, certain: bool },
}

const PLACES: [&str; 16] = ["in", "on", "under", "behind", "inside", "beside", "by", "at", "near", "above", "below", "underneath", "next", "with", "between", "upstairs"];

fn plain(words: &[String]) -> String {
    let skip = ["my", "the", "a", "an", "our", "some", "those", "these", "please", "again", "down"];
    words.iter().filter(|word| !skip.contains(&word.as_str())).cloned().collect::<Vec<_>>().join(" ")
}

/// "I put my keys in the blue bowl" and "where did I put my keys?".
pub fn read(text: &str) -> Option<About> {
    let said = words(text);
    let skip = ["please", "can", "you", "tell", "me", "remember", "that", "i've", "i", "have", "just", "do", "know", "note", "companion"];
    let start = said.iter().position(|word| !skip.contains(&word.as_str()))?;
    let polite = &said[start..];
    let begins = |list: &[&str]| list.iter().map(|one| one.split(' ').count()).zip(list).find(|(count, one)| polite.len() > *count && polite[..*count].join(" ") == **one).map(|(count, _)| count);
    if said.len() > 24 {
        return None;
    }
    if let Some(count) = begins(&["where did i put", "where did i leave", "where have i put", "where have i left", "where do i keep", "where i put", "where i left"]) {
        let what = plain(&polite[count..]);
        return (!what.is_empty()).then_some(About::Where { what, certain: true });
    }
    if let Some(count) = begins(&["where are my", "where is my", "where's my", "where are the", "where is the", "where's the"]) {
        let what = plain(&polite[count..]);
        return (!what.is_empty()).then_some(About::Where { what, certain: false });
    }
    // Only when it is about oneself, or it was asked to be remembered.
    let mine = said[..start].iter().any(|word| word == "i" || word == "i've");
    let asked = said[..start].iter().any(|word| word == "remember" || word == "note");
    let rest = if mine && ["put", "left", "keep", "hid"].contains(&polite[0].as_str()) {
        &polite[1..]
    } else if asked && ["my", "the"].contains(&polite[0].as_str()) {
        polite
    } else {
        return None;
    };
    let at = rest.iter().position(|word| PLACES.contains(&word.as_str())).filter(|at| *at > 0)?;
    let is = ["is", "are"].contains(&rest[at - 1].as_str());
    if asked && !mine && !is {
        return None;
    }
    let what = plain(&rest[..at - usize::from(is)]);
    let place = rest[at..].join(" ");
    let place = place.trim_end_matches(" please");
    // "I put the kettle on" is not a place, and "I left it on the bus" says of what.
    (!what.is_empty() && !["it", "them", "that", "this"].contains(&what.as_str()) && (place.contains(' ') || place == "upstairs")).then(|| About::Put(what, place.to_owned()))
}

fn same(one: &str, other: &str) -> bool {
    let bare = |text: &str| words(text).iter().map(|word| if word.len() > 3 { word.trim_end_matches('s').to_owned() } else { word.clone() }).collect::<Vec<_>>();
    let (one, other) = (bare(one), bare(other));
    let (few, many) = if one.len() < other.len() { (&one, &other) } else { (&other, &one) };
    !few.is_empty() && few.iter().all(|word| many.contains(word))
}

impl Things {
    /// The newest place is the one that counts.
    pub fn put(&mut self, what: &str, place: &str, now: NaiveDateTime) {
        self.0.retain(|thing| !thing.what.eq_ignore_ascii_case(what.trim()));
        self.0.insert(0, Thing { what: what.trim().to_owned(), place: place.trim().to_owned(), when: now });
        self.0.truncate(200);
    }

    /// The very same words first, and otherwise the newest that is like it.
    pub fn find(&self, what: &str) -> Option<&Thing> {
        self.0.iter().find(|thing| thing.what.eq_ignore_ascii_case(what)).or_else(|| self.0.iter().find(|thing| same(&thing.what, what)))
    }
}

impl Thing {
    /// Says who said so and when, because it may have been moved since.
    pub fn said(&self, today: NaiveDate) -> String {
        let days = (today - self.when.date()).num_days();
        let when = match days {
            ..=0 => format!("today at {}", clock(self.when.time())),
            1 => "yesterday".into(),
            2..=6 => format!("on {}", self.when.format("%A")),
            _ => format!("on {}", self.when.format("%-d %B")),
        };
        format!("Your {}: {}. That is what you told me {when}.", self.what, self.place)
    }
}

// ---- Medicine -------------------------------------------------------------

/// Whether somebody is asking if they have had their medicine.
pub fn asks_about_medicine(text: &str) -> bool {
    let said = words(text);
    let has = |list: &[&str]| said.iter().any(|word| list.contains(&word.as_str()));
    let first = said.iter().find(|word| !["please", "tell", "me", "if", "companion"].contains(&word.as_str())).map(String::as_str);
    said.len() <= 14
        && matches!(first, Some("did" | "have" | "i" | "do" | "had"))
        && has(&["take", "taken", "had", "have", "took"])
        && has(&["medicine", "medicines", "medication", "tablet", "tablets", "pill", "pills", "inhaler", "insulin", "drops"])
        && has(&["i", "i've"])
        && (first != Some("i") || has(&["if", "whether", "forgotten", "remember", "sure"]))
}

/// Said with every answer that is not a clear yes.
pub const NOT_SURE: &str = "If you are not sure, don't take it again. Look at the packet or your pill box, or ask your pharmacist or NHS 111.";

/// What the ticks say about today. A tick is only what was pressed, never proof.
pub fn medicine_today(calendar: &Calendar, now: NaiveDateTime) -> String {
    let today = now.date();
    let all: Vec<&Event> = calendar.on(today).into_iter().filter(|event| event.sort == Sort::Medicine).collect();
    if all.is_empty() {
        return format!("I can't tell. There is no medicine in your calendar for today. {NOT_SURE}");
    }
    let named = |event: &Event| event.time.map_or_else(|| format!("“{}”", event.title), |time| format!("“{}” for {}", event.title, clock(time)));
    let list = |events: Vec<String>| match events.as_slice() {
        [most @ .., last] if !most.is_empty() => format!("{} and {last}", most.join(", ")),
        _ => events.concat(),
    };
    let ticked: Vec<String> = all.iter().filter(|event| event.done.contains(&today)).map(|event| match event.ticked.get(&today) {
        Some(at) => format!("{} at {}", named(event), clock(*at)),
        None => named(event),
    }).collect();
    let (late, later): (Vec<&Event>, Vec<&Event>) = all.iter().copied().filter(|event| !event.done.contains(&today)).partition(|event| event.time.is_none_or(|time| time <= now.time()));
    let mut said = Vec::new();
    if !ticked.is_empty() {
        said.push(format!("You ticked off {}.", list(ticked)));
    }
    if !late.is_empty() {
        said.push(format!("You have not ticked off {}. That may only mean it was not ticked. {NOT_SURE}", list(late.into_iter().map(named).collect())));
    }
    if !later.is_empty() {
        said.push(format!("Still to come today: {}.", list(later.into_iter().map(named).collect())));
    }
    said.join(" ")
}

// ---- Everyday jobs, one step at a time ------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Job {
    pub name: String,
    pub steps: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Jobs(pub Vec<Job>);

impl Default for Jobs {
    fn default() -> Self {
        let job = |name: &str, steps: &[&str]| Job { name: name.into(), steps: steps.iter().map(|step| (*step).to_owned()).collect() };
        Self(vec![
            job("Going out", &["Is the cooker off?", "Do you have your keys?", "Do you have your phone, and your purse or wallet?", "Put on your coat and shoes.", "Lock the door behind you."]),
            job("Going to bed", &["Is the cooker off?", "Lock the front door and the back door.", "Close the windows downstairs.", "Put your phone where you can reach it from bed.", "Turn off the lights."]),
            job("Making a cup of tea", &["Put water in the kettle and switch it on.", "Get a cup, and put a tea bag in it.", "When the kettle clicks off, pour the water in slowly. It is very hot.", "Wait three minutes, then take the tea bag out.", "Add milk if you like it."]),
        ])
    }
}

impl Job {
    /// One step on each line, as it is typed.
    pub fn read(name: &str, typed: &str) -> Option<Self> {
        let steps: Vec<String> = typed.lines().map(|line| line.trim().to_owned()).filter(|line| !line.is_empty()).take(40).collect();
        (!name.trim().is_empty() && !steps.is_empty()).then(|| Self { name: name.trim().to_owned(), steps })
    }
}

// ---- For whoever comes to help --------------------------------------------

/// What an ambulance crew or a neighbour would ask first.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct Card {
    pub name: String,
    pub born: String,
    pub address: String,
    /// How to get in, such as a key safe. Not its number.
    pub getting_in: String,
    pub illnesses: String,
    pub allergies: String,
    pub medicines: String,
    pub doctor: String,
    /// Such as "I am deaf" or "I have dementia".
    pub know: String,
}

impl Card {
    /// What each part is called, in the order it would be asked for.
    pub fn parts(&self) -> [(&'static str, &str); 9] {
        [("Name", &self.name), ("Address", &self.address), ("Getting in", &self.getting_in), ("Please know", &self.know), ("Allergies", &self.allergies), ("Illnesses", &self.illnesses), ("Medicines", &self.medicines), ("Born", &self.born), ("Doctor", &self.doctor)]
    }

    pub fn is_empty(&self) -> bool {
        self.parts().iter().all(|(_, text)| text.trim().is_empty())
    }

    pub fn filled(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.parts().into_iter().filter(|(_, text)| !text.trim().is_empty())
    }

    /// To be read out to whoever has answered the telephone.
    pub fn said(&self) -> String {
        self.filled().map(|(what, text)| format!("{what}: {}.", text.trim().trim_end_matches('.'))).collect::<Vec<_>>().join(" ")
    }
}

/// Short and urgent. "Help me write a letter" is not.
pub fn needs_help_now(text: &str) -> bool {
    let said = words(text).join(" ");
    let said = said.trim_start_matches("please ").trim_end_matches(" please");
    ["help now", "help me now", "i need help now", "emergency", "it is an emergency", "it's an emergency", "this is an emergency", "call 999", "ring 999", "dial 999", "999", "ambulance", "call an ambulance", "ring for an ambulance", "i need an ambulance", "i have fallen", "i've fallen", "i fell over", "i have fallen over", "i've fallen over", "i can't get up", "i can't breathe", "i cannot breathe", "i have chest pain", "my chest hurts"].contains(&said)
}

/// Whether somebody wants help to talk with a person who is there.
pub fn wants_to_talk_with_somebody(text: &str) -> bool {
    let said = format!(" {} ", words(text).join(" "));
    words(text).len() <= 10
        && ["write down what people say", "write down what they say", "write down what is said", "what are they saying", "what are people saying", "speak for me", "say something for me", "talk for me", "i can't hear them", "i can't hear people", "show my words"].iter().any(|one| said.contains(&format!(" {one} ")))
}

/// What is offered to be said with one press. All of it can be changed.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Phrases(pub Vec<String>);

impl Default for Phrases {
    fn default() -> Self {
        Self(["Yes", "No", "Thank you", "Please wait. I need a moment", "Please say that again, slowly", "I can't hear well. Please face me when you speak", "I find it hard to speak. I am using this to talk", "I need the toilet", "I would like a drink", "I am in pain", "Please ring my family"].map(String::from).to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Repeat;

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(hour, minute, 0).unwrap()
    }

    #[test]
    fn the_day_is_said_in_words() {
        assert_eq!(day_in_words(at(27, 14, 0)), "It is Sunday afternoon");
        assert_eq!(day_in_words(at(27, 22, 0)), "It is Sunday night");
        assert_eq!(day_in_words(at(28, 3, 0)), "It is the middle of the night");
    }

    #[test]
    fn where_things_were_put() {
        let put = |text: &str| match read(text) {
            Some(About::Put(what, place)) => Some((what, place)),
            _ => None,
        };
        let is = |what: &str, place: &str| Some((what.to_owned(), place.to_owned()));
        assert_eq!(put("I put my keys in the blue bowl"), is("keys", "in the blue bowl"));
        assert_eq!(put("I've left my reading glasses next to the bed, please"), is("reading glasses", "next to the bed"));
        assert_eq!(put("Please remember that my passport is in the top drawer"), is("passport", "in the top drawer"));
        assert_eq!(put("I keep the spare key under the pot"), is("spare key", "under the pot"));
        for other in ["I put the kettle on", "I left it on the bus", "put the letter in the file", "remind me to put the bins out on Monday", "my son is in hospital", "write a letter to the council", "remember my mother in your prayers", "I have a letter in the post"] {
            assert_eq!(put(other), None, "{other}");
        }
        assert_eq!(read("Where did I put my keys?"), Some(About::Where { what: "keys".into(), certain: true }));
        assert_eq!(read("where are my glasses"), Some(About::Where { what: "glasses".into(), certain: false }));
        assert_eq!(read(""), None);
        assert_eq!(read("I"), None);
        let mut things = Things::default();
        things.put("reading glasses", "next to the bed", at(24, 9, 0));
        things.put("keys", "in the blue bowl", at(26, 9, 0));
        things.put("keys", "in my coat", at(27, 9, 5));
        assert_eq!(things.0.len(), 2);
        assert_eq!(things.find("key").unwrap().said(at(27, 12, 0).date()), "Your keys: in my coat. That is what you told me today at 9:05 AM.");
        assert!(things.find("glasses").unwrap().said(at(27, 12, 0).date()).contains("on Thursday"));
        assert!(things.find("passport").is_none());
    }

    #[test]
    fn a_tick_is_never_called_proof() {
        for asked in ["Did I take my tablets?", "have I had my medicine today", "I can't remember if I took my pills", "have I taken my tablets this morning"] {
            assert!(asks_about_medicine(asked), "{asked}");
        }
        for other in ["remind me to take my tablets at 9", "did I pay the bill", "I take my tablets at 9", "what are tablets"] {
            assert!(!asks_about_medicine(other), "{other}");
        }
        let mut calendar = Calendar::default();
        assert!(medicine_today(&calendar, at(27, 10, 0)).contains("don't take it again"));
        for (id, title, hour) in [(1, "White tablet", 9), (2, "Blue tablet", 21)] {
            calendar.events.push(Event { id, sort: Sort::Medicine, title: title.into(), repeat: Repeat::Daily, time: NaiveTime::from_hms_opt(hour, 0, 0), ..Event::new(at(1, 0, 0).date()) });
        }
        let said = medicine_today(&calendar, at(27, 10, 0));
        assert!(said.contains("not ticked off “White tablet” for 9:00 AM") && said.contains(NOT_SURE) && said.contains("Still to come today: “Blue tablet”"), "{said}");
        calendar.events[0].done.insert(at(27, 0, 0).date());
        calendar.events[0].ticked.insert(at(27, 0, 0).date(), NaiveTime::from_hms_opt(9, 10, 0).unwrap());
        let said = medicine_today(&calendar, at(27, 10, 0));
        assert!(said.starts_with("You ticked off “White tablet” for 9:00 AM at 9:10 AM.") && !said.contains(NOT_SURE), "{said}");
    }

    #[test]
    fn only_urgent_words_open_the_card() {
        assert!(needs_help_now("Help me now!") && needs_help_now("I've fallen over") && needs_help_now("please call an ambulance"));
        assert!(!needs_help_now("help me write a letter") && !needs_help_now("help") && !needs_help_now("the ambulance museum"));
        assert!(wants_to_talk_with_somebody("Can you write down what people say?"));
        let card = Card { name: "Margaret".into(), allergies: "Penicillin.".into(), ..Card::default() };
        assert_eq!(card.said(), "Name: Margaret. Allergies: Penicillin.");
        assert_eq!(Job::read(" Bins ", "\nTake them out\n\n Close the gate \n").unwrap().steps.len(), 2);
        assert_eq!(Job::read("Bins", " \n"), None);
    }
}
