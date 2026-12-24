use crate::{
    app::{App, Dialog},
    theme::install_fonts,
    widgets::{self, Icon, Style},
};
use companion_ai::Service;
use companion_core::{
    intent::Page,
    settings::{Background, Lettering, MenuColours, Profile, Settings, StartMode, Theme},
};
use companion_platform as platform;
use companion_voice::{Speech, VOICES, download};
use eframe::egui::{Context, Event, ProgressBar, Ui, ViewportCommand};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Part {
    Reading,
    Looks,
    Voice,
    Assistant,
    Privacy,
    Backups,
    Starting,
}

impl Part {
    const ALL: [(Self, Icon, &str, &str); 7] = [
        (Self::Reading, Icon::Eye, "Size and reading", "Bigger writing, clearer letters, your name"),
        (Self::Looks, Icon::Palette, "Colours and pictures", "Theme, background and menu colours"),
        (Self::Voice, Icon::Speaker, "Voice and talking", "Reading aloud, and who I sound like"),
        (Self::Assistant, Icon::Assistant, "AI assistant", "Which AI helps you, and what it may see"),
        (Self::Privacy, Icon::Lock, "Privacy and PIN", "Keep your records to yourself"),
        (Self::Backups, Icon::Backup, "Backups", "A second copy of your files, on a drive"),
        (Self::Starting, Icon::Power, "Starting up", "Open Companion with the computer"),
    ];

    fn title(self) -> &'static str {
        Self::ALL.iter().find(|part| part.0 == self).map_or("Settings", |part| part.2)
    }
}

fn pick<T: Copy + PartialEq>(ui: &mut Ui, look: &crate::theme::Look, options: &[(&str, &str, T)], value: &mut T) {
    for (label, about, option) in options {
        if widgets::choice(ui, look, label, about, value == option, true).clicked() {
            *value = *option;
        }
    }
}

impl App {
    pub fn open_settings(&mut self, part: Part, ctx: &Context) {
        self.go(Page::Settings, ctx);
        self.settings_part = Some(part);
    }

