//! Appointments, birthdays and medicine, and when to give a reminder.

use crate::people::People;
use chrono::{Datelike, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    #[default]
    Appointment,
    Birthday,
    Medicine,
    ToDo,
}

impl Sort {
    pub const ALL: [Self; 4] = [Self::Appointment, Self::Birthday, Self::Medicine, Self::ToDo];

    pub fn name(self) -> &'static str {
        match self {
            Self::Appointment => "Appointment",
            Self::Birthday => "Birthday",
            Self::Medicine => "Medicine",
            Self::ToDo => "Something to do",
        }
    }

    /// The word on the button when it is over and done with.
    pub fn done(self) -> &'static str {
        match self {
            Self::Medicine => "I have taken it",
            Self::ToDo => "I have done it",
            _ => "Thank you",
        }
    }

    /// Whether it can be ticked off for each day.
    pub fn is_ticked(self) -> bool {
        matches!(self, Self::Medicine | Self::ToDo)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Repeat {
    #[default]
    Never,
    Daily,
    Weekly,
    Fortnightly,
    Monthly,
    Yearly,
}

impl Repeat {
    pub const ALL: [Self; 6] = [Self::Never, Self::Daily, Self::Weekly, Self::Fortnightly, Self::Monthly, Self::Yearly];

    pub fn name(self) -> &'static str {
        match self {
            Self::Never => "Just once",
            Self::Daily => "Every day",
            Self::Weekly => "Every week",
            Self::Fortnightly => "Every two weeks",
            Self::Monthly => "Every month",
            Self::Yearly => "Every year",
        }
    }
}

/// When to say something about it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Warn {
    Never,
    #[default]
    AtTheTime,
    HalfAnHour,
    TwoHours,
    DayBefore,
}

impl Warn {
    pub const ALL: [Self; 5] = [Self::Never, Self::AtTheTime, Self::HalfAnHour, Self::TwoHours, Self::DayBefore];

