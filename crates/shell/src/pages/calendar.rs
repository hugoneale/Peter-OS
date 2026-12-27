//! A month on one side, and the chosen day on the other.

use super::dates::month_of_days;
use crate::{
    app::App,
    calendar::{Form, now},
    layout,
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use chrono::{Days, NaiveDate};
use companion_core::{
    calendar::{self, Event, Repeat, Sort, Warn, clock, day_said, read_time},
    intent::today,
};
use companion_paper::{Paragraph, Source};
use eframe::egui::{Align, Context, Frame, Layout, RichText, Role, Ui, vec2};

pub fn sort_icon(sort: Sort) -> Icon {
    match sort {
        Sort::Appointment => Icon::Calendar,
        Sort::Birthday => Icon::Cake,
        Sort::Medicine => Icon::Medicine,
        Sort::ToDo => Icon::Tick,
    }
}

/// Small buttons in a row, one of them chosen.
fn chips<T: Copy + PartialEq>(ui: &mut Ui, look: &crate::theme::Look, title: &str, all: &[T], name: impl Fn(T) -> &'static str, chosen: &mut T) {
    let choices: Vec<_> = all.iter().map(|one| (name(*one), *chosen == *one)).collect();
    // On one line with its name where they both fit.
    let before = 250.0 * look.scale;
    let label = |ui: &mut Ui| ui.label(RichText::new(title).font(look.bold(20.0)).color(look.on_dark));
    let pressed = if widgets::segments_width(ui, look, &choices) + before + 10.0 <= ui.available_width() {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(before, 0.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(before);
                label(ui);
            });
            widgets::segments(ui, look, Role::RadioButton, &choices)
        })
        .inner
    } else {
        label(ui);
        widgets::segments(ui, look, Role::RadioButton, &choices)
    };
    if let Some(index) = pressed {
        *chosen = all[index];
    }
}

