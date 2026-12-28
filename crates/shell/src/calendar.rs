//! Keeps the calendar and gives the reminders. All of it stays on this computer.

use crate::{app::App, sheets::Sheet};
use chrono::{Duration, Local, NaiveDate, NaiveDateTime};
use companion_core::{
    calendar::{Calendar, Event, clock, day_said},
    intent::{Page, today},
    storage::Store,
};
use eframe::egui::Context;
use std::time::Instant;

/// What is being added or changed.
pub struct Form {
    pub event: Event,
    /// As typed, because "half past" is halfway to being right.
    pub time: String,
    pub wrong: Option<&'static str>,
    pub choosing_day: bool,
    pub shown: NaiveDate,
    /// The day it was opened from, for taking out only that one.
    pub from: NaiveDate,
}

impl Form {
    pub fn new(event: Event, from: NaiveDate) -> Self {
        Self { time: event.time.map(clock).unwrap_or_default(), shown: event.date, event, wrong: None, choosing_day: false, from }
    }
}

pub struct Days {
    pub all: Calendar,
    pub day: NaiveDate,
    /// The month on the screen.
    pub shown: NaiveDate,
    pub typed: String,
    pub form: Form,
    /// Reminders that are waiting to be seen, the oldest first.
    pub ringing: Vec<(u64, NaiveDate)>,
    checked: Option<Instant>,
}

impl Days {
    pub fn new(store: &Store) -> Self {
        let day = today();
        Self { all: store.load("calendar").0, day, shown: day, typed: String::new(), form: Form::new(Event::new(day), day), ringing: Vec::new(), checked: None }
    }
}

pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

impl App {
    /// Looks every few seconds for reminders that have come due.
    pub fn calendar_work(&mut self, ctx: &Context) {
        if !self.settings.setup_done || self.days.checked.is_some_and(|at| at.elapsed().as_secs() < 5) {
            return;
        }
        self.days.checked = Some(Instant::now());
        self.give_reminders(now(), ctx);
    }

    pub fn give_reminders(&mut self, now: NaiveDateTime, ctx: &Context) {
        let due = self.days.all.due(now);
        for one in &due {
            if !self.days.ringing.contains(one) {
                self.days.ringing.push(*one);
            }
        }
        if !due.is_empty() {
            self.helps.lit_up = Some(Instant::now());
            self.keep_calendar();
            let said: Vec<String> = due.iter().filter_map(|(id, date)| Some(self.reminder_said(self.days.all.get(*id)?, *date))).collect();
            let said = said.join(" ");
            // A reminder that nobody hears is no use, so it is always spoken.
            if !cfg!(test) {
                self.read_aloud(&said);
            }
            self.show(said);
            ctx.request_repaint_of(eframe::egui::ViewportId::from_hash_of("home button"));
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::RequestUserAttention(eframe::egui::UserAttentionType::Informational));
        }
        let first = self.days.ringing.first().copied();
        if let Some((id, date)) = first {
            // Moving to another screen closes pop-ups, but not a reminder.
            self.open_reminder(id, date);
        }
    }

    fn open_reminder(&mut self, id: u64, date: NaiveDate) {
        let sheet = Sheet::Reminder(id, date);
        if self.sheets.last() != Some(&sheet) && !self.sheets.iter().any(|open| matches!(open, Sheet::Reminder(..))) {
            self.open_sheet(sheet);
        }
    }

    /// "Turning 77", on a birthday of somebody whose year is known.
    pub fn turning(&self, event: &Event, date: NaiveDate) -> Option<String> {
        let born = self.circle.people.get(event.birthday_of?)?.born?;
        born.turns(date).map(|age| format!("Turning {age}"))
    }

    /// Whose birthday it is, or who it is with.
    pub fn people_in(&self, event: &Event) -> Vec<(u64, String)> {
        event.birthday_of.iter().chain(&event.with).filter_map(|id| self.circle.people.get(*id)).map(|person| (person.id, person.first_name().to_owned())).collect()
    }

    pub fn reminder_said(&self, event: &Event, date: NaiveDate) -> String {
        let day = day_said(date, today());
        let time = event.time.map_or_else(String::new, |time| format!(" at {}", clock(time)));
        format!("A reminder. {}, {day}{time}.", event.title)
    }

    pub fn reminder_seen(&mut self, id: u64, date: NaiveDate, again: Option<i64>, done: bool) {
        self.days.ringing.retain(|one| *one != (id, date));
        self.sheets.retain(|sheet| *sheet != Sheet::Reminder(id, date));
        if let Some(minutes) = again {
            self.days.all.later.push((id, date, now() + Duration::minutes(minutes)));
            self.say(format!("I will remind you again in {minutes} minutes."));
        }
        if done && let Some(event) = self.days.all.events.iter_mut().find(|event| event.id == id) {
            event.done.insert(date);
            if date == today() {
                event.ticked.insert(date, now().time());
            }
        }
        self.keep_calendar();
        if let Some((id, date)) = self.days.ringing.first().copied() {
            self.open_reminder(id, date);
        }
    }

    pub fn keep_calendar(&self) -> bool {
        self.store.save("calendar", &self.days.all).is_ok()
    }

    /// Opens the form with what was understood, for the user to check.
    pub fn add_event(&mut self, event: Event, ctx: &Context) {
        if self.page != Page::Calendar {
            self.go(Page::Calendar, ctx);
        }
        let mut event = event;
        // "Lunch with Anna" is with Anna. It is shown, and can be taken out.
        if event.id == 0 && event.with.is_empty() && let Some(person) = self.circle.people.mentioned(&event.title) {
            event.with.push(person.id);
        }
        let date = event.date;
        self.days.form = Form::new(event, date);
        self.open_sheet(Sheet::Event);
    }
}
