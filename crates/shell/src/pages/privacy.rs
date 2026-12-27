use crate::{
    app::{App, Dialog},
    layout::{self, Kind, Tile},
    pages::settings::Group,
    sheets::Sheet,
    widgets::{self, Icon, Style},
};
use companion_core::vault::{Unlock, Vault};
use eframe::egui::{Event, Sense, Stroke, Ui, vec2};

#[derive(Default)]
pub struct PinForm {
    digits: String,
    /// The first typing of a new PIN, waiting to be typed again.
    first: Option<String>,
    choosing: bool,
    /// Shown once, straight after the PIN is set.
    code: Option<String>,
    forgotten: bool,
    typed_code: String,
}

impl PinForm {
    pub fn is_showing_code(&self) -> bool {
        self.code.is_some()
    }
}

impl App {
    /// Large number buttons. Returns the number once OK is pressed.
    fn number_pad(&mut self, ui: &mut Ui, question: &str) -> Option<String> {
        let look = self.look;
        let mut done = false;
        // The keyboard works too, unless somebody is typing in a box.
        if ui.memory(|m| m.focused().is_none()) {
            let events = ui.input(|i| i.events.clone());
            for event in events {
                match event {
                    Event::Text(text) => self.pin.digits.extend(text.chars().filter(char::is_ascii_digit)),
                    Event::Key { key: eframe::egui::Key::Backspace, pressed: true, .. } => {
                        self.pin.digits.pop();
                    }
                    Event::Key { key: eframe::egui::Key::Enter, pressed: true, .. } => done = true,
                    _ => {}
                }
            }
        }
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, question, 24.0, true);
            let (row, _) = ui.allocate_exact_size(vec2(320.0, 34.0), Sense::hover());
            for i in 0..8 {
                let at = row.left_center() + vec2(16.0 + 38.0 * i as f32, 0.0);
                if i < self.pin.digits.len() {
                    ui.painter().circle_filled(at, 12.0, look.ink);
                } else {
                    ui.painter().circle_stroke(at, 11.0, Stroke::new(1.5, look.ink_soft));
                }
            }
            let count = self.pin.digits.len();
            widgets::ink(ui, &look, &format!("{count} {} typed", if count == 1 { "number" } else { "numbers" }), 18.0, false);
            let size = vec2(104.0, 58.0 * look.scale.min(1.2));
            for row in ["123", "456", "789"] {
                ui.horizontal(|ui| {
                    for digit in row.chars() {
                        if widgets::key(ui, &look, &digit.to_string(), size, false).clicked() {
                            self.pin.digits.push(digit);
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                if widgets::key(ui, &look, "Rub out", size, false).clicked() {
                    self.pin.digits.pop();
                }
                if widgets::key(ui, &look, "0", size, false).clicked() {
                    self.pin.digits.push('0');
                }
                done |= widgets::key(ui, &look, "OK", size, true).clicked();
            });
        });
        self.pin.digits.truncate(8);
        (done && !self.pin.digits.is_empty()).then(|| std::mem::take(&mut self.pin.digits))
    }

