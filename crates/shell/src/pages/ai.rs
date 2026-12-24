use crate::{
    app::App,
    layout::{self, Kind, Tile},
    sheets::Sheet,
    theme::Look,
    widgets::{self, Icon, Style},
};
use companion_ai::Service;
use companion_platform as platform;
use eframe::egui::{Align2, Color32, ColorImage, TextureFilter, TextureHandle, TextureOptions, CornerRadius, Context, Event, Rect, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2};
use std::time::{Duration, Instant};

/// The company's own mark, only to show which company a tile is for. Services
/// that a helper has added have none, and show the first letter of their name.
fn mark(ctx: &Context, id: &str) -> Option<TextureHandle> {
    let bytes: &[u8] = match id {
        "groq" => include_bytes!("../../assets/companies/groq.png"),
        "chatgpt" | "openai" => include_bytes!("../../assets/companies/openai.png"),
        "claude" => include_bytes!("../../assets/companies/claude.png"),
        "gemini" => include_bytes!("../../assets/companies/gemini.png"),
        "openrouter" => include_bytes!("../../assets/companies/openrouter.png"),
        "ollama" => include_bytes!("../../assets/companies/ollama.png"),
        _ => return None,
    };
    let place = eframe::egui::Id::unique(("mark of", id));
    if let Some(known) = ctx.data(|data| data.get_temp::<TextureHandle>(place)) {
        return Some(known);
    }
    let picture = image::load_from_memory(bytes).ok()?.into_rgba8();
    let picture = ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], &picture);
    let texture = ctx.load_texture(format!("mark of {id}"), picture, TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)));
    ctx.data_mut(|data| data.insert_temp(place, texture.clone()));
    Some(texture)
}

/// A colour that goes with each company.
fn colour(id: &str) -> Color32 {
    match id {
        "groq" => Color32::from_rgb(240, 120, 80),
        "chatgpt" => Color32::from_rgb(90, 180, 150),
        "openai" => Color32::from_rgb(130, 140, 150),
        "claude" => Color32::from_rgb(217, 130, 95),
        "gemini" => Color32::from_rgb(95, 145, 240),
        "openrouter" => Color32::from_rgb(140, 125, 235),
        "ollama" => Color32::from_rgb(170, 165, 150),
        _ => Color32::from_rgb(110, 175, 200),
    }
}

/// What a company's tile says and offers.
struct Company<'a> {
    id: &'a str,
    name: &'a str,
    about: &'a str,
    colour: Color32,
    /// Whether it is connected, in words.
    state: &'a str,
    connected: bool,
    chosen: bool,
    /// The words on the buttons, and what screen readers call them.
    buttons: &'a [(&'a str, String)],
}

