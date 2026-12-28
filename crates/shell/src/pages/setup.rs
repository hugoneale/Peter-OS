use crate::{
    app::App,
    layout::{self, Kind, Tile},
    pages::settings::Part,
    widgets::{self, Icon, Style},
};
use companion_core::settings::StartMode;
use companion_platform as platform;
use eframe::egui::{Align, Layout, RichText, Ui};

/// The same screens as Settings, one at a time.
const STEPS: [Option<Part>; 8] =
    [None, Some(Part::Hard), Some(Part::Reading), Some(Part::Looks), Some(Part::Voice), Some(Part::Assistant), Some(Part::Privacy), Some(Part::Starting)];

impl App {
    /// Shown once, the first time Companion is opened.
    pub fn setup_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let Some(part) = STEPS[self.setup_step.min(STEPS.len() - 1)] else {
            let width = ui.available_width().min(860.0);
            ui.vertical(|ui| {
                ui.set_max_width(width);
                self.logo(ui, 112.0);
                ui.add_space(6.0);
                widgets::heading(ui, &look, "Welcome to Companion Desktop");
                widgets::words(ui, &look, "Let us set this up together. There are a few short questions, and you can change every answer later in Settings.");
                widgets::words(ui, &look, "If you are not sure about one, just press Next.");
                widgets::words(ui, &look, "If you can't see this screen, press the space bar.");
                ui.add_space(10.0);
                widgets::field(ui, &look, "What should I call you? You can leave this empty.", &mut self.settings.name, 460.0, true);
            });
            return;
        };
        widgets::heading(ui, &look, part.title());
        self.settings_part_page(ui, part);
    }

    /// Which step this is, for somebody who hears it.
    pub fn setup_said(&self) -> String {
        let step = self.setup_step.min(STEPS.len() - 1);
        let title = STEPS[step].map_or("Welcome to Companion Desktop", Part::title);
        let keys = match STEPS[step] {
            Some(Part::Hard) => " Press Tab to hear each one, and Enter to choose it.",
            _ => "",
        };
        format!("Step {} of {}. {title}.{keys} Next is the last button.", step + 1, STEPS.len())
    }

    /// Always in the same place, so nobody has to scroll to carry on.
    pub fn setup_bar(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let last = self.setup_step + 1 == STEPS.len();
        let mut step = self.setup_step;
        ui.horizontal(|ui| {
            let text = format!("Step {} of {}", step + 1, STEPS.len());
            ui.label(RichText::new(text).font(look.bold(20.0)).color(look.on_dark));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // The recovery code is only shown once, so it can't be skipped past.
                if self.pin.is_showing_code() {
                    widgets::words(ui, &look, "Press “I have it safely” first");
                    return;
                }
                if last {
                    if widgets::button(ui, &look, Some(Icon::Home), "Finish", Style::Main).clicked() {
                        self.finish_setup(&ctx);
                        self.say("All done. Choose something, or tell me what you need.");
                    }
                } else if widgets::button(ui, &look, None, "Next", Style::Main).clicked() {
                    step += 1;
                }
                if step > 0 && self.setup_step > 0 && widgets::button(ui, &look, None, "Back", Style::Outline).clicked() {
                    step = self.setup_step - 1;
                }
            });
        });
        if step != self.setup_step {
            self.settings_changed(&ctx);
            self.pin = Default::default();
            self.setup_step = step;
        }
    }

    pub fn starting_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::panel(ui, &look, |ui| {
            for line in [
                "Companion can open by itself each time you sign in to this computer.",
                &format!("The {} button is always on the left. It takes you straight back.", platform::LEAVE_BUTTON),
                &format!("This changes your own account only. {}", platform::HOW_TO_REMOVE),
            ] {
                widgets::ink(ui, &look, line, 20.0, false);
            }
        });
        let starts = self.starts_with_computer(ui);
        let tile = Tile { icon: Some(Icon::Power), title: "Start with the computer", about: "Companion opens by itself when you sign in", kind: Kind::Switch(starts) };
        if layout::tiles(ui, &look, 400.0, 1, &[tile]).is_some() {
            if self.set_start(!starts, StartMode::OverWindows, &ctx) {
                self.say(if starts { "Companion will no longer start by itself." } else { "Companion will start when the computer is switched on." });
            }
            self.check_start_again(ui);
        }
        if platform::CAN_REPLACE_DESKTOP {
            self.replace_desktop_choice(ui, starts);
        }
    }
}