    /// Shown in place of private records until the PIN is typed.
    pub fn locked_page(&mut self, ui: &mut Ui, title: &str) {
        let look = self.look;
        widgets::heading(ui, &look, title);
        if self.pin.forgotten {
            widgets::words(ui, &look, "Type the recovery code you wrote down or printed when you chose your PIN.");
            widgets::field(ui, &look, "Recovery code", &mut self.pin.typed_code, 520.0, true);
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &look, None, "Open my records", Style::Main).clicked() {
                    let code = std::mem::take(&mut self.pin.typed_code);
                    let result = self.vault.recover(&code);
                    self.unlocked(result, "That code did not match. Please check each letter.", ui.ctx());
                }
                if widgets::button(ui, &look, None, "Go back", Style::Outline).clicked() {
                    self.pin = PinForm::default();
                }
            });
            return;
        }
        widgets::words(ui, &look, "This is private, so it needs your PIN.");
        if let Some(pin) = self.number_pad(ui, "Type your PIN, then press OK") {
            let result = self.vault.unlock(&pin);
            self.unlocked(result, "That PIN did not match. Please try again.", ui.ctx());
        }
        if widgets::button(ui, &look, None, "I have forgotten my PIN", Style::Outline).clicked() {
            self.pin = PinForm { forgotten: true, ..PinForm::default() };
        }
    }

    fn unlocked(&mut self, result: Unlock, wrong: &'static str, ctx: &eframe::egui::Context) {
        match result {
            Unlock::Open => {
                let forgotten = self.pin.forgotten;
                self.pin = PinForm::default();
                self.vault_opened(ctx);
                if self.page == companion_core::intent::Page::Home {
                    // The answer has been given instead.
                    return;
                }
                self.say(if forgotten { "Your records are open. You can choose a new PIN in Settings, under Privacy and PIN." } else { "Thank you. That is right." });
            }
            Unlock::Wrong => self.say(wrong),
            Unlock::Wait(1) => self.say("That did not match. Please wait one minute, then try again."),
            Unlock::Wait(minutes) => self.say(format!("There have been too many tries. Please wait {minutes} minutes.")),
        }
    }

    /// Choosing, changing or removing the PIN. Used in setup and in Settings.
    pub fn pin_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        if let Some(code) = self.pin.code.clone() {
            return self.recovery_code(ui, &code);
        }
        if self.vault.has_pin() && self.vault.is_locked() {
            return self.locked_page(ui, "Privacy and PIN");
        }
        if !self.pin.choosing {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, if self.vault.has_pin() { "Your PIN is on" } else { "Would you like a PIN?" }, 24.0, true);
                for line in [
                    "A PIN keeps your email, money records and saved passwords private from anyone else who uses this computer.",
                    "They are always stored in secret code. With a PIN, they also need your number to open.",
                    "If you forget it, a recovery code will let you back in.",
                ] {
                    widgets::ink(ui, &look, line, 20.0, false);
                }
            });
            ui.horizontal_wrapped(|ui| {
                let label = if self.vault.has_pin() { "Change my PIN" } else { "Yes, choose a PIN" };
                if widgets::button(ui, &look, Some(Icon::Lock), label, Style::Main).clicked() {
                    self.pin = PinForm { choosing: true, ..PinForm::default() };
                }
                if self.vault.has_pin() && widgets::button(ui, &look, None, "Stop using a PIN", Style::Outline).clicked() {
                    self.dialog = Some(Dialog::RemovePin);
                }
            });
            if self.vault.has_pin() && self.settings.setup_done {
                self.lock_choices(ui);
            }
            if self.page == companion_core::intent::Page::Settings && self.settings.setup_done {
                self.learning_choices(ui);
            }
            return;
        }
        let question = if self.pin.first.is_some() { "Type the same PIN again" } else { "Choose a PIN of 4 to 8 numbers" };
        if let Some(pin) = self.number_pad(ui, question) {
            match self.pin.first.take() {
                None => match Vault::is_good_pin(&pin) {
                    Ok(()) => {
                        self.pin.first = Some(pin);
                        self.say("Good. Now type it once more, so we know it is right.");
                    }
                    Err(why) => self.say(why),
                },
                Some(first) if first == pin => match self.vault.set_pin(&pin) {
                    Ok(code) => {
                        self.pin = PinForm { code: Some(code), ..PinForm::default() };
                        self.say("Your PIN is set. Please write down the recovery code now. It is only shown once.");
                    }
                    Err(_) => self.say("I could not save your PIN, so nothing has changed. The disk may be full."),
                },
                Some(_) => self.say("Those two did not match. Please choose your PIN again."),
            }
        }
        if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
            self.pin = PinForm::default();
        }
    }

    /// What Companion may work out from the user's own files.
    fn learning_choices(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::subheading(ui, &look, "Knowing your own files");
        let (files, faces) = (self.settings.know_files, self.settings.know_faces);
        let tiles = [
            Tile { icon: Some(Icon::Document), title: "Look inside my documents", about: "So that Home can answer questions about them. Kept on this computer", kind: Kind::Switch(files) },
            Tile { icon: Some(Icon::People), title: "Know people in my pictures", about: "So that you can ask for somebody. Kept on this computer", kind: Kind::Switch(faces) },
            Tile { icon: Some(Icon::Lock), title: "Forget what I have learnt", about: "Your files are not touched", kind: Kind::Action("Forget it") },
        ];
        match layout::tiles(ui, &look, 300.0, 3, &tiles) {
            Some(0) => self.settings.know_files = !files,
            Some(1) => self.settings.know_faces = !faces,
            Some(_) => self.dialog = Some(Dialog::ForgetLearnt),
            None => return,
        }
        self.settings_changed(&ctx);
    }

    /// When private screens lock by themselves.
    fn lock_choices(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::subheading(ui, &look, "Locking by itself");
        let on = self.settings.lock_on_leaving;
        let quiet = self.group(Group::Quiet);
        let tiles = [
            Tile { icon: Some(Icon::Lock), title: "Lock as soon as I leave", about: "Email, My Money and your passwords lock when you go to another screen", kind: Kind::Switch(on) },
            Tile { icon: Some(Icon::Lock), title: quiet.title, about: "", kind: Kind::Now(quiet.now()) },
        ];
        match layout::tiles(ui, &look, 320.0, 2, &tiles) {
            Some(0) => {
                self.settings.lock_on_leaving = !on;
                self.settings_changed(&ctx);
            }
            Some(_) => self.open_sheet(Sheet::Choose(Group::Quiet)),
            None => {}
        }
    }

    /// Asked once, the first time Email or My Money is opened without a PIN.
    /// Returns whether it is on the screen.
    pub fn offers_pin(&mut self, ui: &mut Ui, title: &str) -> bool {
        let asking = !self.vault.has_pin() && !self.settings.pin_offered;
        if !asking && !self.pin.is_showing_code() {
            return false;
        }
        let look = self.look;
        widgets::heading(ui, &look, title);
        self.pin_section(ui);
        if asking && !self.pin.choosing && widgets::button(ui, &look, None, "Not now", Style::Outline).clicked() {
            self.settings.pin_offered = true;
            self.settings_changed(&ui.ctx().clone());
            self.say("That is fine. You can choose a PIN any time in Settings, under Privacy and PIN.");
        }
        true
    }

    fn recovery_code(&mut self, ui: &mut Ui, code: &str) {
        let look = self.look;
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, "Your recovery code", 24.0, true);
            // Never in the letters of a title, so that each one is easy to tell apart.
            ui.label(eframe::egui::RichText::new(code).font(look.bold(34.0)).color(look.ink));
            for line in [
                "Write this down, or print it, and keep it somewhere safe away from the computer.",
                "It opens your records if you forget your PIN. It will not be shown again.",
            ] {
                widgets::ink(ui, &look, line, 20.0, false);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Print it", Style::Plain).clicked() {
                let ctx = ui.ctx().clone();
                self.print_code(code, &ctx);
            }
            if widgets::button(ui, &look, None, "I have it safely", Style::Main).clicked() {
                self.pin = PinForm::default();
                self.say("Good. Your records are now protected by your PIN.");
            }
        });
    }

    fn print_code(&mut self, code: &str, ctx: &eframe::egui::Context) {
        let text = format!("\n{code}\n\nKeep this somewhere safe. It opens your private records if you forget your PIN.");
        self.print_words(widgets::Icon::Lock, "Privacy and PIN", "Companion recovery code", true, &text, ctx);
    }
}
