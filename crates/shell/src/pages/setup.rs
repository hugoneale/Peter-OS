use crate::{
    app::App,
    orb::{self, Mood},
    widgets::{self, Icon, Style},
};
use companion_core::settings::{Profile, StartMode};
use companion_platform as platform;
use eframe::egui::{Context, Rect, Ui, vec2};

impl App {
    /// Shown once, the first time Companion is opened.
    pub fn setup_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let time = if self.settings.animations { ui.input(|i| i.time) as f32 } else { 0.0 };
        let area = ui.max_rect();
        let orb_area = Rect::from_min_size(area.right_top() - vec2(330.0, 0.0), vec2(320.0, 320.0));
        orb::paint(ui.painter(), orb_area, &look, Mood::Ready, time, 0.0);
        let width = (ui.available_width() - 350.0).max(400.0);
        ui.vertical(|ui| {
            ui.set_max_width(width);
            self.setup_steps(ui, &ctx);
        });
    }

    fn setup_steps(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        if self.setup_step == 0 {
            widgets::heading(ui, &look, "Welcome to Companion Desktop");
            widgets::words(ui, &look, "How would you like it to look and sound? You can change this at any time.");
            for profile in Profile::ALL {
                let on = self.settings.profile == profile;
                if widgets::choice(ui, &look, profile.name(), profile.description(), on, true).clicked() {
                    self.settings.apply_profile(profile);
                    self.settings_changed(ctx);
                    self.say(format!("{}. {}.", profile.name(), profile.description()));
                }
            }
            widgets::field(ui, &look, "What should I call you? You can leave this empty.", &mut self.settings.name, 460.0, true);
            ui.add_space(6.0);
            if widgets::button(ui, &look, None, "Next", Style::Main).clicked() {
                self.settings_changed(ctx);
                self.setup_step = 1;
            }
            return;
        }
        widgets::heading(ui, &look, "Start with the computer?");
        widgets::panel(ui, &look, |ui| {
            for line in [
                "Companion can open by itself each time you sign in to this computer.",
                &format!("The {} button is always on the left. It takes you straight back.", platform::LEAVE_BUTTON),
                &format!("This changes your own account only. {}", platform::HOW_TO_REMOVE),
            ] {
                widgets::ink(ui, &look, line, 20.0, false);
            }
        });
        ui.add_space(6.0);
        if widgets::button(ui, &look, Some(Icon::Power), "Yes, start with the computer", Style::Main).clicked() {
            if self.set_start(true, StartMode::OverWindows, ctx) {
                self.finish_setup(ctx);
                self.say("All done. Companion will start when the computer is switched on.");
            } else {
                self.setup_step = 2;
            }
        }
        if self.setup_step == 2 {
            widgets::words(ui, &look, "I could not set that up. You can carry on, and try again later in Settings.");
        }
        if widgets::button(ui, &look, None, "Not now, just show me", Style::Plain).clicked() {
            self.finish_setup(ctx);
        }
        if widgets::button(ui, &look, None, "Back", Style::Outline).clicked() {
            self.setup_step = 0;
        }
    }
}
