use crate::{
    app::{App, greeting},
    orb,
    widgets::{self, Icon, Style},
};
use chrono::Local;
use companion_core::intent::Page;
use companion_platform as platform;
use eframe::egui::{Key, RichText, Sense, Ui, vec2};

impl App {
    pub fn home_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let name = self.settings.name.trim();
        let hello = if name.is_empty() { format!("{}.", greeting()) } else { format!("{}, {name}.", greeting()) };
        ui.horizontal_top(|ui| {
            let orb_size = 290.0;
            let left = ui.available_width() - orb_size - 14.0;
            ui.vertical(|ui| {
                ui.set_width(left);
                ui.label(RichText::new(hello).font(look.bold(38.0)).color(look.on_dark));
                widgets::words(ui, &look, &Local::now().format("%A, %-d %B").to_string());
                ui.add_space(8.0);
                widgets::heading(ui, &look, "What would you like to do?");
                ui.add_space(4.0);
                if !platform::CAN_LISTEN {
                    // Typing below is the only way to ask here.
                } else if self.is_listening() {
                    if widgets::button(ui, &look, Some(Icon::Microphone), "Stop listening", Style::Plain).clicked() {
                        self.stop_listening();
                    }
                } else if widgets::button(ui, &look, Some(Icon::Microphone), "Press here, then speak", Style::Main).clicked() {
                    self.listen(&ctx);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let button_room = 130.0 * look.scale;
                    let width = ui.available_width() - button_room;
                    let typed = widgets::field(ui, &look, if platform::CAN_LISTEN { "Or type what you need" } else { "Tell me what you need" }, &mut self.ask, width, true);
                    let entered = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let pressed = ui
                        .vertical(|ui| {
                            ui.add_space(24.0 * look.scale + 6.0);
                            widgets::button(ui, &look, None, "Ask", Style::Plain).clicked()
                        })
                        .inner;
                    if entered || pressed {
                        let text = std::mem::take(&mut self.ask);
                        if text.trim().is_empty() {
                            self.say("Please type what you need first.");
                        } else {
                            self.request(&text, &ctx);
                        }
                    }
                });
            });
            let (area, _) = ui.allocate_exact_size(vec2(orb_size, 270.0), Sense::hover());
            let time = if self.settings.animations { ui.input(|i| i.time) as f32 } else { 0.0 };
            orb::paint(ui.painter(), area, &look, self.mood(), time, 0.0);
        });
        ui.add_space(8.0);
        let cards = [
            (Icon::Globe, "Look on the internet", "Search or visit a website", Page::Internet),
            (Icon::Money, "Look after my money", "See this month and add spending", Page::Money),
            (Icon::Document, "Write a letter", "I will help you start", Page::Documents),
            (Icon::Photo, "See my photographs", "Look through your pictures", Page::Photos),
        ];
        let width = (ui.available_width() - 14.0) / 2.0;
        for row in cards.chunks(2) {
            ui.horizontal_top(|ui| {
                for (icon, title, about, page) in row {
                    if widgets::card(ui, &look, *icon, title, about, width).clicked() {
                        if *page == Page::Documents { self.new_letter(&ctx) } else { self.go(*page, &ctx) }
                    }
                }
            });
        }
    }
}