    pub fn settings_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        if let Some(part) = self.settings_part {
            if !self.pin.is_showing_code() && widgets::button(ui, &look, None, "Back to Settings", Style::Outline).clicked() {
                self.settings_part = None;
                self.pin = Default::default();
            }
            return self.settings_part_page(ui, part);
        }
        widgets::heading(ui, &look, "Settings");
        widgets::words(ui, &look, "Choose what you would like to change. Changes are saved for you.");
        ui.add_space(6.0);
        let width = (ui.available_width() - 14.0) / 2.0;
        for row in Part::ALL.chunks(2) {
            ui.horizontal_top(|ui| {
                for (part, icon, title, about) in row {
                    if widgets::card(ui, &look, *icon, title, about, width).clicked() {
                        self.settings_part = Some(*part);
                    }
                }
            });
        }
        ui.add_space(8.0);
        let label = format!("Go back to {}", platform::NORMAL_DESKTOP);
        if widgets::button(ui, &look, None, &label, Style::Plain).clicked() {
            self.dialog = Some(Dialog::ReturnToWindows);
        }
    }

    /// One group of settings. Setup shows the same ones.
    pub fn settings_part_page(&mut self, ui: &mut Ui, part: Part) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let before = self.settings.clone();
        widgets::heading(ui, &look, part.title());
        match part {
            Part::Reading => self.reading_section(ui),
            Part::Looks => self.looks_section(ui),
            Part::Voice => self.voice_section(ui),
            Part::Assistant => self.assistant_section(ui),
            Part::Privacy => self.pin_section(ui),
            Part::Backups => self.backup_section(ui),
            Part::Starting => self.starting_section(ui),
        }
        if self.settings == before {
            return;
        }
        if self.settings.lettering != before.lettering {
            install_fonts(&ctx, self.settings.lettering);
        }
        self.settings_changed(&ctx);
        if self.settings.speak && !before.speak {
            self.say("I will read my messages aloud from now on.");
        } else if before.speak && !self.settings.speak {
            self.stop_speaking();
        } else if self.settings.voice != before.voice || self.settings.speech_rate != before.speech_rate {
            self.read_aloud("Hello. This is how I will sound from now on.");
        }
    }

    fn reading_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "Press a choice to try it. It changes straight away.");
        widgets::subheading(ui, &look, "Quick choice");
        for profile in Profile::ALL {
            if widgets::choice(ui, &look, profile.name(), profile.description(), self.settings.profile == profile, true).clicked() {
                self.settings.apply_profile(profile);
            }
        }
        widgets::subheading(ui, &look, "Size of the writing");
        for (label, size) in Settings::TEXT_SIZES {
            if widgets::choice(ui, &look, label, "", (self.settings.text_scale - size).abs() < 0.01, true).clicked() {
                self.settings.text_scale = size;
            }
        }
        widgets::subheading(ui, &look, "Shape of the letters");
        let letters = [
            ("Clear", "Made for people with low vision", Lettering::Clear),
            ("Familiar", "Like the letters in most programs", Lettering::Familiar),
            ("Dyslexia friendly", "Heavier at the bottom, so letters stay the right way up", Lettering::Dyslexia),
        ];
        pick(ui, &look, &letters, &mut self.settings.lettering);
        widgets::subheading(ui, &look, "More help");
        if widgets::choice(ui, &look, "Instructions on every screen", "Tells you where you are and what to do next", self.settings.guided, false).clicked() {
            self.settings.guided = !self.settings.guided;
        }
        if self.settings.setup_done {
            widgets::field(ui, &look, "What should I call you?", &mut self.settings.name, 460.0, true);
        }
    }

    fn looks_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::subheading(ui, &look, "Theme");
        let themes = [
            ("Evening", "Dark blue with light writing. Restful for the eyes", Theme::Evening),
            ("Daylight", "Light and airy with dark writing", Theme::Daylight),
            ("Strong contrast", "Black and white, with clear edges", Theme::Strong),
        ];
        pick(ui, &look, &themes, &mut self.settings.theme);
        widgets::subheading(ui, &look, "Background");
        let mut backgrounds = vec![("The farm", "Fields and trees", Background::Farm), ("Plain", "One calm colour", Background::Plain)];
        if self.settings.own_picture.is_some() {
            backgrounds.push(("My own picture", "The one you chose in Pictures", Background::Own));
        }
        pick(ui, &look, &backgrounds, &mut self.settings.background);
        if self.settings.own_picture.is_none() {
            widgets::words(ui, &look, "To use your own, open it in Pictures and press Use as my background.");
        }
        widgets::subheading(ui, &look, "Colours of the list on the left");
        let menus = [
            ("Pastel", "A soft colour for each place", MenuColours::Pastel),
            ("Colour blind", "Only blues and yellows, which are the easiest to tell apart", MenuColours::ColourBlind),
            ("Plain", "One colour for everything", MenuColours::Plain),
        ];
        pick(ui, &look, &menus, &mut self.settings.menu);
    }

    fn voice_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        if widgets::choice(ui, &look, "Read aloud", "I speak my messages. They are always written too", self.settings.speak, false).clicked() {
            self.settings.speak = !self.settings.speak;
        }
        if Speech::POSSIBLE && !self.speech.is_ready() {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, "A realistic voice, and talking with me", 24.0, true);
                widgets::ink(ui, &look, "This lets me speak like a person and hear you. It works on this computer, so what you say aloud is never recorded or sent as sound.", 20.0, false);
                widgets::ink(ui, &look, &format!("It needs one download of about {} megabytes.", download::megabytes()), 20.0, false);
                if let Some(download) = &self.download {
                    let part = download.progress();
                    let text = if part > 0.995 { "Nearly ready. Unpacking…".to_owned() } else { format!("{:.0}% has arrived", part * 100.0) };
                    widgets::ink(ui, &look, &text, 20.0, true);
                    ui.add(ProgressBar::new(part).desired_height(22.0).fill(look.good));
                } else if widgets::button(ui, &look, Some(Icon::Speaker), "Get the realistic voice", Style::Main).clicked() {
                    self.get_voice(&ctx);
                }
            });
        }
        if self.speech.is_ready() {
            widgets::subheading(ui, &look, "Who I sound like");
            for voice in VOICES {
                if widgets::choice(ui, &look, voice.name, voice.about, self.settings.voice == voice.name, true).clicked() {
                    self.settings.voice = voice.name.into();
                }
            }
        }
        widgets::subheading(ui, &look, "How fast I speak");
        pick(ui, &look, &[("Slow", "", -5), ("Steady", "", -2), ("Normal", "", 0)], &mut self.settings.speech_rate);
    }

    fn assistant_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        widgets::words(ui, &look, "An AI can chat with you and answer questions. Everything else here works without one.");
        widgets::subheading(ui, &look, "Who should help you?");
        let services = self.brain.services.list.clone();
        let on = self.brain.services.on;
        for service in &services {
            let here = on && self.brain.services.current == service.id;
            if widgets::choice(ui, &look, &service.name, service.about(), here, true).clicked() && !here {
                self.use_service(Some(&service.id), &ctx);
            }
        }
        if widgets::choice(ui, &look, "No AI", "I will use simple built-in answers only", !on, true).clicked() {
            self.use_service(None, &ctx);
        }
        if self.brain.form.adding {
            self.add_service_form(ui, &ctx);
        } else if widgets::button(ui, &look, None, "Add another service", Style::Outline).clicked() {
            self.brain.form.adding = true;
        }
        let Some(service) = self.brain.services.current().filter(|_| on).cloned() else { return };
        self.privacy_choice(ui, &service);
        if self.brain.services.has_agreed() {
            self.connect_section(ui, &ctx, &service);
        }
        if !service.is_built_in() && widgets::button(ui, &look, None, &format!("Remove {}", service.name), Style::Outline).clicked() {
            self.remove_service(&ctx);
        }
    }

    fn privacy_choice(&mut self, ui: &mut Ui, service: &Service) {
        let look = self.look;
        let name = &service.name;
        widgets::subheading(ui, &look, "What it may see");
        widgets::panel(ui, &look, |ui| {
            let lines = if service.is_local() {
                vec![format!("{name} runs on this computer, so nothing you say to it leaves here.")]
            } else {
                vec![
                    format!("What you type or say to me is sent to {name}, with the name of the screen you are on."),
                    "Web pages you ask about are read too, but not your bank, email or websites you sign in to, unless you say yes.".into(),
                    "Your letters, file names and money totals are sent only if you say yes each time.".into(),
                    "Your name, your PIN, your passwords, your keys and your photographs are never sent.".into(),
                    format!("{name} has its own rules about what it keeps. You can read them on its website."),
                ]
            };
            for line in lines {
                widgets::ink(ui, &look, &line, 20.0, false);
            }
        });
        if !service.is_local() {
            let agreed = self.brain.services.has_agreed();
            if widgets::choice(ui, &look, "I understand and agree", "You can turn this off at any time", agreed, false).clicked() {
                self.agree(!agreed);
            }
        }
        let toggle = |ui: &mut Ui, label: &str, about: &str, value: &mut bool| {
            if widgets::choice(ui, &look, label, about, *value, false).clicked() {
                *value = !*value;
            }
        };
        toggle(ui, "Read web pages", "The words on the page you have open in SafeSerf, when you ask about it", &mut self.settings.ai_reads_web);
        toggle(ui, "Look at web pages", "A picture of the page too. I will ask you each time", &mut self.settings.ai_sees_web);
    }

    fn connect_section(&mut self, ui: &mut Ui, ctx: &Context, service: &Service) {
        let look = self.look;
        widgets::subheading(ui, &look, &format!("Connect to {}", service.name));
        if let Some(note) = service.note().filter(|_| !self.brain.has_key()) {
            widgets::words(ui, &look, note);
        }
        if self.brain.is_checking() {
            widgets::words(ui, &look, "Checking…");
        } else if let Some(result) = &self.brain.checked {
            widgets::words(ui, &look, match result { Ok(text) | Err(text) => text });
        }
        if service.is_local() {
            if widgets::button(ui, &look, None, "Check the connection", Style::Main).clicked() {
                self.check_service(ctx);
            }
        } else if self.brain.has_key() {
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &look, None, "Check the connection", Style::Main).clicked() {
                    self.check_service(ctx);
                }
                if widgets::button(ui, &look, None, if service.only_signs_in() { "Remove my sign-in" } else { "Remove my key" }, Style::Outline).clicked() {
                    self.remove_key();
                }
            });
        } else {
            if service.can_sign_in() {
                if self.brain.login.is_some() {
                    widgets::words(ui, &look, "Waiting for you to finish signing in…");
                    if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
                        self.brain.login = None;
                    }
                } else if widgets::button(ui, &look, None, &format!("Sign in to {}", service.name), Style::Main).clicked() {
                    self.sign_in(ctx);
                }
                if service.only_signs_in() {
                    return;
                }
                widgets::words(ui, &look, "Or use a key instead:");
            }
            if let Some(page) = service.key_page() {
                let style = if service.can_sign_in() { Style::Outline } else { Style::Main };
                if widgets::button(ui, &look, Some(Icon::Globe), &format!("Get a key from {}", service.name), style).clicked() {
                    let title = format!("Get a key from {}", service.name);
                    let help = "Sign in, make a key, then press its Copy button. I will do the rest.";
                    if !self.web.open_popup(page, &title, help, true, ctx) {
                        match platform::open_web(page) {
                            Ok(()) => self.say("Sign in on that page, make a key and copy it. Then press the Home button to come back here."),
                            Err(why) => self.say(why),
                        }
                    }
                }
            }
            let field = widgets::secret(ui, &look, "Or put a key here", &mut self.brain.form.key, 620.0);
            let pasted = self.brain.form.pasting.is_some().then(|| {
                ui.input(|i| i.events.iter().find_map(|event| if let Event::Paste(text) = event { Some(text.trim().to_owned()) } else { None }))
            });
            if let Some(Some(key)) = pasted {
                // One press does it all: paste, connect and check.
                self.brain.form.pasting = None;
                self.use_key(key, ctx);
            } else if self.brain.form.pasting.is_some_and(|at| at.elapsed() > Duration::from_secs(1)) {
                self.brain.form.pasting = None;
                self.say("Nothing has been copied yet. Press the Copy button beside your key first, then come back and press Paste my key.");
            }
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &look, Some(Icon::Document), "Paste my key", Style::Main).clicked() {
                    self.brain.form.pasting = Some(Instant::now());
                    field.request_focus();
                    ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                }
                if !self.brain.form.key.is_empty() && widgets::button(ui, &look, None, "Connect", Style::Plain).clicked() {
                    let key = std::mem::take(&mut self.brain.form.key);
                    self.use_key(key, ctx);
                }
            });
        }
        self.model_choice(ui, service);
        let asked = self.brain.services.asked;
        widgets::words(ui, &look, &format!("Questions sent this month: {asked}. Simple requests are answered here and cost nothing."));
    }

    fn model_choice(&mut self, ui: &mut Ui, service: &Service) {
        let look = self.look;
        widgets::subheading(ui, &look, "Model");
        widgets::words(ui, &look, "This is the AI's brain. The one already chosen suits most people.");
        let mut models = self.brain.models.clone();
        if !service.model.is_empty() && !models.contains(&service.model) {
            models.insert(0, service.model.clone());
        }
        let all = models.len();
        if !self.brain.form.all_models && all > 6 {
            models.truncate(6);
            if !models.contains(&service.model) {
                models[5] = service.model.clone();
            }
        }
        for model in &models {
            if widgets::choice(ui, &look, model, "", *model == service.model, true).clicked() {
                self.use_model(model);
                self.say("I will use that model from now on.");
            }
        }
        if all > 6 {
            let label = if self.brain.form.all_models { "Show fewer".to_owned() } else { format!("Show all {all} models") };
            if widgets::button(ui, &look, None, &label, Style::Outline).clicked() {
                self.brain.form.all_models = !self.brain.form.all_models;
            }
        }
        widgets::field(ui, &look, "Or type the name of another model", &mut self.brain.form.model, 620.0, true);
        if !self.brain.form.model.trim().is_empty() && widgets::button(ui, &look, None, "Use this model", Style::Plain).clicked() {
            let model = std::mem::take(&mut self.brain.form.model);
            self.use_model(&model);
        }
    }

    fn add_service_form(&mut self, ui: &mut Ui, ctx: &Context) {
        let look = self.look;
        widgets::subheading(ui, &look, "Add another service");
        widgets::words(ui, &look, "For a helper. Any service that works like OpenAI's will do, such as Mistral.");
        widgets::field(ui, &look, "Name", &mut self.brain.form.name, 620.0, true);
        widgets::field(ui, &look, "API address, such as https://api.example.com/v1", &mut self.brain.form.address, 620.0, true);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &look, None, "Add it", Style::Main).clicked() {
                self.add_service(ctx);
            }
            if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
                self.brain.form = Default::default();
            }
        });
    }

    pub fn replace_desktop_choice(&mut self, ui: &mut Ui, starts: bool) {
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
    pub fn starts_with_computer(&self, ui: &Ui) -> bool {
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

    pub fn check_start_again(&self, ui: &Ui) {
        ui.data_mut(|data| data.remove::<(f64, bool)>(eframe::egui::Id::unique("starts with computer")));
    }
}
