use crate::{
    app::App,
    widgets::{self, Icon, Style},
};
use companion_platform as platform;
use eframe::egui::{Key, Ui};

impl App {
    pub fn internet_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::heading(ui, &look, "Look on the internet");
        widgets::words(ui, &look, "Type what you are looking for, or a web address.");
        ui.add_space(6.0);
        let width = ui.available_width();
        let typed = widgets::field(ui, &look, "What are you looking for?", &mut self.web, width, true);
        let entered = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if widgets::button(ui, &look, Some(Icon::Globe), "Search the internet", Style::Main).clicked() || entered {
            self.open_web();
        }
        ui.add_space(10.0);
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Staying safe", 22.0, true);
            for rule in [
                "Your bank will never ask for your full password or PIN by phone, text or email.",
                "Nobody honest will ask you to pay with gift cards, or to let them control your computer.",
                "If a page tells you to hurry, stop. Close it and ask someone you trust.",
            ] {
                widgets::ink(ui, &look, &format!("•  {rule}"), 20.0, false);
            }
            ui.add_space(6.0);
            // Say plainly what does not exist yet, so nobody relies on it.
            widgets::ink(
                ui,
                &look,
                &format!("For now this opens {}. SafeSerf's own protection is not built yet, so please take care.", platform::BROWSER),
                18.0,
                true,
            );
        });
    }
}
