use crate::{
    app::{App, Dialog},
    widgets::{self, Style},
};
use companion_core::settings::{Profile, Settings, StartMode};
use companion_platform as platform;
use eframe::egui::Ui;

impl App {
    pub fn settings_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let before = self.settings.clone();
        widgets::heading(ui, &look, "Settings");
        widgets::words(ui, &look, "Changes happen straight away and are saved for you.");

        widgets::subheading(ui, &look, "Size of the writing");
        for (label, size) in Settings::TEXT_SIZES {
            let on = (self.settings.text_scale - size).abs() < 0.01;
            if widgets::choice(ui, &look, label, "", on, true).clicked() {
                self.settings.text_scale = size;
            }
        }

        widgets::subheading(ui, &look, "Seeing and hearing");
        let toggle = |ui: &mut Ui, label: &str, about: &str, value: &mut bool| {
            if widgets::choice(ui, &look, label, about, *value, false).clicked() {
                *value = !*value;
            }
        };
        toggle(ui, "Stronger colours", "Black and white, with clear edges", &mut self.settings.high_contrast);
        toggle(ui, "Speak to me", "Reads my messages aloud. They are always written too", &mut self.settings.speak);
        toggle(ui, "Moving orb", "Turn this off to keep the screen still", &mut self.settings.animations);
        toggle(ui, "Background picture", "Turn this off for a plain background", &mut self.settings.picture);
        toggle(ui, "Instructions on every screen", "Tells you where you are and what to do next", &mut self.settings.guided);

        widgets::subheading(ui, &look, "How fast I speak");
        for (label, rate) in [("Slow", -5), ("Steady", -2), ("Normal", 0)] {
            if widgets::choice(ui, &look, label, "", self.settings.speech_rate == rate, true).clicked() {
                self.settings.speech_rate = rate;
                self.read_aloud("This is how fast I will speak.");
            }
        }

        widgets::subheading(ui, &look, "Quick set-up");
        for profile in Profile::ALL {
            if widgets::choice(ui, &look, profile.name(), profile.description(), self.settings.profile == profile, true).clicked() {
                self.settings.apply_profile(profile);
            }
        }

        widgets::subheading(ui, &look, "Your name");
        widgets::field(ui, &look, "What should I call you?", &mut self.settings.name, 460.0, true);

        if self.settings != before {
            let speech_on = self.settings.speak && !before.speak;
            self.settings_changed(&ctx);
            if speech_on {
                self.say("I will read my messages aloud from now on.");
            } else if before.speak && !self.settings.speak {
                self.stop_speaking();
            }
        }

        widgets::subheading(ui, &look, "Starting up");
        let starts = self.starts_with_computer(ui);
        let about = "Companion opens by itself when you sign in";
        if widgets::choice(ui, &look, "Start with the computer", about, starts, false).clicked() {
            if self.set_start(!starts, StartMode::OverWindows, &ctx) {
                self.say(if starts {
                    "Companion will no longer start by itself."
                } else {
                    "Companion will start when the computer is switched on."
                });
            }
            self.check_start_again(ui);
        }
        if platform::CAN_REPLACE_DESKTOP {
            self.replace_desktop_choice(ui, starts);
        }
        ui.add_space(10.0);
        let label = format!("Go back to {}", platform::NORMAL_DESKTOP);
        if widgets::button(ui, &look, None, &label, Style::Plain).clicked() {
            self.dialog = Some(Dialog::ReturnToWindows);
        }
    }

    fn replace_desktop_choice(&mut self, ui: &mut Ui, starts: bool) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let instead = starts && self.settings.start_mode == StartMode::InsteadOfWindows;
        let about = "For a helper to choose. The normal desktop does not load at all";
        if widgets::choice(ui, &look, "Start instead of Windows", about, instead, false).clicked() {
            if instead {
                if self.set_start(true, StartMode::OverWindows, &ctx) {
                    self.say("Companion will open on top of the normal desktop again.");
                }
            } else {
                self.dialog = Some(Dialog::ReplaceWindows);
            }
        }
    }

    /// Asks the computer at most once a second rather than on every frame.
    fn starts_with_computer(&self, ui: &Ui) -> bool {
        let id = eframe::egui::Id::unique("starts with computer");
        let now = ui.input(|i| i.time);
        if let Some((at, value)) = ui.data(|data| data.get_temp::<(f64, bool)>(id)) {
            if now - at < 1.0 {
                return value;
            }
        }
        let value = platform::starts_with_computer();
        ui.data_mut(|data| data.insert_temp(id, (now, value)));
        value
    }

    fn check_start_again(&self, ui: &Ui) {
        ui.data_mut(|data| data.remove::<(f64, bool)>(eframe::egui::Id::unique("starts with computer")));
    }
}
