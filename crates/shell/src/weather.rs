//! Keeps the forecast, the news and the weather journal, and fetches what is
//! new on other threads. Nothing is fetched until the user has first opened it.

use crate::{
    app::App,
    paper::{away, ready},
};
use chrono::{Datelike, Local, NaiveDate, Utc};
use companion_core::{
    intent::{Page, today},
    storage::Store,
    weather::{Forecast, Journal, Kind, Place, Reading},
};
use companion_feeds::{
    Trouble, news,
    news::{Choice, Outlet, Story},
    norway, weather as office,
};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

pub const KEY: &str = "met-office";

/// Kept between days, so that there is something to see without the internet.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Kept {
    pub place: Option<Place>,
    /// Only whether there is a key. The key itself is in the password store.
    pub has_key: bool,
    pub forecast: Option<Forecast>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Forecast,
    Journal,
}

/// What is being written down about one day.
pub struct Entry {
    pub date: NaiveDate,
    pub boxes: [String; 5],
    pub note: String,
    pub wrong: Option<&'static str>,
    pub choosing: bool,
}

pub struct Weather {
    pub kept: Kept,
    pub journal: Journal,
    pub view: View,
    pub fetching: Option<Receiver<Fetched>>,
    tried: Option<Instant>,
    pub trouble: Option<Trouble>,
    /// What went wrong with the user's own key, when the free forecast came instead.
    pub key_trouble: Option<Trouble>,
    pub looking: Option<Receiver<Result<Vec<Place>, Trouble>>>,
    pub found: Vec<Place>,
    pub typed: String,
    pub not_found: Option<&'static str>,
    pub key: String,
    pub pasting: Option<Instant>,
    pub entry: Entry,
    /// The days shown in the table.
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl Entry {
    pub fn new(date: NaiveDate, journal: &Journal) -> Self {
        let reading = journal.0.get(&date).cloned().unwrap_or_default();
        let plain = |kind: Kind| {
            kind.of(&reading).map_or_else(String::new, |value| {
                // As it would be typed, without its unit.
                let shown = kind.shown(value);
                if kind == Kind::Daylight { shown } else { shown.trim_end_matches(|c: char| !c.is_ascii_digit()).to_owned() }
            })
        };
        Self { date, boxes: Kind::ALL.map(plain), note: reading.note, wrong: None, choosing: false }
    }

    pub fn read(&self) -> Result<Reading, &'static str> {
        let mut reading = Reading { note: self.note.trim().to_owned(), ..Reading::default() };
        for (kind, typed) in Kind::ALL.into_iter().zip(&self.boxes) {
            kind.set(&mut reading, kind.read(typed)?);
        }
        Ok(reading)
    }
}

/// The forecast, and what was wrong with the user's own key if they have one.
type Fetched = (Result<Forecast, Trouble>, Option<Trouble>);

/// The first and last day of a month.
pub fn month(date: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = date.with_day(1).unwrap_or(date);
    let next = first.checked_add_months(chrono::Months::new(1)).unwrap_or(first);
    (first, next.pred_opt().unwrap_or(first))
}

impl Weather {
    pub fn new(store: &Store) -> Self {
        let journal: Journal = store.load("weather-journal").0;
        let (from, to) = month(today());
        Self {
            kept: store.load("weather").0,
            entry: Entry::new(today(), &journal),
            journal,
            view: View::default(),
            fetching: None,
            tried: None,
            trouble: None,
            key_trouble: None,
            looking: None,
            found: Vec::new(),
            typed: String::new(),
            not_found: None,
            key: String::new(),
            pasting: None,
            from,
            to,
        }
    }