impl App {
    pub fn calendar_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let count = self.days.all.on(today()).len();
        let about = match count {
            0 => "Nothing is on today.".to_owned(),
            1 => "One thing today.".to_owned(),
            _ => format!("{count} things today."),
        };
        widgets::header(ui, &look, "Calendar", &about, |ui| {
            if widgets::small(ui, &look, "Today", look.navigation, look.on_dark).clicked() {
                (self.days.day, self.days.shown) = (today(), today());
            }
            if widgets::small(ui, &look, "Print", look.surface, look.ink).clicked() {
                self.print_calendar(&ctx);
            }
            if widgets::small_with(ui, &look, Some(Icon::Speaker), "Read me the next few days", look.accent, look.on_accent).clicked() {
                self.read_calendar();
            }
        });
        if widgets::ask_line(ui, &look, "Type it in your own words, such as “dentist on Tuesday at 2:30”", "Add", &mut self.days.typed) {
            let typed = std::mem::take(&mut self.days.typed);
            // Without a day in it, it is for the day being looked at.
            let event = calendar::read(&typed, today()).unwrap_or_else(|| Event { title: typed.trim().to_owned(), ..Event::new(self.days.day) });
            self.add_event(event, &ctx);
        }
        let mut open = None;
        let mut pressed = None;
        layout::beside(ui, &look, 330.0, 2, |ui, index| {
            if index == 0 {
                let all = &self.days.all;
                let mark = |date: NaiveDate| (!all.on(date).is_empty()).then_some("something is on");
                pressed = month_of_days(ui, &look, &mut self.days.shown, self.days.day, None, &mark);
            } else {
                open = self.one_day(ui);
            }
        });
        if let Some(day) = pressed {
            self.days.day = day;
            self.list_page = 0;
        }
        if let Some((event, day)) = open {
            self.days.form = Form::new(event, day);
            self.open_sheet(Sheet::Event);
        }
    }

    fn one_day(&mut self, ui: &mut Ui) -> Option<(Event, NaiveDate)> {
        let look = self.look;
        let day = self.days.day;
        let mut open = None;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, &day.format("%A %-d %B").to_string(), 25.0, true);
            let on: Vec<Event> = self.days.all.on(day).into_iter().cloned().collect();
            if on.is_empty() {
                widgets::ink(ui, &look, "Nothing is on this day.", 20.0, false);
            }
            let rows = layout::rows_that_fit(ui, 62.0 * look.scale, 3, 90.0 * look.scale);
            let pages = on.len().div_ceil(rows);
            self.list_page = self.list_page.min(pages.max(1) - 1);
            for event in on.iter().skip(self.list_page * rows).take(rows) {
                let mut about = event.time.map_or_else(|| "All day".to_owned(), clock);
                if event.done.contains(&day) {
                    about += ", done";
                } else if !event.note.is_empty() {
                    about += &format!(", {}", event.note);
                } else if let Some(age) = self.turning(event, day) {
                    about = age;
                } else if event.repeat != Repeat::Never {
                    about += &format!(", {}", event.repeat.name().to_lowercase());
                }
                if widgets::row(ui, &look, sort_icon(event.sort), &event.title, &about, "Open").clicked() {
                    open = Some((event.clone(), day));
                }
            }
            if pages > 1 {
                ui.horizontal(|ui| {
                    if widgets::small(ui, &look, "More on this day", look.navigation, look.on_dark).clicked() {
                        self.list_page = (self.list_page + 1) % pages;
                    }
                });
            }
            if widgets::small(ui, &look, "Add something to this day", look.navigation, look.on_dark).clicked() {
                open = Some((Event::new(day), day));
            }
        });
        open
    }

    fn read_calendar(&mut self) {
        let coming = self.days.all.coming(now(), 7, 8);
        if coming.is_empty() {
            return self.say("Nothing is in your calendar for the next seven days.");
        }
        let said: Vec<String> = coming.iter().map(|(date, event)| format!("{}{}, {}.", day_said(*date, today()), event.time.map_or_else(String::new, |time| format!(" at {}", clock(time))), event.title)).collect();
        let said = said.join(" ");
        self.read_aloud(&said);
        self.show(said);
    }

    /// The month on the screen, as a table for the wall.
    fn print_calendar(&mut self, ctx: &Context) {
        let (first, last) = crate::weather::month(self.days.shown);
        let mut words = vec![Paragraph { text: first.format("%B %Y").to_string(), heading: true, cells: Vec::new() }, Paragraph::row(["Day", "Time", "What", "Note"].map(String::from).to_vec(), true)];
        let mut date = first;
        while date <= last {
            for event in self.days.all.on(date) {
                words.push(Paragraph::row(vec![date.format("%A %-d").to_string(), event.time.map_or_else(|| "All day".into(), clock), event.title.clone(), event.note.clone()], false));
            }
            date = date.checked_add_days(Days::new(1)).unwrap_or(NaiveDate::MAX);
        }
        if words.len() == 2 {
            return self.say("Nothing is in your calendar for this month, so there is nothing to print.");
        }
        self.print(Icon::Calendar, "Calendar", "My calendar", Source::Words(words), ctx);
    }

    pub fn event_title(&self) -> &'static str {
        if self.days.form.event.id == 0 { "Add to my calendar" } else { "In my calendar" }
    }

    pub fn event_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        if self.days.form.event.birthday_of.is_some() {
            return self.birthday_sheet(ui);
        }
        let form = &mut self.days.form;
        let sort = form.event.sort;
        chips(ui, &look, "What kind of thing is it?", &Sort::ALL, Sort::name, &mut form.event.sort);
        if form.event.sort != sort {
            // What is usual for each kind. All of it can be changed.
            match form.event.sort {
                Sort::Birthday => (form.event.repeat, form.event.warn) = (Repeat::Yearly, Warn::DayBefore),
                Sort::Medicine => (form.event.repeat, form.event.warn) = (Repeat::Daily, Warn::AtTheTime),
                _ if matches!(sort, Sort::Birthday | Sort::Medicine) => (form.event.repeat, form.event.warn) = (Repeat::Never, Warn::AtTheTime),
                _ => {}
            }
        }
        let width = ui.available_width() - 4.0;
        let mut changed = false;
        layout::blocks(ui, &look, 2, 300.0, 2, |ui, index, width| {
            ui.vertical(|ui| {
                ui.set_width(width);
                if index == 0 {
                    changed |= widgets::wording(ui, &look, "What is it?", &mut form.event.title, width - 4.0, true).changed();
                } else {
                    changed |= widgets::field(ui, &look, "What time? Leave it empty for all day", &mut form.time, width - 4.0, true).changed();
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(44.0);
            ui.label(RichText::new(form.event.date.format("%A %-d %B %Y").to_string()).font(look.bold(22.0)).color(look.on_dark));
            if widgets::small(ui, &look, if form.choosing_day { "Hide the calendar" } else { "Change the day" }, look.navigation, look.on_dark).clicked() {
                form.choosing_day ^= true;
                form.shown = form.event.date;
            }
            ui.add_space(12.0);
            for (words, minutes) in [("Earlier", -15), ("Later", 15)] {
                if widgets::small(ui, &look, words, look.navigation, look.on_dark).clicked() {
                    form.time = clock(calendar::step(read_time(&form.time), minutes));
                    changed = true;
                }
            }
        });
        if form.choosing_day && let Some(day) = month_of_days(ui, &look, &mut form.shown, form.event.date, None, &|_| None) {
            form.event.date = day;
            form.choosing_day = false;
        }
        if !self.circle.people.0.is_empty() {
            self.who_with(ui);
        }
        let form = &mut self.days.form;
        chips(ui, &look, "How often?", &Repeat::ALL, Repeat::name, &mut form.event.repeat);
        chips(ui, &look, "When shall I remind you?", &Warn::ALL, Warn::name, &mut form.event.warn);
        changed |= widgets::wording(ui, &look, "Anything to remember, such as an address", &mut form.event.note, width, true).changed();
        if changed {
            form.wrong = None;
        }
        if let Some(wrong) = form.wrong {
            Frame::new().fill(look.alert).corner_radius(10).inner_margin(14).show(ui, |ui| {
                ui.label(RichText::new(wrong).font(look.bold(20.0)).color(look.on_alert));
            });
        }
        let (id, repeats, from) = (form.event.id, form.event.repeat != Repeat::Never, form.from);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                self.save_event();
            }
            if id == 0 {
                return;
            }
            if repeats && widgets::button(ui, &look, None, "Take out only this one", Style::Outline).clicked() {
                if let Some(event) = self.days.all.events.iter_mut().find(|event| event.id == id) {
                    event.not_on.insert(from);
                }
                self.event_gone(format!("It is no longer {}. The others are still there.", day_said(from, today())));
            }
            if widgets::button(ui, &look, None, if repeats { "Take them all out" } else { "Take it out" }, Style::Outline).clicked() {
                let title = self.days.form.event.title.clone();
                self.days.all.remove(id);
                self.event_gone(format!("{title} is no longer in your calendar. Type it again if that was a mistake."));
            }
        });
    }

    /// The contacts it is with, and choosing another.
    fn who_with(&mut self, ui: &mut Ui) {
        let look = self.look;
        let mut gone = None;
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(44.0);
            ui.label(RichText::new("Who is it with?").font(look.bold(20.0)).color(look.on_dark));
            for (id, name) in self.people_in(&self.days.form.event) {
                if widgets::small_with(ui, &look, Some(Icon::People), &format!("{name}: take out"), look.surface, look.ink).clicked() {
                    gone = Some(id);
                }
            }
            if widgets::small_with(ui, &look, Some(Icon::Add), "Choose from my contacts", look.navigation, look.on_dark).clicked() {
                self.circle.choosing.clear();
                self.open_sheet(Sheet::With);
            }
        });
        if let Some(id) = gone {
            self.days.form.event.with.retain(|with| *with != id);
        }
    }

    /// A birthday that comes from Contacts: the day is changed there.
    fn birthday_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let (event, from) = (self.days.form.event.clone(), self.days.form.from);
        widgets::panel(ui, &look, |ui| {
            widgets::titled(ui, &look, Icon::Cake, &event.title, "");
            widgets::ink(ui, &look, &from.format("%A %-d %B %Y").to_string(), 26.0, true);
            if let Some(age) = self.turning(&event, from) {
                widgets::ink(ui, &look, &age, 23.0, false);
            }
        });
        widgets::words(ui, &look, "This comes from your contacts. To change the day, change it there.");
        chips(ui, &look, "When shall I remind you?", &Warn::ALL, Warn::name, &mut self.days.form.event.warn);
        let mut reach = None;
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Save", Style::Main).clicked() {
                self.save_event();
            }
            for (id, name) in self.people_in(&event) {
                if widgets::button(ui, &look, Some(Icon::People), &format!("See {name} in Contacts"), Style::Outline).clicked() {
                    reach = Some(id);
                }
            }
        });
        if let Some(id) = reach {
            self.open_sheet(Sheet::Reach(id));
        }
    }

    fn event_gone(&mut self, said: impl Into<std::borrow::Cow<'static, str>>) {
        self.sheets.retain(|sheet| *sheet != Sheet::Event);
        let kept = self.keep_calendar();
        let words: std::borrow::Cow<'static, str> = if kept { said.into() } else { "I could not save that. Please check that the disk is not full.".into() };
        self.say(words);
    }

    pub fn save_event(&mut self) {
        let form = &mut self.days.form;
        let time = read_time(&form.time);
        let wrong = if form.event.title.trim().is_empty() {
            Some("Please type what it is first.")
        } else if time.is_none() && !form.time.trim().is_empty() {
            Some("I don't know that time. Type it like 2:30 PM, or leave it empty.")
        } else {
            None
        };
        if let Some(wrong) = wrong {
            form.wrong = Some(wrong);
            self.sheets.retain(|sheet| *sheet != Sheet::CheckEvent);
            self.open_sheet(Sheet::Event);
            return self.say(wrong);
        }
        let event = Event { title: form.event.title.trim().to_owned(), note: form.event.note.trim().to_owned(), time, ..form.event.clone() };
        // A birthday stays on the day that is being looked at, not in the year they were born.
        let date = if event.birthday_of.is_some() { form.from } else { event.date };
        let said = format!("{} is in your calendar {}{}.", event.title, day_said(date, today()), time.map_or_else(String::new, |time| format!(" at {}", clock(time))));
        self.days.all.keep(event);
        if !self.keep_calendar() {
            return self.say("I could not save that. Please check that the disk is not full.");
        }
        (self.days.day, self.days.shown) = (date, date);
        self.sheets.retain(|sheet| !matches!(sheet, Sheet::Event | Sheet::CheckEvent));
        self.say(said);
    }

    pub fn reminder_sheet(&mut self, ui: &mut Ui, id: u64, date: NaiveDate) {
        let look = self.look;
        let Some(event) = self.days.all.get(id).cloned() else { return self.reminder_seen(id, date, None, false) };
        widgets::panel(ui, &look, |ui| {
            widgets::titled(ui, &look, sort_icon(event.sort), &event.title, "");
            let day = day_said(date, today());
            let mut letters = day.chars();
            let day: String = letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default();
            widgets::ink(ui, &look, &event.time.map_or_else(|| day.clone(), |time| format!("{day} at {}", clock(time))), 27.0, true);
            for line in self.turning(&event, date).iter().chain(Some(&event.note).filter(|note| !note.is_empty())) {
                widgets::ink(ui, &look, line, 23.0, false);
            }
        });
        let people = self.people_in(&event);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, Some(Icon::Tick), event.sort.done(), Style::Main).clicked() {
                self.reminder_seen(id, date, None, event.sort.is_ticked());
            }
            for (person, name) in people {
                if widgets::button(ui, &look, Some(Icon::People), &format!("Reach {name}"), Style::Plain).clicked() {
                    self.reminder_seen(id, date, None, false);
                    self.open_sheet(Sheet::Reach(person));
                }
            }
            if widgets::button(ui, &look, None, "Remind me in 10 minutes", Style::Plain).clicked() {
                self.reminder_seen(id, date, Some(10), false);
            }
            if widgets::button(ui, &look, Some(Icon::Speaker), "Say it again", Style::Outline).clicked() {
                self.read_aloud(&self.reminder_said(&event, date));
            }
        });
    }
}