impl Company<'_> {
    fn height(ui: &Ui, look: &Look, width: f32, list: &[Company]) -> f32 {
        let about = |one: &Company| ui.painter().layout(one.about.to_owned(), look.text(16.0), look.ink, width - 92.0).size().y;
        let head = list.iter().map(about).fold(0.0, f32::max) + 27.0 * look.scale;
        20.0 + head.max(48.0) + 6.0 + 24.0 * look.scale + 6.0 + (18.0 * look.scale * 1.3 + 18.0).max(44.0) + 12.0
    }

    fn show(&self, ui: &mut Ui, look: &Look, size: Vec2) -> Option<usize> {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let state = format!("{}. {}. {}. {}", self.name, self.about, self.state, if self.chosen { "Chosen" } else { "Not chosen" });
        response.widget_info(|| eframe::egui::WidgetInfo::labeled(Role::Label, true, &state));
        // The company's own colour is only a band along the top.
        let edge = if self.chosen { Stroke::new(4.0, look.accent_words) } else { look.edge() };
        ui.painter().rect(rect, 14.0, look.surface, edge, StrokeKind::Inside);
        let band = Rect::from_min_size(rect.min, vec2(rect.width(), 7.0));
        let round = CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 };
        ui.painter().rect_filled(band, round, if self.chosen { look.accent_words } else { self.colour });
        let badge = Rect::from_min_size(rect.min + vec2(16.0, 18.0), Vec2::splat(46.0));
        ui.painter().rect_filled(badge, 11.0, Color32::WHITE.lerp_to_gamma(self.colour, 0.72));
        let ink = Color32::from_rgb(20, 29, 43);
        if let Some(mark) = mark(ui.ctx(), self.id) {
            ui.painter().image(mark.id(), badge.shrink(9.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink);
        } else {
            ui.painter().text(badge.center(), Align2::CENTER_CENTER, self.name.chars().next().unwrap_or('?'), eframe::egui::FontId::new(28.0, look.bold(1.0).family), ink);
        }
        let left = badge.right() + 14.0;
        let room = rect.right() - left - 14.0;
        let name = ui.painter().layout(self.name.to_owned(), look.bold(21.0), look.ink, room);
        let about = ui.painter().layout(self.about.to_owned(), look.text(16.0), look.ink_soft, room);
        let below = rect.top() + 18.0 + name.size().y;
        ui.painter().galley(pos2(left, rect.top() + 18.0), name, look.ink);
        ui.painter().galley(pos2(left, below), about, look.ink_soft);
        // The sign is a tick or an empty ring, so it never rests on colour alone.
        let tall = (18.0 * look.scale * 1.3 + 18.0).max(44.0);
        let row = rect.bottom() - 12.0 - tall - 6.0 - 12.0 * look.scale;
        let sign = Rect::from_center_size(pos2(rect.left() + 25.0, row), Vec2::splat(18.0));
        if self.connected {
            ui.painter().circle_filled(sign.center(), 10.0, look.accent);
            Icon::Tick.paint(ui.painter(), sign.shrink(4.0), look.on_accent);
        } else {
            ui.painter().circle_stroke(sign.center(), 9.0, Stroke::new(2.0, look.ink_soft));
        }
        ui.painter().text(pos2(sign.right() + 9.0, row), Align2::LEFT_CENTER, self.state, look.bold(17.0), look.ink);
        if self.chosen {
            let words = ui.painter().layout_no_wrap("Chosen".into(), look.bold(16.0), look.on_accent);
            let pill = Rect::from_min_size(pos2(rect.right() - 14.0 - words.size().x - 20.0, row - words.size().y / 2.0 - 3.0), words.size() + vec2(20.0, 6.0));
            ui.painter().rect_filled(pill, 7.0, look.accent);
            ui.painter().galley(pill.min + vec2(10.0, 3.0), words, look.on_accent);
        }
        let area = Rect::from_min_max(pos2(rect.left() + 14.0, rect.bottom() - 12.0 - tall), rect.max - vec2(14.0, 12.0));
        let mut pressed = None;
        let mut inside = ui.new_child(UiBuilder::new().max_rect(area).id_salt(self.name));
        inside.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (index, (words, name)) in self.buttons.iter().enumerate() {
                let (fill, ink) = look.accent_if(false);
                let button = widgets::small(ui, look, words, fill, ink);
                ui.ctx().accesskit_node_builder(button.id, |node| node.set_label(name.as_str()));
                if button.clicked() {
                    pressed = Some(index);
                }
            }
        });
        pressed
    }
}

/// A box for a key, with a button that pastes it and uses it straight away.
/// Returns the key, or what went wrong.
pub fn paste_key(ui: &mut Ui, look: &Look, key: &mut String, pasting: &mut Option<Instant>) -> Option<Result<String, &'static str>> {
    let field = widgets::secret(ui, look, "Your key", key, ui.available_width() - 4.0);
    if let Some(at) = *pasting {
        let pasted = ui.input(|i| i.events.iter().find_map(|event| if let Event::Paste(text) = event { Some(text.trim().to_owned()) } else { None }));
        if pasted.is_some() || at.elapsed() > Duration::from_secs(1) {
            *pasting = None;
            return Some(pasted.ok_or("Nothing has been copied yet. Press the Copy button beside your key first, then come back and press Paste my key."));
        }
    }
    ui.horizontal_wrapped(|ui| {
        if widgets::button(ui, look, Some(Icon::Document), "Paste my key", Style::Main).clicked() {
            *pasting = Some(Instant::now());
            field.request_focus();
            ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
        }
        let ready = !key.is_empty() && widgets::button(ui, look, None, "Connect", Style::Plain).clicked();
        ready.then(|| Ok(std::mem::take(key).trim().to_owned()))
    })
    .inner
}