    pub fn name(self) -> &'static str {
        match self {
            Self::Never => "Don't remind me",
            Self::AtTheTime => "At the time",
            Self::HalfAnHour => "Half an hour before",
            Self::TwoHours => "Two hours before",
            Self::DayBefore => "The day before",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Event {
    pub id: u64,
    #[serde(default)]
    pub sort: Sort,
    pub title: String,
    pub date: NaiveDate,
    #[serde(default)]
    pub time: Option<NaiveTime>,
    #[serde(default)]
    pub repeat: Repeat,
    #[serde(default)]
    pub warn: Warn,
    #[serde(default)]
    pub note: String,
    /// The days it was ticked off.
    #[serde(default)]
    pub done: BTreeSet<NaiveDate>,
    /// When on that day it was ticked off.
    #[serde(default)]
    pub ticked: BTreeMap<NaiveDate, NaiveTime>,
    /// Days it was taken out of, when only that one was removed.
    #[serde(default)]
    pub not_on: BTreeSet<NaiveDate>,
    /// The contact whose birthday it is. It follows what is kept about them.
    #[serde(default)]
    pub birthday_of: Option<u64>,
    /// The contacts it is with.
    #[serde(default)]
    pub with: Vec<u64>,
}

/// Things without a time are mentioned in the morning.
const MORNING: NaiveTime = NaiveTime::from_hms_opt(9, 0, 0).unwrap();

impl Event {
    pub fn new(date: NaiveDate) -> Self {
        Self { id: 0, sort: Sort::default(), title: String::new(), date, time: None, repeat: Repeat::Never, warn: Warn::default(), note: String::new(), done: BTreeSet::new(), ticked: BTreeMap::new(), not_on: BTreeSet::new(), birthday_of: None, with: Vec::new() }
    }

    pub fn is_on(&self, date: NaiveDate) -> bool {
        if date < self.date || self.not_on.contains(&date) {
            return false;
        }
        let days = (date - self.date).num_days();
        // The 31st is the last day of a shorter month, and 29 February the 28th.
        let same_day = || date.day() == self.date.day() || self.date.day() > date.day() && date.succ_opt().is_some_and(|next| next.month() != date.month());
        match self.repeat {
            Repeat::Never => days == 0,
            Repeat::Daily => true,
            Repeat::Weekly => days % 7 == 0,
            Repeat::Fortnightly => days % 14 == 0,
            Repeat::Monthly => same_day(),
            Repeat::Yearly => date.month() == self.date.month() && same_day(),
        }
    }

    /// When to say something about the one on this day.
    pub fn warns_at(&self, date: NaiveDate) -> Option<NaiveDateTime> {
        let at = date.and_time(self.time.unwrap_or(MORNING));
        match self.warn {
            Warn::Never => None,
            Warn::AtTheTime => Some(at),
            Warn::HalfAnHour => Some(at - Duration::minutes(30)),
            Warn::TwoHours => Some(at - Duration::hours(2)),
            Warn::DayBefore => Some(at - Duration::days(1)),
        }
    }

    /// "2:30 PM: Dentist".
    pub fn line(&self) -> String {
        self.time.map_or_else(|| self.title.clone(), |time| format!("{}: {}", clock(time), self.title))
    }
}

pub fn clock(time: NaiveTime) -> String {
    time.format("%-I:%M %p").to_string()
}

/// "today", "tomorrow", "on Tuesday" or "on Tuesday 5 January".
pub fn day_said(date: NaiveDate, today: NaiveDate) -> String {
    match (date - today).num_days() {
        0 => "today".into(),
        1 => "tomorrow".into(),
        2..=6 => format!("on {}", date.format("%A")),
        _ => format!("on {}", date.format("%A %-d %B")),
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Calendar {
    pub events: Vec<Event>,
    /// Reminders up to here have been given.
    pub reminded: Option<NaiveDateTime>,
    /// "In ten minutes": which one, the day it is on, and when to say it again.
    pub later: Vec<(u64, NaiveDate, NaiveDateTime)>,
}

impl Calendar {
    /// Adds it, or changes the one with the same id. Returns its id.
    pub fn keep(&mut self, mut event: Event) -> u64 {
        if let Some(old) = self.events.iter_mut().find(|old| old.id == event.id && event.id != 0) {
            let id = event.id;
            *old = event;
            return id;
        }
        event.id = self.events.iter().map(|event| event.id).max().unwrap_or(0) + 1;
        self.events.push(event);
        self.events.last().map_or(0, |event| event.id)
    }

    pub fn remove(&mut self, id: u64) {
        self.events.retain(|event| event.id != id);
        self.later.retain(|later| later.0 != id);
    }

    /// Puts the birthdays of the contacts in, and takes out those of anybody who
    /// has gone. One that was typed in before is used, and not put in twice.
    /// Returns whether anything changed.
    pub fn follow(&mut self, people: &People) -> bool {
        let before = self.events.clone();
        for person in people.living() {
            let Some((born, first)) = person.born.and_then(|born| Some((born, born.first()?))) else { continue };
            let named = |event: &Event| {
                let title = crate::intent::words(&event.title);
                let name = crate::intent::words(person.first_name());
                !name.is_empty() && name.iter().all(|name| title.iter().any(|word| word.trim_end_matches("'s").trim_end_matches("’s") == name))
            };
            let same_day = |event: &Event| (event.date.day(), event.date.month()) == (born.day, born.month);
            let at = self.events.iter().position(|event| event.birthday_of == Some(person.id)).or_else(|| self.events.iter().position(|event| event.birthday_of.is_none() && event.sort == Sort::Birthday && same_day(event) && named(event)));
            let mut event = at.map_or_else(|| Event { sort: Sort::Birthday, repeat: Repeat::Yearly, warn: Warn::DayBefore, ..Event::new(first) }, |at| self.events[at].clone());
            if !same_day(&event) {
                event.done.clear();
                event.not_on.clear();
            }
            event.title = format!("{}'s birthday", person.name);
            (event.date, event.repeat, event.birthday_of) = (first, Repeat::Yearly, Some(person.id));
            self.keep(event);
        }
        let gone: Vec<u64> = self.events.iter().filter(|event| event.birthday_of.is_some_and(|id| people.get(id).is_none_or(|person| person.born.is_none() || !person.is_living()))).map(|event| event.id).collect();
        gone.into_iter().for_each(|id| self.remove(id));
        for event in &mut self.events {
            event.with.retain(|id| people.get(*id).is_some());
        }
        self.events != before
    }

    pub fn get(&self, id: u64) -> Option<&Event> {
        self.events.iter().find(|event| event.id == id)
    }

    /// In the order they happen. Those without a time come first.
    pub fn on(&self, date: NaiveDate) -> Vec<&Event> {
        let mut found: Vec<&Event> = self.events.iter().filter(|event| event.is_on(date)).collect();
        found.sort_by(|a, b| (a.time, &a.title).cmp(&(b.time, &b.title)));
        found
    }

    /// What is still to come, from now on.
    pub fn coming(&self, now: NaiveDateTime, days: u64, most: usize) -> Vec<(NaiveDate, &Event)> {
        let first = now.date();
        let all = (0..days).filter_map(|ahead| first.checked_add_days(Days::new(ahead))).flat_map(|date| self.on(date).into_iter().map(move |event| (date, event)));
        let still = |(date, event): &(NaiveDate, &Event)| {
            let over = *date == first && event.time.is_some_and(|time| time + Duration::minutes(15) < now.time() && time < NaiveTime::from_hms_opt(23, 44, 0).unwrap_or(time));
            !event.done.contains(date) && (!over || event.sort.is_ticked())
        };
        all.filter(still).take(most).collect()
    }

    /// The reminders that have come due since the last time this was asked.
    /// Anything missed while the computer was off is still given for half a day.
    pub fn due(&mut self, now: NaiveDateTime) -> Vec<(u64, NaiveDate)> {
        let from = self.reminded.unwrap_or(now - Duration::minutes(1)).max(now - Duration::hours(12));
        self.reminded = Some(now);
        let mut found: Vec<(NaiveDateTime, u64, NaiveDate)> = Vec::new();
        let first = now.date() - Duration::days(1);
        for date in (0..3).filter_map(|ahead| first.checked_add_days(Days::new(ahead))) {
            for event in self.events.iter().filter(|event| event.is_on(date) && !event.done.contains(&date)) {
                if let Some(at) = event.warns_at(date).filter(|at| *at > from && *at <= now) {
                    found.push((at, event.id, date));
                }
            }
        }
        let later = std::mem::take(&mut self.later);
        let (ready, wait) = later.into_iter().partition(|(_, _, at)| *at <= now);
        self.later = wait;
        let ready: Vec<_> = ready;
        found.extend(ready.into_iter().filter(|(id, ..)| self.get(*id).is_some()).map(|(id, date, at)| (at, id, date)));
        found.sort();
        found.dedup_by_key(|found| (found.1, found.2));
        found.into_iter().map(|(_, id, date)| (id, date)).collect()
    }
}

/// Reads a time however it is typed: "2:30 pm", "14.30", "3pm", "noon". A bare
/// "3" is taken to be in the afternoon, because few things are at 3 at night.
pub fn read_time(typed: &str) -> Option<NaiveTime> {
    let typed = typed.trim().to_lowercase().replace("o'clock", "").replace("a.m.", "am").replace("p.m.", "pm");
    match typed.trim() {
        "noon" | "midday" | "lunchtime" => return NaiveTime::from_hms_opt(12, 0, 0),
        "midnight" => return NaiveTime::from_hms_opt(0, 0, 0),
        _ => {}
    }
    let spoken = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    if let Some(index) = spoken.iter().position(|word| *word == typed.trim()) {
        return read_time(&(index + 1).to_string());
    }
    let morning = typed.ends_with("am");
    let evening = typed.ends_with("pm");
    let numbers = typed.trim_end_matches("am").trim_end_matches("pm").trim();
    let mut parts = numbers.split([':', '.']);
    let hour: u32 = parts.next()?.trim().parse().ok()?;
    let written = parts.next();
    let minute: u32 = match written {
        Some(text) if text.len() == 2 => text.parse().ok()?,
        Some(_) => return None,
        None => 0,
    };
    if parts.next().is_some() || (morning || evening) && !(1..=12).contains(&hour) {
        return None;
    }
    let hour = match hour {
        12 if morning => 0,
        12 => 12,
        _ if evening => hour + 12,
        // "07:30" is written out, and so is in the morning.
        1..=6 if !morning && !numbers.starts_with('0') => hour + 12,
        _ => hour,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
pub(crate) const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// Reads "remind me to ring Susan tomorrow at 3" or "dentist on Tuesday 2:30pm".
/// Whatever is not a day or a time is what it is about. The user always sees
/// what was understood before it is kept.
pub fn read(text: &str, today: NaiveDate) -> Option<Event> {
    let mut words: Vec<String> = text.split_whitespace().map(|word| word.trim_matches([',', '!', '?']).trim_end_matches('.').to_owned()).filter(|word| !word.is_empty()).collect();
    let mut event = Event::new(today);
    let mut has_day = false;
    let lower = |words: &[String], at: usize| words.get(at).map(|word| word.to_lowercase()).unwrap_or_default();
    // Asking for a reminder is not part of what it is about.
    let starts: [&[&str]; 8] = [&["please"], &["can", "you"], &["could", "you"], &["remind", "me", "to"], &["remind", "me", "about"], &["remind", "me"], &["add"], &["put"]];
    let mut asked = false;
    while let Some(start) = starts.iter().find(|start| start.iter().enumerate().all(|(at, word)| lower(&words, at) == *word)) {
        asked |= start[0] == "remind";
        words.drain(..start.len());
    }
    let mut at = 0;
    while at < words.len() {
        let word = lower(&words, at);
        let next = lower(&words, at + 1);
        // How many words are used up here.
        let mut used = 0;
        let day_of = |word: &str| DAYS.iter().position(|day| *day == word.trim_end_matches("'s") || word.len() >= 3 && word.len() <= 4 && day.starts_with(word));
        let weekday = |index: usize| {
            let ahead = (index as i64 - i64::from(today.weekday().num_days_from_monday())).rem_euclid(7);
            today + Duration::days(if ahead == 0 { 7 } else { ahead })
        };
        if word == "today" || word == "tonight" {
            (event.date, has_day, used) = (today, true, 1);
        } else if word == "tomorrow" {
            (event.date, has_day, used) = (today + Duration::days(1), true, 1);
        } else if matches!(word.as_str(), "every" | "each") {
            let repeat = match next.as_str() {
                "day" | "morning" | "evening" | "night" => Some(Repeat::Daily),
                "week" => Some(Repeat::Weekly),
                "month" => Some(Repeat::Monthly),
                "year" => Some(Repeat::Yearly),
                _ => None,
            };
            if let Some(repeat) = repeat {
                (event.repeat, used) = (repeat, 2);
            } else if let Some(index) = day_of(next.trim_end_matches('s')) {
                (event.repeat, event.date, has_day, used) = (Repeat::Weekly, weekday(index), true, 2);
            }
        } else if let Some(index) = day_of(&word).filter(|_| word != "sun" && word != "sat" && word != "wed" && word != "mon" || at > 0) {
            (event.date, has_day, used) = (weekday(index), true, 1);
        } else if let Some((date, count)) = date_at(&words, at, today) {
            (event.date, has_day, used) = (date, true, count);
        } else if word == "half" && next == "past" {
            if let Some(time) = read_time(&lower(&words, at + 2)) {
                (event.time, used) = (Some(time + Duration::minutes(30)), 3);
            }
        } else if word == "at" || word.contains([':']) || word.ends_with("am") || word.ends_with("pm") || matches!(word.as_str(), "noon" | "midday" | "midnight") {
            let start = usize::from(word == "at");
            let first = lower(&words, at + start);
            let second = lower(&words, at + start + 1);
            if first == "half" && second == "past" {
                if let Some(time) = read_time(&lower(&words, at + start + 2)) {
                    (event.time, used) = (Some(time + Duration::minutes(30)), start + 3);
                }
            } else if matches!(second.as_str(), "am" | "pm" | "o'clock") {
                event.time = read_time(&format!("{first}{second}"));
                used = if event.time.is_some() { start + 2 } else { 0 };
            } else if let Some(time) = read_time(&first) {
                (event.time, used) = (Some(time), start + 1);
            }
        }
        if used > 0 {
            words.drain(at..(at + used).min(words.len()));
            // "on", "next" and "this" went with the day.
            while at > 0 && matches!(lower(&words, at - 1).as_str(), "on" | "next" | "this" | "for" | "from") {
                at -= 1;
                words.remove(at);
            }
        } else {
            at += 1;
        }
    }
    if words.is_empty() || !(asked || has_day || event.time.is_some()) {
        return None;
    }
    let title = words.join(" ");
    let small = title.to_lowercase();
    let has = |options: &[&str]| crate::intent::words(&small).iter().any(|word| options.contains(&word.as_str()));
    event.sort = if small.contains("birthday") {
        Sort::Birthday
    } else if has(&["tablet", "tablets", "pill", "pills", "medicine", "medication", "insulin", "inhaler", "eye", "drops"]) && !has(&["appointment", "hospital", "test"]) {
        Sort::Medicine
    } else if asked {
        Sort::ToDo
    } else {
        Sort::Appointment
    };
    if event.sort == Sort::Birthday {
        event.repeat = Repeat::Yearly;
    }
    let mut letters = title.chars();
    event.title = letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default();
    Some(event)
}

/// "5 January", "January 5th", "5/1" or "5/1/2027". Always the next one.
fn date_at(words: &[String], at: usize, today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let word = words.get(at)?.to_lowercase();
    let next = words.get(at + 1).map(|word| word.to_lowercase()).unwrap_or_default();
    let day = |word: &str| word.trim_end_matches(["st", "nd", "rd", "th"].as_slice().iter().find(|end| word.ends_with(**end)).copied().unwrap_or("~")).parse::<u32>().ok();
    let month = |word: &str| MONTHS.iter().position(|month| *month == word || word.len() == 3 && month.starts_with(word)).map(|index| index as u32 + 1);
    let coming = |day: u32, month: u32| {
        let this = NaiveDate::from_ymd_opt(today.year(), month, day);
        this.filter(|date| *date >= today).or_else(|| (1..=8).find_map(|ahead| NaiveDate::from_ymd_opt(today.year() + ahead, month, day)))
    };
    if let Some(parts) = word.split('/').map(|part| part.parse::<i32>().ok()).collect::<Option<Vec<_>>>().filter(|parts| parts.len() > 1) {
        let date = match parts[..] {
            [day, month] => coming(u32::try_from(day).ok()?, u32::try_from(month).ok()?),
            [day, month, year] => NaiveDate::from_ymd_opt(if year < 100 { year + 2000 } else { year }, u32::try_from(month).ok()?, u32::try_from(day).ok()?),
            _ => None,
        };
        return date.map(|date| (date, 1));
    }
    if let (Some(day), Some(month)) = (day(&word), month(&next)) {
        return coming(day, month).map(|date| (date, 2));
    }
    if let (Some(month), Some(day)) = (month(&word), day(&next)) {
        return coming(day, month).map(|date| (date, 2));
    }
    None
}

/// A time to start from when somebody presses the arrows.
pub fn step(time: Option<NaiveTime>, minutes: i64) -> NaiveTime {
    let time = time.unwrap_or(MORNING);
    let total = (i64::from(time.hour() * 60 + time.minute()) + minutes).rem_euclid(24 * 60) as u32;
    NaiveTime::from_hms_opt(total / 60, total % 60, 0).unwrap_or(MORNING)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn time(hour: u32, minute: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
    }

    #[test]
    fn repeats_fall_on_the_right_days() {
        let on = |repeat, start: NaiveDate, date: NaiveDate| Event { repeat, ..Event::new(start) }.is_on(date);
        assert!(on(Repeat::Weekly, day(2026, 12, 24), day(2027, 1, 7)) && !on(Repeat::Weekly, day(2026, 12, 24), day(2026, 12, 17)));
        assert!(!on(Repeat::Fortnightly, day(2026, 12, 24), day(2026, 12, 31)) && on(Repeat::Fortnightly, day(2026, 12, 24), day(2027, 1, 7)));
        assert!(on(Repeat::Monthly, day(2026, 1, 31), day(2026, 2, 28)) && !on(Repeat::Monthly, day(2026, 1, 31), day(2026, 3, 30)));
        assert!(on(Repeat::Yearly, day(2024, 2, 29), day(2025, 2, 28)) && !on(Repeat::Yearly, day(2024, 2, 29), day(2028, 2, 28)));
    }

    #[test]
    fn reminders_come_once_and_missed_ones_are_still_given() {
        let mut calendar = Calendar::default();
        let today = day(2026, 12, 24);
        let tablets = calendar.keep(Event { sort: Sort::Medicine, title: "Tablets".into(), time: Some(time(8, 0)), repeat: Repeat::Daily, ..Event::new(today) });
        let dentist = calendar.keep(Event { title: "Dentist".into(), time: Some(time(10, 0)), warn: Warn::DayBefore, ..Event::new(today + Duration::days(1)) });
        assert_eq!(calendar.due(today.and_time(time(7, 59))), []);
        assert_eq!(calendar.due(today.and_time(time(8, 0))), [(tablets, today)]);
        assert_eq!(calendar.due(today.and_time(time(8, 1))), []);
        calendar.later.push((tablets, today, today.and_time(time(8, 11))));
        assert_eq!(calendar.due(today.and_time(time(8, 11))), [(tablets, today)]);
        // Switched off until the next morning at half past nine.
        let next = today + Duration::days(1);
        assert_eq!(calendar.due(next.and_time(time(9, 30))), [(tablets, next)], "the dentist reminder is a day old");
        calendar.reminded = Some(today.and_time(time(9, 0)));
        assert_eq!(calendar.due(today.and_time(time(12, 0))), [(dentist, next)]);
        // Taken already, so nothing is said.
        calendar.events[0].done.insert(next + Duration::days(1));
        assert_eq!(calendar.due((next + Duration::days(1)).and_time(time(8, 5))), []);
    }

    #[test]
    fn what_is_coming_is_in_order_and_leaves_out_what_is_over() {
        let mut calendar = Calendar::default();
        let today = day(2026, 12, 24);
        calendar.keep(Event { title: "Lunch".into(), time: Some(time(12, 30)), ..Event::new(today) });
        calendar.keep(Event { title: "Choir".into(), time: Some(time(19, 0)), ..Event::new(today) });
        calendar.keep(Event { title: "Tablets".into(), sort: Sort::Medicine, time: Some(time(8, 0)), ..Event::new(today) });
        calendar.keep(Event { title: "Susan".into(), sort: Sort::Birthday, ..Event::new(today + Duration::days(1)) });
        let names = |calendar: &Calendar| calendar.coming(today.and_time(time(15, 0)), 3, 9).iter().map(|(_, event)| event.title.clone()).collect::<Vec<_>>();
        assert_eq!(names(&calendar), ["Tablets", "Choir", "Susan"], "medicine stays until it is ticked");
        calendar.events[2].done.insert(today);
        assert_eq!(names(&calendar), ["Choir", "Susan"]);
    }

    #[test]
    fn times_are_read_however_they_are_typed() {
        for (typed, right) in [("2:30 pm", time(14, 30)), ("14.30", time(14, 30)), ("3", time(15, 0)), ("3am", time(3, 0)), ("07:30", time(7, 30)), ("9", time(9, 0)), ("12 am", time(0, 0)), ("noon", time(12, 0)), ("5 o'clock", time(17, 0))] {
            assert_eq!(read_time(typed), Some(right), "{typed}");
        }
        assert!(["", "25:00", "2:3", "13pm", "soon"].iter().all(|typed| read_time(typed).is_none()));
    }

    #[test]
    fn ordinary_sentences_become_events() {
        let today = day(2026, 12, 24); // a Thursday
        let read = |text: &str| read(text, today).unwrap_or_else(|| panic!("{text}"));
        let one = read("Remind me to ring Susan tomorrow at 3");
        assert_eq!((one.title.as_str(), one.date, one.time, one.sort), ("Ring Susan", day(2026, 12, 25), Some(time(15, 0)), Sort::ToDo));
        let one = read("dentist on Tuesday at 2:30pm");
        assert_eq!((one.title.as_str(), one.date, one.time, one.sort), ("Dentist", day(2026, 12, 29), Some(time(14, 30)), Sort::Appointment));
        let one = read("Susan's birthday 5th March");
        assert_eq!((one.title.as_str(), one.date, one.repeat), ("Susan's birthday", day(2027, 3, 5), Repeat::Yearly));
        let one = read("remind me to take my tablets every day at 8 am");
        assert_eq!((one.title.as_str(), one.time, one.repeat, one.sort), ("Take my tablets", Some(time(8, 0)), Repeat::Daily, Sort::Medicine));
        let one = read("bins every Monday");
        assert_eq!((one.title.as_str(), one.date, one.repeat), ("Bins", day(2026, 12, 28), Repeat::Weekly));
        let one = read("Eye test 14/1 half past ten");
        assert_eq!((one.date, one.title.as_str(), one.time), (day(2027, 1, 14), "Eye test", Some(time(10, 30))));
        assert!(super::read("dentist", today).is_none() && super::read("remind me tomorrow", today).is_none());
    }

    #[test]
    fn birthdays_follow_the_contacts() {
        use crate::people::{Born, Person};
        let mut calendar = Calendar::default();
        // Typed in before there were contacts, with a reminder of the user's own.
        let typed = calendar.keep(Event { title: "Susan's birthday".into(), sort: Sort::Birthday, repeat: Repeat::Yearly, warn: Warn::AtTheTime, ..Event::new(day(2027, 3, 5)) });
        let mut people = People::default();
        let susan = people.keep(Person { name: "Susan Hill".into(), born: Some(Born { day: 5, month: 3, year: Some(1950) }), ..Person::default() });
        let tom = people.keep(Person { name: "Tom".into(), born: Some(Born { day: 29, month: 2, year: None }), ..Person::default() });
        assert!(calendar.follow(&people) && !calendar.follow(&people));
        assert_eq!(calendar.events.len(), 2);
        let hers = calendar.get(typed).unwrap();
        assert_eq!((hers.title.as_str(), hers.warn, hers.birthday_of), ("Susan Hill's birthday", Warn::AtTheTime, Some(susan)));
        assert_eq!(calendar.on(day(2027, 2, 28))[0].title, "Tom's birthday");
        // A change of day moves it, and somebody who goes takes it with them.
        people.keep(Person { born: Some(Born { day: 6, month: 3, year: Some(1950) }), ..people.get(susan).unwrap().clone() });
        let lunch = calendar.keep(Event { title: "Lunch".into(), with: vec![susan, tom], ..Event::new(day(2027, 1, 1)) });
        calendar.follow(&people);
        assert!(calendar.on(day(2027, 3, 5)).is_empty() && calendar.on(day(2027, 3, 6)).len() == 1);
        people.remove(tom);
        calendar.follow(&people);
        assert_eq!((calendar.events.len(), &calendar.get(lunch).unwrap().with), (2, &vec![susan]));
    }
}
