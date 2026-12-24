use super::{calendar::sort_icon, devices::kind_icon, files::day};
use crate::{
    suggest,
    app::{App, greeting},
    layout::{self, Kind, Tile},
    pages::settings::Part,
    widgets::{self, Icon},
};
use chrono::Local;
use companion_core::words::Where;
use companion_core::{
    files::{Item, Search},
    calendar::{clock, day_said},
    intent::{self, Intent, Page},
    weather::sky,
};
use eframe::egui::{Align, Layout, RichText, Ui};

/// Whole words, and only what fits on two short lines.
fn brief(text: &str) -> String {
    let mut short = String::new();
    for word in text.split(' ') {
        if short.chars().count() + word.chars().count() > 19 {
            short += "…";
            break;
        }
        short += if short.is_empty() { "" } else { " " };
        short += word;
    }
    short
}

/// Where a notice leads.
#[derive(Clone, Copy)]
enum To {
    Part(Part),
    Day(chrono::NaiveDate),
}

impl App {
    pub fn home_page(&mut self, ui: &mut Ui) {
        if self.chat.is_open() {
            return self.chat_page(ui);
        }
        let look = self.look;
        let ctx = ui.ctx().clone();
        let name = self.settings.name.trim();
        let hello = if name.is_empty() { format!("{}.", greeting()) } else { format!("{}, {name}.", greeting()) };
        let now = Local::now();
        let (time, date) = (now.format("%-I:%M %p").to_string(), now.format("%A %-d %B %Y").to_string());
        // The large clock needs room beside the greeting.
        if ui.available_width() < 780.0 * look.scale.sqrt() {
            ui.label(RichText::new(hello).font(look.bold(30.0)).color(look.on_dark));
            ui.label(RichText::new(format!("{time}, {date}")).font(look.bold(22.0)).color(look.on_dark));
        } else {
            self.greeting_and_clock(ui, &hello, time, date);
        }
        ui.add_space(1.0);
        self.home_search(ui, &ctx);
        self.home_tiles(ui, &ctx);
        // As many as there is room for, so that nobody has to scroll.
        let rows = layout::rows_that_fit(ui, 62.0 * look.scale, 2, 150.0 * look.scale).min(4);
        layout::beside(ui, &look, 330.0, 2, |ui, index| if index == 0 { self.recent_files(ui, &ctx, rows) } else { self.notices(ui, &ctx, rows) });
    }