impl App {
    /// Every company on a block, with whether it is connected and chosen.
    /// What people ask about an AI before they choose one.
    pub fn ai_answers(&mut self, ui: &mut Ui) {
        let look = self.look;
        for (name, sheet) in [("What the AI may see", Sheet::AiSees), ("What it knows", Sheet::AiKnows), ("Its services", Sheet::Links)] {
            if widgets::small(ui, &look, name, look.navigation, look.on_dark).clicked() {
                self.open_sheet(sheet);
            }
        }
    }

    pub fn ai_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        // Settings has these beside its title; the first setup has them here.
        if !self.settings.setup_done {
            widgets::words(ui, &look, "You don't need an AI.");
            ui.horizontal_wrapped(|ui| self.ai_answers(ui));
        }
        let services = self.brain.services.list.clone();
        let on = self.brain.services.on;
        let mut buttons: Vec<Vec<(&str, String)>> = Vec::new();
        let mut states = Vec::new();
        for service in &services {
            let chosen = on && self.brain.services.current == service.id;
            let connected = self.is_connected_ai(service);
            states.push((chosen, connected));
            let edit = ("Edit", format!("Edit {}", service.name));
            buttons.push(match (connected, chosen) {
                (false, _) => vec![("Connect", format!("Connect to {}", service.name))],
                (true, true) => vec![edit],
                (true, false) => vec![("Use this", format!("Use {}", service.name)), edit],
            });
        }
        let none = [if on { ("Use no AI", "Use no AI".to_owned()) } else { ("Nothing to connect", String::new()) }];
        let add = [("Add", "Add another AI".to_owned())];
        let mut list: Vec<Company> = services
            .iter()
            .zip(&buttons)
            .zip(&states)
            .map(|((service, buttons), (chosen, connected))| Company {
                id: &service.id,
                name: &service.name,
                about: service.about(),
                colour: colour(&service.id),
                state: match (connected, service.is_local()) {
                    (true, _) => "Connected",
                    (false, _) => "Not connected",
                },
                connected: *connected,
                chosen: *chosen,
                buttons,
            })
            .collect();
        list.push(Company { id: "", name: "No AI", about: "Simple built-in answers only", colour: Color32::from_rgb(160, 160, 160), state: "Always ready", connected: true, chosen: !on, buttons: if on { &none } else { &[] } });
        list.push(Company { id: "", name: "Another AI", about: "For a helper to add", colour: colour(""), state: "Not added", connected: false, chosen: false, buttons: &add });
        let mut pressed = None;
        let gap = ui.spacing().item_spacing.x;
        let columns = layout::columns(ui.available_width(), 285.0 * look.scale, gap, list.len(), 5);
        let height = Company::height(ui, &look, (ui.available_width() + gap) / columns as f32 - gap, &list);
        layout::blocks(ui, &look, list.len(), 285.0, 5, |ui, index, width| {
            if let Some(button) = list[index].show(ui, &look, vec2(width, height)) {
                pressed = Some((index, button));
            }
        });
        drop(list);
        let Some((index, button)) = pressed else { return };
        match services.get(index) {
            Some(service) => {
                let (_, connected) = states[index];
                if !connected || buttons[index].len() == 1 || button == 1 {
                    self.start_with_ai(service, &ctx);
                    self.open_sheet(if connected { Sheet::EditAi } else { Sheet::ConnectAi });
                } else {
                    self.start_with_ai(service, &ctx);
                    self.brain.before = None;
                    self.say(format!("I will use {} from now on.", service.name));
                }
            }
            None if index == services.len() => {
                self.use_service(None, &ctx);
                self.say("I will use my own simple answers.");
            }
            None => self.open_sheet(Sheet::AddAi),
        }
    }

    pub fn is_connected_ai(&self, service: &Service) -> bool {
        self.brain.services.connected.contains(&service.id)
    }

    /// Makes it the current one, remembering what was in use in case it is not
    /// connected after all.
    fn start_with_ai(&mut self, service: &Service, ctx: &Context) {
        let services = &self.brain.services;
        if services.on && services.current == service.id {
            return;
        }
        self.brain.before = Some((services.on, services.current.clone()));
        self.use_service(Some(&service.id), ctx);
    }

    /// Goes back to the AI there was, when a new one was looked at but not connected.
    pub fn keep_connected_ai(&mut self, ctx: &Context) {
        let Some((on, id)) = self.brain.before.take() else { return };
        if self.brain.services.current().is_some_and(|service| self.is_connected_ai(service)) {
            return;
        }
        self.use_service(on.then_some(id.as_str()), ctx);
        self.brain.services.current = id;
    }

    pub fn connect_ai(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(service) = self.brain.services.current().cloned() else { return };
        let name = &service.name;
        if !self.brain.services.has_agreed() {
            self.ai_promises(ui, &service);
            if widgets::button(ui, &look, None, "I understand and agree", Style::Main).clicked() {
                self.agree(true);
            }
            return;
        }
        if self.is_connected_ai(&service) {
            self.ai_result(ui);
            widgets::subheading(ui, &look, &format!("{name} is connected and chosen"));
            widgets::words(ui, &look, "Press Talk, or type a question on Home.");
            if widgets::button(ui, &look, None, "Finish", Style::Main).clicked() {
                self.close_sheets(&ctx);
            }
            return;
        }
        if let Some(note) = service.note() {
            widgets::words(ui, &look, note);
        }
        self.ai_result(ui);
        if service.is_local() {
            widgets::words(ui, &look, &format!("{name} is a program that runs on this computer. Start it first, then press this."));
            if widgets::button(ui, &look, None, "Check the connection", Style::Main).clicked() {
                self.check_service(&ctx);
            }
            return;
        }
        if service.can_sign_in() {
            if self.brain.login.is_some() {
                widgets::words(ui, &look, "Waiting for you to finish signing in…");
                if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
                    self.brain.login = None;
                }
            } else if widgets::button(ui, &look, None, &format!("Sign in to {name}"), Style::Main).clicked() {
                self.sign_in(&ctx);
            }
            if service.only_signs_in() {
                return;
            }
            widgets::words(ui, &look, "Or use a key instead:");
        }
        // The two steps side by side, so nothing has to be scrolled.
        let page = service.key_page();
        layout::beside(ui, &look, 330.0, 2, |ui, step| {
            if step == 0 {
                widgets::subheading(ui, &look, "1. Get a key");
                let Some(page) = page else {
                    return widgets::words(ui, &look, "A helper can get this from the company's website.");
                };
                widgets::words(ui, &look, "Sign in, make a key, then press its Copy button.");
                let style = if service.can_sign_in() { Style::Outline } else { Style::Main };
                if widgets::button(ui, &look, Some(Icon::Globe), &format!("Get a key from {name}"), style).clicked() {
                    self.get_key(page, name, &ctx);
                }
            } else {
                widgets::subheading(ui, &look, "2. Paste it here");
                self.key_box(ui, &ctx);
            }
        });
    }

    pub fn get_key(&mut self, page: &str, name: &str, ctx: &Context) {
        let title = format!("Get a key from {name}");
        let help = "Sign in, make a key, then press its Copy button. I will do the rest.";
        if !self.web.open_popup(page, &title, help, true, ctx) {
            match platform::open_web(page) {
                Ok(()) => self.say("Sign in on that page, make a key and copy it. Then press the Home button to come back here."),
                Err(why) => self.say(why),
            }
        }
    }

    fn key_box(&mut self, ui: &mut Ui, ctx: &Context) {
        let form = &mut self.brain.form;
        match paste_key(ui, &self.look, &mut form.key, &mut form.pasting) {
            Some(Ok(key)) => self.use_key(key, ctx),
            Some(Err(why)) => self.say(why),
            None => {}
        }
    }

    fn ai_result(&self, ui: &mut Ui) {
        if self.brain.is_checking() {
            widgets::words(ui, &self.look, "Checking…");
        } else if let Some(result) = &self.brain.checked {
            widgets::words(ui, &self.look, match result { Ok(text) | Err(text) => text });
        }
    }

    pub fn edit_ai(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let Some(service) = self.brain.services.current().cloned() else { return };
        self.brain.before = None;
        self.ai_result(ui);
        let model = if service.model.is_empty() { "None yet" } else { &service.model };
        let agreed = self.brain.services.has_agreed();
        let mut tiles = vec![
            Tile { icon: Some(Icon::Tick), title: "Check the connection", about: "Makes sure it still answers", kind: Kind::Open },
            Tile { icon: Some(Icon::Assistant), title: "Model", about: "", kind: Kind::Now(model) },
            Tile { icon: Some(Icon::Eye), title: "What it may see", about: "Web pages, letters and more", kind: Kind::Open },
        ];
        if !service.is_local() {
            tiles.push(Tile { icon: Some(Icon::Lock), title: "I understand and agree", about: "To what is sent to it", kind: Kind::Switch(agreed) });
        }
        let remove = if !service.is_built_in() { format!("Remove {}", service.name) } else if service.only_signs_in() { "Remove my sign-in".into() } else { "Remove my key".into() };
        if !service.is_local() || !service.is_built_in() {
            tiles.push(Tile { icon: Some(Icon::Power), title: &remove, about: "It can be connected again later", kind: Kind::Open });
        }
        let asked = self.brain.services.asked;
        widgets::words(ui, &look, &format!("Questions sent this month: {asked}. Simple requests are answered here and cost nothing."));
        match layout::tiles(ui, &look, 240.0, 3, &tiles).map(|index| tiles[index].title.to_owned()).as_deref() {
            None => {}
            Some("Check the connection") => self.check_service(&ctx),
            Some("Model") => self.open_sheet(Sheet::AiModel),
            Some("What it may see") => self.open_sheet(Sheet::AiSees),
            Some("I understand and agree") => self.agree(!agreed),
            Some(_) => {
                if service.is_built_in() {
                    self.remove_key();
                    self.use_service(None, &ctx);
                } else {
                    self.remove_service(&ctx);
                }
                self.close_sheets(&ctx);
                self.say(format!("{} is no longer connected.", service.name));
            }
        }
    }

    /// What is sent to a company, before anything is.
    fn ai_promises(&self, ui: &mut Ui, service: &Service) {
        let look = self.look;
        let name = &service.name;
        if service.is_local() {
            return widgets::words(ui, &look, &format!("{name} runs on this computer, so nothing you say to it leaves here."));
        }
        let lists = [
            ("Sent to it", vec![
                "What you type or say to me, with the name of the screen you are on.".into(),
                "Web pages you ask about.".into(),
            ]),
            ("Only if you say yes each time", vec![
                "Your bank, email, and websites you sign in to.".into(),
                "Your letters, file names and money totals.".into(),
            ]),
            ("Never sent", vec!["Your name, PIN, passwords, keys and photographs.".to_owned()]),
        ];
        layout::beside(ui, &look, 215.0, 3, |ui, index| {
            let (title, lines) = &lists[index];
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, title, 20.0, true);
                for line in lines {
                    widgets::ink(ui, &look, line, 18.0, false);
                }
            });
        });
        widgets::words(ui, &look, &format!("{name} has its own rules about what it keeps. You can read them on its website."));
    }

    pub fn ai_may_see(&mut self, ui: &mut Ui) {
        let look = self.look;
        if let Some(service) = self.brain.services.current().filter(|_| self.brain.services.on).cloned() {
            self.ai_promises(ui, &service);
        }
        let tiles = [
            Tile { icon: Some(Icon::Globe), title: "Read web pages", about: "The words on the page you have open in SafeSerf, when you ask about it", kind: Kind::Switch(self.settings.ai_reads_web) },
            Tile { icon: Some(Icon::Photo), title: "Look at web pages", about: "A picture of the page too. I will ask you each time", kind: Kind::Switch(self.settings.ai_sees_web) },
        ];
        match layout::tiles(ui, &look, 300.0, 2, &tiles) {
            Some(0) => self.settings.ai_reads_web = !self.settings.ai_reads_web,
            Some(_) => self.settings.ai_sees_web = !self.settings.ai_sees_web,
            None => {}
        }
    }

    /// The two halves of what an AI works from: what it is told each time, and what
    /// it has asked to look at. Made from the very same words that are sent.
    pub fn ai_knows(&mut self, ui: &mut Ui) {
        let look = self.look;
        let now = self.around();
        let wide = ui.available_width() > 640.0 * look.scale;
        ui.columns(if wide { 2 } else { 1 }, |columns| {
            columns[0].vertical(|ui| widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, "Told with every question", 22.0, true);
                for line in &now.facts {
                    widgets::ink(ui, &look, &format!("• {line}"), 18.0, false);
                }
                widgets::ink(ui, &look, "It may also ask to see:", 18.0, true);
                for part in &now.parts {
                    let asks = if part.private { ". I ask you first" } else { "" };
                    widgets::ink(ui, &look, &format!("• {}{asks}", part.name), 18.0, false);
                }
            }));
            columns[usize::from(wide)].vertical(|ui| widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, "Looked at since we began talking", 22.0, true);
                if self.brain.looked.is_empty() {
                    widgets::ink(ui, &look, "Nothing.", 18.0, false);
                }
                for line in &self.brain.looked {
                    widgets::ink(ui, &look, &format!("• {line}"), 18.0, false);
                }
                widgets::ink(ui, &look, "What was in them is dropped as soon as I have answered you.", 18.0, false);
                let words = match self.brain.questions() {
                    0 => "I remember none of your questions.".to_owned(),
                    1 => "I remember your last question, so that you can carry on from it.".to_owned(),
                    count => format!("I remember your last {count} questions, so that you can carry on from them."),
                };
                widgets::ink(ui, &look, &words, 18.0, false);
            }));
        });
        if widgets::button(ui, &look, None, "Forget our conversation", Style::Main).clicked() {
            self.brain.forget();
            self.say("I have forgotten everything we said.");
        }
    }

    pub fn choose_model(&mut self, ui: &mut Ui) {
        const SHOWN: usize = 9;
        let look = self.look;
        let Some(service) = self.brain.services.current().cloned() else { return };
        widgets::words(ui, &look, "This is the AI's brain. The one already chosen suits most people.");
        let mut models = self.brain.models.clone();
        if !service.model.is_empty() {
            models.retain(|model| *model != service.model);
            models.insert(0, service.model.clone());
        }
        let start = self.brain.form.page * SHOWN;
        let shown: Vec<_> = models.iter().skip(start).take(SHOWN).collect();
        let tiles: Vec<_> = shown.iter().map(|model| Tile { icon: None, title: model, about: "", kind: Kind::Choice(**model == service.model) }).collect();
        if let Some(index) = layout::tiles(ui, &look, 250.0, 3, &tiles) {
            self.use_model(shown[index]);
            self.say("I will use that model from now on.");
        }
        layout::page_turner(ui, &look, &mut self.brain.form.page, models.len().div_ceil(SHOWN));
        let width = ui.available_width() - 4.0;
        widgets::field(ui, &look, "Or type the name of another model", &mut self.brain.form.model, width, true);
        if !self.brain.form.model.trim().is_empty() && widgets::button(ui, &look, None, "Use this model", Style::Main).clicked() {
            let model = std::mem::take(&mut self.brain.form.model);
            self.use_model(&model);
        }
    }

    pub fn add_ai(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let width = ui.available_width() - 4.0;
        widgets::words(ui, &look, "For a helper. Any service that works like OpenAI's will do, such as Mistral.");
        widgets::field(ui, &look, "Name", &mut self.brain.form.name, width, true);
        widgets::field(ui, &look, "API address, such as https://api.example.com/v1", &mut self.brain.form.address, width, true);
        if widgets::button(ui, &look, None, "Add it", Style::Main).clicked() {
            let before = (self.brain.services.on, self.brain.services.current.clone());
            if self.add_service(&ctx) {
                self.brain.before = Some(before);
                self.sheets.pop();
                self.open_sheet(Sheet::ConnectAi);
            }
        }
    }
}
