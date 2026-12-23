use crate::{
    app::App,
    widgets::{self, Icon},
};
use companion_platform as platform;
use eframe::egui::Ui;

const COMPANIES: [(&str, &str, &str); 4] = [
    ("BT Email", "Addresses ending btinternet.com or btopenworld.com", "https://email.bt.com/mail/"),
    ("Yahoo Mail", "Addresses ending yahoo.co.uk or yahoo.com", "https://mail.yahoo.com/"),
    ("Gmail", "Addresses ending gmail.com", "https://mail.google.com/"),
    ("Outlook", "Addresses ending outlook.com, hotmail.com or live.co.uk", "https://outlook.live.com/mail/"),
];

impl App {
    /// Until Companion has its own email, this opens the company's real page.
    pub fn email_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::heading(ui, &look, "Email");
        widgets::words(ui, &look, "Who is your email with? I will open their own page for you to sign in.");
        ui.add_space(6.0);
        let width = (ui.available_width() - 14.0) / 2.0;
        for row in COMPANIES.chunks(2) {
            ui.horizontal_top(|ui| {
                for (name, about, address) in row {
                    if widgets::card(ui, &look, Icon::Mail, name, about, width).clicked() {
                        match platform::open_web(address) {
                            Ok(()) => self.say(format!("I am opening {name}. Press the Home button on the screen to come back here.")),
                            Err(why) => self.say(why),
                        }
                    }
                }
            });
        }
        ui.add_space(8.0);
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Before you press a link in an email", 22.0, true);
            for rule in [
                "Were you expecting it? If not, leave it alone.",
                "Does it ask for money, a password or a code? Ring the company on a number you already have.",
                "Not sure? Ask someone you trust before you press anything.",
            ] {
                widgets::ink(ui, &look, &format!("•  {rule}"), 20.0, false);
            }
        });
    }
}
