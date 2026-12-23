use super::files::day;
use crate::{
    app::{App, greeting},
    pages::settings::Part,
    widgets::{self, Icon, Style},
};
use chrono::Local;
use companion_core::{
    files::{Item, Kind, Search},
    intent::{self, Intent, Page},
};
use eframe::egui::{Align, Key, Layout, RichText, Ui};

impl App {
    pub fn home_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let name = self.settings.name.trim();
        let hello = if name.is_empty() { format!("{}.", greeting()) } else { format!("{}, {name}.", greeting()) };
        let now = Local::now();
        ui.horizontal_top(|ui| {
            let width = ui.available_width();
            ui.vertical(|ui| {
                ui.set_width(width * 0.44);
                ui.add_space(8.0);
                ui.label(RichText::new(hello).font(look.bold(38.0)).color(look.on_dark));
                widgets::words(ui, &look, "What would you like to do?");
            });
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // Already very large, so it grows less than other words do.
                let grow = 1.0 / look.scale.sqrt();
                let time = now.format("%-I:%M %p").to_string();
                ui.label(RichText::new(time).font(look.bold(92.0 * grow)).color(look.on_dark));
                let date = now.format("%A %-d %B %Y").to_string();
                ui.label(RichText::new(date).font(look.bold(34.0 * grow)).color(look.on_dark));
            });
        });
        ui.add_space(6.0);
        self.home_search(ui, &ctx);
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() - 14.0) / 2.0;
            ui.vertical(|ui| {
                ui.set_width(width);
                self.recent_files(ui, &ctx);
            });
            ui.vertical(|ui| {
                ui.set_width(width);
                self.notices(ui, &ctx);
            });
        });
    }

    /// One box for everything: files, the internet, and the assistant.
    fn home_search(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let mut go = false;
        ui.horizontal(|ui| {
            let buttons = if self.can_talk() { 292.0 } else { 134.0 } * look.scale;
            let width = ui.available_width() - buttons - 34.0;
            let label = if self.brain.is_connected() { "Ask me anything, or search your files and the internet" } else { "Search your files and the internet, or tell me what to do" };
            let typed = widgets::field(ui, &look, label, &mut self.ask, width, true);
            go = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.vertical(|ui| {
                ui.add_space(24.0 * look.scale + 6.0);
                ui.horizontal(|ui| {
                    go |= widgets::button(ui, &look, None, "Search", Style::Main).clicked();
                    if self.is_talking() {
                        if widgets::button(ui, &look, Some(Icon::Microphone), "End", Style::Plain).clicked() {
                            self.end_talking("Goodbye. Press Talk whenever you need me.");
                        }
                    } else if self.can_talk() && widgets::button(ui, &look, Some(Icon::Microphone), "Speak", Style::Plain).clicked() {
                        self.start_talking(ctx);
                    }
                });
            });
        });
        if go {
            let text = std::mem::take(&mut self.ask);
            self.search_everything(&text, ctx);
        }
    }

    pub fn search_everything(&mut self, text: &str, ctx: &eframe::egui::Context) {
        if text.trim().is_empty() {
            return self.say("Please type what you need first.");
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

    fn recent_files(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let items: Vec<Item> = self.files.iter().take(3).cloned().collect();
        let mut open = None;
        let mut all = false;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Recent files", 24.0, true);
            if items.is_empty() {
                let text = if self.is_looking_for_files() { "Looking through your files…" } else { "Your letters, documents and pictures will show here." };
                widgets::ink(ui, &look, text, 20.0, false);
            }
            for item in &items {
                let icon = match item.kind {
                    Kind::Document => Icon::Document,
                    Kind::Spreadsheet => Icon::Grid,
                    Kind::Presentation => Icon::Slides,
                    Kind::Photo => Icon::Photo,
                };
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

    /// Things that need the user. Email and calendar will add theirs here.
    fn notices(&mut self, ui: &mut Ui, ctx: &eframe::egui::Context) {
        let look = self.look;
        let mut notices: Vec<(Icon, &str, String, Option<Part>)> = Vec::new();
        if let Some(percent) = self.low_battery() {
            notices.push((Icon::Power, "Plug in the computer", format!("The battery is at {percent}%"), None));
        }
        if self.brain.services.on && !self.brain.is_connected() && !self.brain.is_checking() {
            notices.push((Icon::Orb, "Finish connecting the AI", format!("{} still needs something", self.brain.name()), Some(Part::Assistant)));
        }
        if companion_voice::Speech::POSSIBLE && !self.speech.is_ready() && self.download.is_none() {
            notices.push((Icon::Speaker, "Get the realistic voice", "So that we can talk".into(), Some(Part::Voice)));
        }
        if !self.vault.has_pin() {
            notices.push((Icon::Lock, "Choose a PIN", "Keeps money and passwords private".into(), Some(Part::Privacy)));
        }
        let mut go = None;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Notifications and upcoming", 24.0, true);
            if notices.is_empty() {
                widgets::ink(ui, &look, "Nothing needs you today.", 20.0, false);
            }
            for (icon, title, about, part) in notices.iter().take(3) {
                if widgets::row(ui, &look, *icon, title, about, if part.is_some() { "Open" } else { "" }).clicked() {
                    go = *part;
                }
            }
        });
        if let Some(part) = go {
            self.open_settings(part, ctx);
        }
    }
}
