//! Family, friends and helpers: large tiles, and everything else in pop-ups.

use crate::{
    app::App,
    layout::{self, Kind, Tile},
    people::TROUBLES,
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use companion_core::people::{Person, asking, room_service};
use companion_platform as platform;
use eframe::egui::{Role, Ui, WidgetInfo};

impl App {
    pub fn people_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::header(ui, &look, "My people", "Press a name to call, write or ask for help.", |ui| {
            if widgets::small(ui, &look, "How this computer is", look.navigation, look.on_dark).clicked() {
                self.open_sheet(Sheet::ForHelper);
            }
            if widgets::small_with(ui, &look, Some(Icon::Add), "Add somebody", look.accent, look.on_accent).clicked() {
                self.circle.form = Person { helper: self.circle.people.helpers().next().is_none(), ..Person::default() };
                self.circle.wrong = None;
                self.open_sheet(Sheet::Person);
            }
        });
        if let Some(name) = self.circle.calling().map(str::to_owned) {
            let mut end = false;
            widgets::banner(ui, &look, look.alert, look.on_alert, &format!("Your video call with {name} is open. They can see and hear you."), &["End the call"], |_| end = true);
            if end {
                self.end_call();
            }
        }
        if self.circle.people.0.is_empty() {
            widgets::subheading(ui, &look, "Nobody is here yet");
            return widgets::words(ui, &look, "Add your family, friends, and somebody who helps with the computer. Then you can call, write to them or ask for help with one press.");
        }
        let count = self.circle.people.0.len();
        let columns = layout::columns(ui.available_width(), 290.0 * look.scale, ui.spacing().item_spacing.x, count, 4);
        let shown = columns * layout::rows_that_fit(ui, 86.0 * look.scale, 2, 60.0);
        let pages = count.div_ceil(shown);
        self.list_page = self.list_page.min(pages - 1);
        let start = self.list_page * shown;
        let list = &self.circle.people.0[start..(start + shown).min(count)];
        let abouts: Vec<String> = list
            .iter()
            .map(|person| match (person.who.as_str(), person.helper) {
                ("", true) => "Helps with the computer".to_owned(),
                (who, true) => format!("{who}, helps with the computer"),
                (who, false) => who.to_owned(),
            })
            .collect();
        let tiles: Vec<Tile> = list.iter().zip(&abouts).map(|(person, about)| Tile { icon: Some(if person.helper { Icon::Help } else { Icon::People }), title: &person.name, about, kind: Kind::Open }).collect();
        if let Some(index) = layout::filled(ui, &look, 290.0, 4, &tiles, 60.0, 130.0) {
            let id = self.circle.people.0[start + index].id;
            self.open_sheet(Sheet::Reach(id));
        }
        layout::page_turner(ui, &look, &mut self.list_page, pages);
    }

    pub fn person_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let form = &mut self.circle.form;
        let mut changed = false;
        layout::blocks(ui, &look, 4, 300.0, 2, |ui, index, width| {
            ui.vertical(|ui| {
                ui.set_width(width);
                changed |= match index {
                    0 => widgets::wording(ui, &look, "Their name", &mut form.name, width - 4.0, true),
                    1 => widgets::wording(ui, &look, "Who they are, such as daughter", &mut form.who, width - 4.0, true),
                    2 => widgets::field(ui, &look, "Phone number", &mut form.phone, width - 4.0, true),
                    _ => widgets::field(ui, &look, "Email address", &mut form.email, width - 4.0, true),
                }
                .changed();
            });
        });
        let width = ui.available_width() - 4.0;
        changed |= widgets::field(ui, &look, "A link to your video room, if you have one. They can send it to you", &mut form.room, width, true).changed();
        let on = form.helper;
        let words = if on { "They help me with this computer: Yes" } else { "They help me with this computer: No" };
        let shown = widgets::small(ui, &look, words, if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
        shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, "They help me with this computer"));
        if shown.clicked() {
            form.helper = !on;
        }
        if changed {
            self.circle.wrong = None;
        }
        if let Some(wrong) = self.circle.wrong {
            widgets::subheading(ui, &look, wrong);
        }
        let id = self.circle.form.id;
        let (mut save, mut remove) = (false, false);
        ui.horizontal_wrapped(|ui| {
            save = widgets::button(ui, &look, None, "Save", Style::Main).clicked();
            remove = id != 0 && widgets::button(ui, &look, None, "Take them out of the list", Style::Outline).clicked();
        });
        if save {
            self.keep_person(&ctx);
        } else if remove {
            self.forget_person(id, &ctx);
        }
    }

    pub fn reach_sheet(&mut self, ui: &mut Ui, id: u64) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(person) = self.circle.people.get(id).cloned() else { return widgets::words(ui, &look, "They are not in your list.") };
        let first = person.name.split_whitespace().next().unwrap_or_default().to_owned();
        if !person.phone.is_empty() {
            widgets::words(ui, &look, "Their phone number is");
            // Large enough to read while holding the telephone.
            let number = ui.label(eframe::egui::RichText::new(&person.phone).font(look.bold(46.0)).color(look.on_dark));
            number.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Phone number {}", person.phone)));
        }
        let (mut call, mut write, mut waiting, mut help, mut change) = (false, false, false, false, false);
        if let Some(service) = room_service(&person.room) {
            widgets::subheading(ui, &look, &format!("Video call by {service}"));
            if platform::can_call() {
                widgets::words(ui, &look, &format!("Your camera and microphone will be on, so {first} will see and hear you."));
            } else {
                widgets::words(ui, &look, "Video calls need Firefox, which is free. A helper can install it from Software.");
            }
            ui.horizontal_wrapped(|ui| {
                call = platform::can_call() && widgets::button(ui, &look, Some(Icon::Camera), "Start the video call", Style::Main).clicked();
                waiting = !person.email.is_empty() && widgets::button(ui, &look, None, &format!("Email {first} that I am there"), Style::Outline).clicked();
            });
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if person.helper {
                help = widgets::button(ui, &look, Some(Icon::Help), &format!("Ask {first} for help"), Style::Main).clicked();
            }
            write = !person.email.is_empty() && widgets::button(ui, &look, Some(Icon::Mail), "Write an email", Style::Outline).clicked();
            change = widgets::button(ui, &look, None, "Change this", Style::Outline).clicked();
        });
        if call {
            self.start_call(&person.room, &person.name, &ctx);
        } else if waiting {
            let body = format!("Hello {first},\n\nI am in our video room now. Come and join me:\n{}\n", person.room);
            self.write_to(&person, "I am in our video room", body, &ctx);
        } else if write {
            self.write_to(&person, "", format!("Hello {first},\n\n"), &ctx);
        } else if help {
            self.circle.trouble.clear();
            self.open_sheet(Sheet::AskHelp(id));
        } else if change {
            self.circle.form = person;
            self.circle.wrong = None;
            self.open_sheet(Sheet::Person);
        }
    }

    pub fn ask_help_sheet(&mut self, ui: &mut Ui, id: u64) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(person) = self.circle.people.get(id).cloned() else { return widgets::words(ui, &look, "They are not in your list.") };
        let first = person.name.split_whitespace().next().unwrap_or_default().to_owned();
        ui.horizontal_wrapped(|ui| {
            for trouble in TROUBLES {
                if widgets::small(ui, &look, trouble, look.surface, look.ink).clicked() {
                    self.circle.trouble = format!("{trouble}.");
                }
            }
        });
        let width = ui.available_width() - 4.0;
        widgets::wording(ui, &look, "Or say it in your own words", &mut self.circle.trouble, width, true);
        let on = self.circle.with_facts;
        let name = "Also tell them how this computer is";
        let shown = widgets::small(ui, &look, &format!("{name}: {}", if on { "Yes" } else { "No" }), if on { look.surface } else { look.navigation }, if on { look.ink } else { look.on_dark });
        shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
        if shown.clicked() {
            self.circle.with_facts = !on;
        }
        widgets::words(ui, &look, "You will see the whole email before it goes. It has nothing about your money, emails or passwords.");
        let mut write = false;
        ui.horizontal_wrapped(|ui| {
            write = !person.email.is_empty() && widgets::button(ui, &look, Some(Icon::Mail), &format!("Write to {first}"), Style::Main).clicked();
            if !person.phone.is_empty() {
                ui.label(eframe::egui::RichText::new(format!("Or ring {}", person.phone)).font(look.bold(26.0)).color(look.on_dark));
            }
        });
        if write {
            let trouble = if self.circle.trouble.trim().is_empty() { "Something is not right, and I would like some help." } else { &self.circle.trouble };
            let facts = self.facts();
            let body = asking(&person.name, &self.settings.name, trouble, on.then_some(&facts));
            self.write_to(&person, "Please could you help me with my computer?", body, &ctx);
        }
    }

    pub fn for_helper_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::words(ui, &look, "For somebody who is helping. Money, email and passwords stay locked by the PIN.");
        let facts = self.facts();
        widgets::panel(ui, &look, |ui| {
            for fact in &facts {
                widgets::ink(ui, &look, fact, 20.0, false);
            }
        });
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for (index, name) in ["Copy this", "Internet and sound", "Printers and devices", "Backups", "Normal desktop"].iter().enumerate() {
                if widgets::small(ui, &look, name, look.navigation, look.on_dark).clicked() {
                    picked = Some(index);
                }
            }
        });
        use super::settings::Part;
        match picked {
            Some(0) => {
                ctx.copy_text(facts.join("\n"));
                self.say("Copied.");
            }
            Some(1) => self.open_settings(Part::Around, &ctx),
            Some(2) => {
                self.go(companion_core::intent::Page::Files, &ctx);
                self.devices.screen = crate::devices::Screen::List;
            }
            Some(3) => self.open_settings(Part::Backups, &ctx),
            Some(_) => {
                self.close_sheets(&ctx);
                self.dialog = Some(crate::app::Dialog::ReturnToWindows);
            }
            None => {}
        }
    }
}