    fn greeting_and_clock(&self, ui: &mut Ui, hello: &str, time: String, date: String) {
        let look = self.look;
        ui.horizontal_top(|ui| {
            let width = ui.available_width();
            ui.vertical(|ui| {
                ui.set_width(width * 0.44);
                ui.label(RichText::new(hello).font(look.bold(32.0)).color(look.on_dark));
                widgets::words(ui, &look, "What would you like to do?");
            });
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // Already very large, so it grows less than other words do.
                let grow = 1.0 / look.scale.sqrt();
                ui.label(RichText::new(time).font(look.bold(68.0 * grow)).color(look.on_dark));
                // On one line, however large the writing is.
                let size = 34.0 * grow;
                let wide = ui.painter().layout_no_wrap(date.clone(), look.bold(size), look.on_dark).size().x;
                let size = size * (ui.available_width() / wide).min(1.0) * if wide > ui.available_width() { 0.98 } else { 1.0 };
                ui.label(RichText::new(date).font(look.bold(size)).color(look.on_dark));
            });
        });
    }

    /// One box for everything: files, the internet, and the assistant.
    fn home_search(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let label = if self.brain.is_connected() { "Ask me anything, or search your files and the internet" } else { "Search your files and the internet, or tell me what to do" };
        let (files, before) = (&self.files, &self.words.before);
        let go = widgets::search(ui, &look, label, &mut self.ask, false, &|typed| suggest::for_home(typed, files, before));
        if go {
            let text = std::mem::take(&mut self.ask);
            self.search_everything(&text, ctx);
        }
    }

    pub fn search_everything(&mut self, text: &str, ctx: &eframe::egui::Context) {
        if text.trim().is_empty() {
            return self.say("Please type what you need first.");
        }
        self.searched(Where::Home, text);
        self.ask_on_home(text);
        // From the user's own files first: it is quick, private and free.
        if self.answer_here(text, ctx) {
            return;
        }
        let known = intent::understand(text, intent::today()) != Intent::Unknown;
        let search = Search { text: text.trim().to_lowercase(), ..Search::default() };
        if self.files.iter().any(|item| search.matches(item)) && !known {
            self.carry_out(Intent::Find(search), ctx);
        } else if known || self.brain.is_connected() {
            self.request(text, ctx);
        } else {
            self.carry_out(Intent::SearchWeb(text.trim().to_owned()), ctx);
        }
    }

    /// The weather and the news at a glance.
    fn home_tiles(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let kept = &self.weather.kept;
        let now = chrono::Utc::now();
        let day = kept.forecast.as_ref().and_then(|forecast| forecast.day(intent::today()));
        let weather = match (day, kept.forecast.as_ref().and_then(|forecast| forecast.now(now))) {
            (Some(day), hour) => {
                let warmth = hour.and_then(|hour| hour.warmth).or(day.high).map_or_else(String::new, |warmth| format!("{warmth:.0}°C, "));
                format!("{warmth}{}", sky(hour.map_or(day.code, |hour| hour.code)).1.to_lowercase())
            }
            _ => "Forecast and journal".into(),
        };
        let story = self.news.kept.stories.first().map_or("The latest headlines", |story| story.headline.as_str());
        let headline = brief(story);
        let coming = self.days.all.coming(crate::calendar::now(), 60, 1).first().map(|(date, event)| {
            let all = format!("{}, {}", event.title, day_said(*date, intent::today()));
            if all.chars().count() > 20 { brief(&event.title) } else { all }
        });
        let next = coming.unwrap_or_else(|| "What is coming up".into());
        let names: Vec<&str> = self.circle.people.0.iter().filter_map(|person| person.name.split_whitespace().next()).take(3).collect();
        let people = if names.is_empty() { "Family and friends".to_owned() } else { names.join(", ") };
        let hobby = self.hobby_said();
        let playing = brief(&self.player_about());
        let tiles = [
            Tile { icon: Some(Icon::Weather), title: "Weather", about: &weather, kind: Kind::Open },
            Tile { icon: Some(Icon::News), title: "News", about: &headline, kind: Kind::Open },
            Tile { icon: Some(Icon::Calendar), title: "Calendar", about: &next, kind: Kind::Open },
            Tile { icon: Some(Icon::People), title: "My people", about: &people, kind: Kind::Open },
            Tile { icon: Some(Icon::Music), title: "Music", about: &playing, kind: Kind::Open },
            Tile { icon: Some(Icon::Dice), title: "Games", about: self.games_said(), kind: Kind::Open },
            Tile { icon: Some(Icon::Leaf), title: "Hobbies", about: &hobby, kind: Kind::Open },
        ];
        if let Some(index) = layout::one_row(ui, &look, &tiles) {
            let page = crate::app::MORE[index].1;
            self.go(page, ctx);
            self.say(format!("This is {}.", crate::app::page_name(page)));
        }
    }

    fn recent_files(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context, rows: usize) {
        let look = self.look;
        let items: Vec<Item> = self.files.iter().take(rows).cloned().collect();
        let mut open = None;
        let mut all = false;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Recent files", 24.0, true);
            if items.is_empty() {
                let text = if self.is_looking_for_files() { "Looking through your files…" } else { "Your letters, documents and pictures will show here." };
                widgets::ink(ui, &look, text, 20.0, false);
            }
            for item in &items {
                let icon = kind_icon(Some(item.kind));
                if widgets::row(ui, &look, icon, &item.name, &format!("{}, {}", item.folder, day(item.changed)), "Open").clicked() {
                    open = Some(item.clone());
                }
            }
            all = widgets::small(ui, &look, "See all my files", look.navigation, look.on_dark).clicked();
        });
        if let Some(item) = open {
            self.open_item(&item, ctx);
        } else if all {
            self.go(Page::Files, ctx);
        }
    }

    /// Things that need the user, with today and tomorrow first.
    fn notices(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context, rows: usize) {
        let look = self.look;
        let mut notices: Vec<(Icon, String, String, Option<To>)> = Vec::new();
        for (date, event) in self.days.all.coming(crate::calendar::now(), 2, 3) {
            let day = if date == intent::today() { "Today" } else { "Tomorrow" };
            let about = event.time.map_or_else(|| day.to_owned(), |time| format!("{day} at {}", clock(time)));
            notices.push((sort_icon(event.sort), event.title.clone(), about, Some(To::Day(date))));
        }
        if self.around.is_cut_off() {
            notices.push((Icon::Wireless, "The internet is not working".into(), "See what can be done".into(), Some(To::Part(Part::Around))));
        }
        if let Some(percent) = self.low_battery() {
            notices.push((Icon::Power, "Plug in the computer".into(), format!("The battery is at {percent}%"), None));
        }
        let plan = &self.devices.plan;
        if plan.is_late(intent::today()) {
            let about = format!("Plug in “{}” for a new backup", plan.drive_name);
            notices.push((Icon::Backup, "Your backup is getting old".into(), about, Some(To::Part(Part::Backups))));
        }
        if self.brain.services.on && !self.brain.is_connected() && !self.brain.is_checking() {
            notices.push((Icon::Assistant, "Finish connecting the AI".into(), format!("{} still needs something", self.brain.name()), Some(To::Part(Part::Assistant))));
        }
        if companion_voice::Speech::POSSIBLE && !self.speech.is_ready() && self.download.is_none() {
            notices.push((Icon::Speaker, "Get the realistic voice".into(), "So that we can talk".into(), Some(To::Part(Part::Voice))));
        }
        if !self.vault.has_pin() {
            notices.push((Icon::Lock, "Choose a PIN".into(), "Keeps money and passwords private".into(), Some(To::Part(Part::Privacy))));
        }
        let mut go = None;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Notifications and upcoming", 24.0, true);
            if notices.is_empty() {
                widgets::ink(ui, &look, "Nothing needs you today.", 20.0, false);
            }
            for (icon, title, about, part) in notices.iter().take(rows) {
                if widgets::row(ui, &look, *icon, title, about, if part.is_some() { "Open" } else { "" }).clicked() {
                    go = *part;
                }
            }
            if notices.len() > rows {
                widgets::ink(ui, &look, &format!("{} more after these.", notices.len() - rows), 18.0, false);
            }
        });
        if let Some(part) = go {
            match part {
                To::Part(part) => self.open_settings(part, ctx),
                To::Day(date) => {
                    self.go(Page::Calendar, ctx);
                    (self.days.day, self.days.shown) = (date, date);
                }
            }
        }
    }
}