    /// Where daylight is worked out for. The middle of the country until a place is chosen.
    pub fn place(&self) -> Place {
        self.kept.place.clone().unwrap_or(Place { name: "the middle of England".into(), north: 52.9, east: -1.5 })
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct KeptNews {
    pub choice: Choice,
    pub stories: Vec<Story>,
    pub fetched: Option<chrono::DateTime<Utc>>,
}

type Answer = Result<(Vec<Story>, Vec<Outlet>), Trouble>;

pub struct News {
    pub kept: KeptNews,
    /// With the choice it was asked for, as that may have changed since.
    fetching: Option<Receiver<(Choice, Answer)>>,
    tried: Option<Instant>,
    pub trouble: Option<Trouble>,
    pub missing: Vec<Outlet>,
    pub open: Option<Story>,
}

impl News {
    pub fn new(store: &Store) -> Self {
        Self { kept: store.load("news").0, fetching: None, tried: None, trouble: None, missing: Vec::new(), open: None }
    }

    pub fn is_fetching(&self) -> bool {
        self.fetching.is_some()
    }

    fn is_old(&self) -> bool {
        self.kept.fetched.is_none_or(|at| Utc::now() - at > chrono::Duration::minutes(20) || at > Utc::now())
    }
}

/// How long to leave it after something went wrong.
const WAIT: Duration = Duration::from_secs(180);
/// And after the free forecast has asked to be left alone.
const LONG_WAIT: Duration = Duration::from_secs(3600);

impl App {
    /// Called often. Fetches what is out of date on the screens that show it.
    pub fn weather_work(&mut self, ctx: &Context) {
        if let Some((answer, key_trouble)) = ready(&mut self.weather.fetching) {
            self.weather.key_trouble = key_trouble.filter(|_| self.weather.kept.has_key);
            match answer {
                Ok(forecast) => {
                    self.weather.trouble = None;
                    // The place may have been changed while this was on its way.
                    if self.weather.kept.place.as_ref() == Some(&forecast.place) {
                        self.weather.kept.forecast = Some(forecast);
                        self.keep_weather();
                    } else {
                        self.weather.tried = None;
                    }
                }
                Err(why) => self.weather.trouble = Some(why),
            }
        }
        if let Some(answer) = ready(&mut self.weather.looking) {
            match answer {
                Ok(found) => {
                    self.weather.not_found = found.is_empty().then_some("I could not find that place. Please check the spelling, or try the nearest town.");
                    self.weather.found = found;
                }
                Err(why) => self.weather.not_found = Some(why),
            }
        }
        if let Some((choice, answer)) = ready(&mut self.news.fetching) {
            if choice == self.news.kept.choice {
                match answer {
                    Ok((stories, missing)) => {
                        self.news.trouble = None;
                        self.news.missing = missing;
                        self.news.kept.stories = stories;
                        self.news.kept.fetched = Some(Utc::now());
                        self.keep_news();
                    }
                    Err(why) => self.news.trouble = Some(why),
                }
            } else {
                self.news.tried = None;
            }
        }
        let home = self.page == Page::Home && self.settings.setup_done;
        let weather = &self.weather;
        let wait = if weather.trouble == Some(norway::REFUSED) { LONG_WAIT } else { WAIT };
        if (home || self.page == Page::Weather) && weather.kept.place.is_some() && weather.fetching.is_none() && weather.tried.is_none_or(|at| at.elapsed() > wait) {
            let old = weather.kept.forecast.as_ref().is_none_or(|forecast| forecast.is_old(Utc::now()));
            if old {
                self.fetch_weather(ctx);
            }
        }
        let news = &self.news;
        let wanted = self.page == Page::News || home && news.kept.fetched.is_some();
        if wanted && news.fetching.is_none() && news.is_old() && news.tried.is_none_or(|at| at.elapsed() > WAIT) {
            self.fetch_news(ctx);
        }
    }

    pub fn fetch_weather(&mut self, ctx: &Context) {
        let Some(place) = self.weather.kept.place.clone() else { return };
        self.weather.tried = Some(Instant::now());
        // The tests show made-up weather, and never ask for any.
        if cfg!(test) || self.weather.fetching.is_some() {
            return;
        }
        let folder = self.store.dir().to_owned();
        let (has_key, before) = (self.weather.kept.has_key, self.weather.kept.forecast.clone());
        self.weather.fetching = Some(away(
            move || {
                let own = || {
                    let key = companion_ai::keys::load(&folder, KEY).ok_or("I can't open the place where your Met Office key is kept. Please add the key again.")?;
                    office::forecast(&place, &key)
                };
                match has_key.then(own) {
                    Some(Ok(forecast)) => (Ok(forecast), None),
                    // A key that does not work must not mean no forecast.
                    Some(Err(why)) => (norway::forecast(&place, before.as_ref()).map_err(|_| why), Some(why)),
                    None => (norway::forecast(&place, before.as_ref()), None),
                }
            },
            ctx,
        ));
    }

    pub fn fetch_news(&mut self, ctx: &Context) {
        self.news.tried = Some(Instant::now());
        if cfg!(test) || self.news.fetching.is_some() {
            return;
        }
        let choice = self.news.kept.choice.clone();
        self.news.fetching = Some(away(move || { let answer = news::stories(&choice); (choice, answer) }, ctx));
    }

    /// After choosing another topic or other outlets.
    pub fn other_news(&mut self, ctx: &Context) {
        self.news.kept.stories.clear();
        self.news.missing.clear();
        self.news.trouble = None;
        self.list_page = 0;
        self.keep_news();
        self.fetch_news(ctx);
    }

    pub fn find_place(&mut self, ctx: &Context) {
        let typed = self.weather.typed.trim().to_owned();
        self.weather.not_found = None;
        self.weather.found = companion_core::weather::towns(&typed);
        if typed.is_empty() || !self.weather.found.is_empty() || cfg!(test) {
            return;
        }
        self.weather.looking = Some(away(move || office::find(&typed), ctx));
    }

    pub fn choose_place(&mut self, place: Place, ctx: &Context) {
        self.weather.kept.forecast = None;
        self.weather.trouble = None;
        self.say(format!("The weather is now for {}.", place.name));
        self.weather.kept.place = Some(place);
        self.weather.found.clear();
        self.weather.typed.clear();
        self.keep_weather();
        self.fetch_weather(ctx);
    }

    /// Keeps the user's own key, and tries it straight away.
    pub fn use_weather_key(&mut self, key: &str, ctx: &Context) -> bool {
        // They are long and have no spaces, so a word copied by mistake is noticed.
        if key.len() < 40 || key.len() > 8000 || !key.chars().all(|c| c.is_ascii_graphic()) {
            self.say("That does not look like a Met Office key. A key is one very long line of letters and numbers.");
            return false;
        }
        if companion_ai::keys::save(self.store.dir(), KEY, key).is_err() {
            self.say("I could not keep the key on this computer. Please check that the disk is not full.");
            return false;
        }
        self.weather.kept.has_key = true;
        self.weather.trouble = None;
        self.weather.key_trouble = None;
        self.keep_weather();
        self.say(if self.weather.kept.place.is_some() { "Thank you. I am fetching your forecast now." } else { "Thank you. Now choose your town." });
        self.fetch_weather(ctx);
        true
    }

    pub fn forget_weather_key(&mut self, ctx: &Context) {
        let _ = companion_ai::keys::remove(self.store.dir(), KEY);
        self.weather.kept.has_key = false;
        self.weather.trouble = None;
        self.weather.key_trouble = None;
        self.keep_weather();
        self.say("The key is gone from this computer. The free forecast does not need one.");
        self.fetch_weather(ctx);
    }

    fn keep_weather(&self) {
        let _ = self.store.save("weather", &self.weather.kept);
    }

    fn keep_news(&self) {
        let _ = self.store.save("news", &self.news.kept);
    }

    pub fn keep_reading(&mut self) {
        let reading = match self.weather.entry.read() {
            Ok(reading) => reading,
            Err(wrong) => {
                self.weather.entry.wrong = Some(wrong);
                return self.say(wrong);
            }
        };
        let (date, empty) = (self.weather.entry.date, reading.is_empty());
        if empty && !self.weather.journal.0.contains_key(&date) {
            self.weather.entry.wrong = Some("Please fill in at least one box first.");
            return self.say("Please fill in at least one box first.");
        }
        self.weather.journal.keep(date, reading);
        if self.store.save("weather-journal", &self.weather.journal).is_err() {
            return self.say("I could not save that. Please check that the disk is not full.");
        }
        // The table shows the day that was just written.
        if date < self.weather.from || date > self.weather.to {
            (self.weather.from, self.weather.to) = month(date);
        }
        self.sheets.retain(|sheet| *sheet != crate::sheets::Sheet::JournalDay);
        let day = date.format("%A %-d %B");
        self.say(if empty { format!("{day} is no longer in your journal.") } else { format!("Saved for {day}.") });
    }

    /// The time something was fetched, as "2:10 PM" or with its day.
    pub fn fetched(at: chrono::DateTime<Utc>) -> String {
        let at = at.with_timezone(&Local);
        if at.date_naive() == today() { at.format("%-I:%M %p").to_string() } else { at.format("%A %-d %B, %-I:%M %p").to_string() }
    }
}
