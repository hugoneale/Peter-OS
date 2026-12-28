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
    files::Item,
    calendar::{clock, day_said},
    intent::{self, Intent, Page},
    weather::sky,
};
use eframe::egui::{Galley, Id, Pos2, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};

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
            return self.companion_page(ui);
        }
        if self.settings.simple.on {
            return self.simple_home(ui);
        }
        let look = self.look;
        let ctx = ui.ctx().clone();
        // With little room everything goes under everything else.
        let wide = ui.available_width() > 800.0 * look.scale;
        self.home_banner(ui, wide);
        self.helps_strip(ui);
        self.home_search(ui, &ctx);
        if !wide {
            self.home_tiles(ui, &ctx);
            self.today_panel(ui, &ctx, 3, 0.0);
            return self.carry_on_with(ui, &ctx, 3);
        }
        let gap = ui.spacing().item_spacing.x;
        let right = (ui.available_width() * 0.35).floor();
        let left = ui.available_width() - right - gap;
        let height = layout::room_left(ui, 24.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left);
                self.home_tiles(ui, &ctx);
                self.carry_on_with(ui, &ctx, if look.scale > 1.2 { 2 } else { 3 });
            });
            let height = height.max(ui.min_rect().height());
            ui.vertical(|ui| {
                ui.set_width(right);
                let rows = ((height - 130.0 * look.scale) / (66.0 * look.scale)).floor().max(2.0) as usize;
                self.today_panel(ui, &ctx, rows, height);
            });
        });
    }

    /// The time, the greeting and the day, on the user's own picture.
    fn home_banner(&self, ui: &mut Ui, wide: bool) {
        let look = self.look;
        let name = self.settings.name.trim();
        let hello = if name.is_empty() { greeting().to_owned() } else { format!("{}, {name}", greeting()) };
        let now = Local::now();
        let (time, date) = (now.format("%-I:%M %p").to_string(), now.format("%A %-d %B %Y").to_string());
        // The clock is already very large, so it grows less than other words do.
        let grow = 1.0 / look.scale.sqrt();
        let (clock, line) = if wide { (58.0, 28.0) } else { (40.0, 24.0) };
        let lay = |text: &str, size: f32, room: f32| {
            let one = |size| ui.painter().layout_no_wrap(text.to_owned(), look.title(size), look.on_rail);
            let words = one(size);
            // On one line, however large the writing is.
            if words.size().x > room { one(size * room / words.size().x * 0.98) } else { words }
        };
        let whole = ui.available_width();
        let time_words = lay(&time, clock * grow, whole * 0.45);
        let room = whole - 3.0 * 24.0 - time_words.size().x;
        let (hello_words, date_words) = (lay(&hello, line * grow, room), lay(&date, 21.0 * grow, room));
        let height = time_words.size().y.max(hello_words.size().y + date_words.size().y + 4.0) + if wide { 30.0 } else { 18.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(whole, height), Sense::hover());
        let left = rect.left() + 24.0 + time_words.size().x + 24.0;
        self.paint_banner(ui, rect, left + hello_words.size().x.max(date_words.size().x) + 40.0);
        let place = |ui: &mut Ui, at: Pos2, text: &str, galley: std::sync::Arc<Galley>, main: bool| {
            let area = Rect::from_min_size(at, galley.size());
            let shown = ui.interact(area, Id::unique(("banner", main, at.y as i32)), Sense::hover());
            shown.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
            if main {
                shown.ctx.accesskit_node_builder(shown.id, |node| node.set_role(eframe::egui::accesskit::Role::Heading));
            }
            ui.painter().galley(at, galley, look.on_rail);
        };
        let words = hello_words.size().y + date_words.size().y + 4.0;
        let top = rect.center().y - words / 2.0;
        let under = top + hello_words.size().y + 4.0;
        place(ui, pos2(left, top), &hello, hello_words, true);
        place(ui, pos2(rect.left() + 24.0, rect.center().y - time_words.size().y / 2.0), &time, time_words, false);
        place(ui, pos2(left, under), &date, date_words, false);
    }

    /// One box for everything: files, the internet, and the assistant.
    fn home_search(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let label = if self.brain.is_connected() { "Ask me anything, or search your files and the internet" } else { "Search your files and the internet, or tell me what to do" };
        let names = self.own_names(&self.ask);
        let (files, before) = (&self.files, &self.words.before);
        let go = widgets::search(ui, &look, label, &mut self.ask, false, &|typed| suggest::for_home(typed, files, before, &names));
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
        if !known && self.show_found(text, None, self.brain.is_connected(), ctx) {
            return;
        }
        if known || self.brain.is_connected() {
            self.request(text, ctx);
        } else if self.chat.open {
            // Asked of Companion, and not typed into the box for searching.
            self.not_sure(text);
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
        let names: Vec<&str> = self.circle.people.living().map(|person| person.first_name()).take(3).collect();
        let people = if names.is_empty() { "Family and friends".to_owned() } else { names.join(", ") };
        let hobby = self.hobby_said();
        let playing = brief(&self.player_about());
        let tiles = [
            Tile { icon: Some(Icon::Weather), title: "Weather", about: &weather, kind: Kind::Open },
            Tile { icon: Some(Icon::News), title: "News", about: &headline, kind: Kind::Open },
            Tile { icon: Some(Icon::Calendar), title: "Calendar", about: &next, kind: Kind::Open },
            Tile { icon: Some(Icon::People), title: "Contacts", about: &people, kind: Kind::Open },
            Tile { icon: Some(Icon::Music), title: "Music", about: &playing, kind: Kind::Open },
            Tile { icon: Some(Icon::Dice), title: "Games", about: self.games_said(), kind: Kind::Open },
            Tile { icon: Some(Icon::Leaf), title: "Hobbies", about: &hobby, kind: Kind::Open },
            Tile { icon: Some(Icon::Shield), title: "Is this a scam?", about: "Check a message", kind: Kind::Open },
        ];
        if let Some(index) = layout::apps(ui, &look, &tiles, (layout::room_left(ui, 146.0 * look.scale) / 2.0 - 10.0).clamp(0.0, 124.0)) {
            let page = [Page::Weather, Page::News, Page::Calendar, Page::People, Page::Player, Page::Games, Page::Hobbies, Page::Scam][index];
            self.go(page, ctx);
            self.say(format!("This is {}.", crate::app::page_name(page)));
        }
    }

    /// The newest files, to go back to with one press.
    fn carry_on_with(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context, most: usize) {
        let look = self.look;
        // A programme that is half watched comes before the files, or an idea for one.
        let begun = self.watch.shelf.carry_on().next().filter(|_| self.watch.shelf.on).cloned();
        let idea = if begun.is_none() && self.watch.shelf.on { self.watch.ideas().into_iter().next() } else { None };
        let watch = begun.as_ref().map(|one| (one.show.name.clone(), one.place())).or_else(|| idea.as_ref().map(|show| (show.name.clone(), "You might like this".to_owned())));
        let first = usize::from(watch.is_some());
        let items: Vec<Item> = self.files.iter().take(most - first).cloned().collect();
        let (mut open, mut all, mut go) = (None, false, false);
        widgets::panel(ui, &look, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            all = widgets::title_and_link(ui, &look, "Carry on with", "See all my files");
            if items.is_empty() && watch.is_none() {
                let text = if self.is_looking_for_files() { "Looking through your files…" } else { "Your letters, documents and pictures will show here." };
                widgets::ink(ui, &look, text, 19.0, false);
            }
            layout::blocks(ui, &look, items.len() + first, 170.0, most, |ui, index, width| {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    if let Some((name, about)) = watch.as_ref().filter(|_| index == 0) {
                        let about = if about.is_empty() { "Carry on watching" } else { about };
                        let shown = widgets::row_with(ui, &look, Icon::Television, name, about, "Watch", false);
                        go = shown.clicked();
                        return;
                    }
                    let item = &items[index - first];
                    if widgets::row_with(ui, &look, kind_icon(Some(item.kind)), &item.name, &day(item.changed), "Open", false).clicked() {
                        open = Some(item.clone());
                    }
                });
            });
        });
        if go {
            match (begun, idea) {
                (Some(watched), _) => self.go_on_watching(watched, ctx),
                (_, Some(show)) => self.look_at_show(show, None, ctx),
                _ => {}
            }
        } else if let Some(item) = open {
            self.open_item(&item, ctx);
        } else if all {
            self.go(Page::Files, ctx);
        }
    }

    /// What is on today, and anything that needs the user.
    fn today_panel(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context, rows: usize, height: f32) {
        let look = self.look;
        let now = intent::today();
        let mut today: Vec<companion_core::calendar::Event> = self.days.all.on(now).into_iter().cloned().collect();
        // What is finished goes to the end.
        today.sort_by_key(|event| event.done.contains(&now));
        let count = today.len();
        let mut notices: Vec<(Icon, String, String, Option<To>)> = Vec::new();
        for (date, event) in self.days.all.coming(crate::calendar::now(), 2, 6).into_iter().filter(|(date, _)| *date != now).take(2) {
            let day = "Tomorrow";
            let about = event.time.map_or_else(|| day.to_owned(), |time| format!("{day} at {}", clock(time)));
            notices.push((sort_icon(event.sort), event.title.clone(), about, Some(To::Day(date))));
        }
        if self.around.is_cut_off() {
            notices.push((Icon::Wifi, "The internet is not working".into(), "See what can be done".into(), Some(To::Part(Part::Around))));
        }
        if let Some(percent) = self.low_battery() {
            notices.push((Icon::Power, "Plug in the computer".into(), format!("The battery is at {percent}%"), None));
        }
        let plan = &self.devices.plan;
        if plan.is_late(intent::today()) {
            let about = format!("Plug in “{}” for a new backup", plan.drive_name);
            notices.push((Icon::Backup, "Your backup is getting old".into(), about, Some(To::Part(Part::Backups))));
        }
        if self.updates.ready().is_some() {
            notices.push((Icon::Star, "New version ready".into(), "It takes about a minute".into(), Some(To::Part(Part::Updates))));
        }
        if self.brain.services.on && !self.brain.is_connected() && !self.brain.is_checking() {
            notices.push((Icon::Assistant, "Finish connecting the AI".into(), format!("{} still needs something", self.brain.name()), Some(To::Part(Part::Assistant))));
        }
        if self.speech.is_possible() && !self.speech.is_ready() && self.download.is_none() {
            notices.push((Icon::Speaker, "Get the realistic voice".into(), "So that we can talk".into(), Some(To::Part(Part::Voice))));
        }
        if !self.vault.has_pin() {
            notices.push((Icon::Lock, "Choose a PIN".into(), "Keeps money and passwords private".into(), Some(To::Part(Part::Privacy))));
        }
        // Tomorrow comes after anything that needs doing now.
        notices.sort_by_key(|notice| matches!(notice.3, Some(To::Day(_))));
        let (mut go, mut done, mut week) = (None, None, false);
        let top = ui.cursor().top();
        widgets::panel(ui, &look, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let said = match count {
                0 => String::new(),
                1 => "1 thing".to_owned(),
                _ => format!("{count} things"),
            };
            widgets::title_and_note(ui, &look, "Today", &said);
            if today.is_empty() && notices.is_empty() {
                widgets::ink(ui, &look, "Nothing needs you today.", 20.0, false);
            }
            // Something that needs the user always has a place.
            let events = rows.saturating_sub(notices.len().min(1)).max(1);
            for event in today.iter().take(events) {
                let finished = event.done.contains(&now);
                let time = event.time.map_or_else(|| "All day".to_owned(), clock);
                let about = if finished { format!("{time}, done") } else { time };
                let label = if finished { "Not done" } else { "Done" };
                let button = widgets::small_width(ui, &look, false, label) + 10.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let width = ui.available_width() - button;
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        widgets::row(ui, &look, sort_icon(event.sort), &event.title, &about, "");
                    });
                    let shown = widgets::small(ui, &look, label, look.surface, look.ink);
                    ui.ctx().accesskit_node_builder(shown.id, |node| node.set_label(format!("{label}: {}", event.title)));
                    if shown.clicked() {
                        done = Some((event.id, !finished));
                    }
                });
            }
            let left = rows.saturating_sub(today.len().min(events));
            for (icon, title, about, part) in notices.iter().take(left) {
                if widgets::row(ui, &look, *icon, title, about, if part.is_some() { "Open" } else { "" }).clicked() {
                    go = *part;
                }
            }
            let more = today.len().saturating_sub(events) + notices.len().saturating_sub(left);
            if more > 0 {
                widgets::ink(ui, &look, &format!("{more} more after these."), 17.0, false);
            }
            // At the foot of the panel, wherever that is.
            let link = 40.0 * look.scale;
            ui.add_space((height - (ui.cursor().top() - top) - link - 34.0).max(0.0));
            week = widgets::link(ui, &look, "See the whole week").clicked();
        });
        match done {
            Some((id, true)) => {
                self.reminder_seen(id, now, None, true);
                self.say("Well done. I have ticked that off.");
            }
            Some((id, false)) => {
                if let Some(event) = self.days.all.events.iter_mut().find(|event| event.id == id) {
                    event.done.remove(&now);
                    event.ticked.remove(&now);
                }
                self.keep_calendar();
                self.say("I have put that back.");
            }
            None => {}
        }
        if week {
            self.go(Page::Calendar, ctx);
            return;
        }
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
