use crate::{
    orb::Mood,
    pages::{files::FileList, letter::Letter, money::MoneyForm, photos::Photos},
    theme::{Look, install_fonts},
    widgets::{self, Icon, Style},
};
use chrono::{Local, Timelike};
use companion_core::{
    activity::{Recent, Task},
    files::{self, Item},
    intent::{self, Intent, Page},
    letters,
    money::{Ledger, pounds},
    settings::{Settings, StartMode},
    storage::{Loaded, Store},
    web,
};
use companion_platform::{self as platform, Battery, Folders, Heard, Listener, OfficeApp, Power, Voice};
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, Panel, RichText, ScrollArea, Stroke, Ui, ViewportCommand, vec2};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

pub enum Dialog {
    ReturnToWindows,
    TurnOff,
    RemoveEntry { id: u64, what: String },
    ReplaceWindows,
}

pub struct App {
    pub settings: Settings,
    pub look: Look,
    pub page: Page,
    pub ledger: Ledger,
    pub recent: Recent,
    pub files: Vec<Item>,
    pub folders: Folders,
    background: egui::TextureHandle,
    pub dialog: Option<Dialog>,
    pub ask: String,
    pub web: String,
    pub money: MoneyForm,
    pub list: FileList,
    pub photos: Photos,
    pub letter: Option<Letter>,
    /// The lesson being shown and the step it has reached.
    pub lesson: Option<(usize, usize)>,
    pub setup_step: usize,
    store: Store,
    caption: String,
    said_at: Instant,
    voice: Voice,
    listener: Option<Listener>,
    can_hear: bool,
    scan: Option<Receiver<Vec<Item>>>,
    scanned_at: Option<Instant>,
    battery: Option<Battery>,
    battery_at: Option<Instant>,
    home_pressed: Arc<AtomicBool>,
    /// When another app came to the front.
    behind_since: Option<Instant>,
    leaving: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, data: &Path, folders: Folders) -> Self {
        install_fonts(ctx);
        let store = Store::new(data);
        let (settings, _) = store.load::<Settings>("settings");
        let settings = settings.cleaned();
        let (ledger, money_state) = store.load::<Ledger>("money");
        let (recent, _) = store.load::<Recent>("recent");
        let look = Look::new(&settings);
        look.apply(ctx);
        let mut app = Self {
            look,
            page: Page::Home,
            ledger,
            recent,
            files: Vec::new(),
            folders,
            background: load_background(ctx),
            dialog: None,
            ask: String::new(),
            web: String::new(),
            money: MoneyForm::default(),
            list: FileList::default(),
            photos: Photos::new(ctx),
            letter: None,
            lesson: None,
            setup_step: 0,
            store,
            caption: String::new(),
            said_at: Instant::now(),
            voice: Voice::new(),
            listener: None,
            can_hear: false,
            scan: None,
            scanned_at: None,
            battery: None,
            battery_at: None,
            home_pressed: Arc::default(),
            behind_since: None,
            leaving: false,
            settings,
        };
        match money_state {
            Loaded::FromBackup => app.say("Your money records were damaged, so I have used the last good copy. Please check the newest entries."),
            Loaded::Damaged => app.say("I could not read your money records. I have kept the damaged file. Please ask someone you trust to help."),
            Loaded::Normal | Loaded::New => app.say("I'm here to help. Choose something, or tell me what you need."),
        }
        app.look_for_files(ctx);
        // Opening Companion again brings back the copy that is already running.
        let (pressed, ctx) = (app.home_pressed.clone(), ctx.clone());
        platform::when_called_back(move || {
            pressed.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        });
        app
    }

    // ---- Speaking and listening -------------------------------------------

    /// Everything the assistant says is always written down, and also spoken
    /// when the user has asked for that.
    pub fn say(&mut self, text: impl Into<String>) {
        self.caption = text.into();
        self.said_at = Instant::now();
        // The tests press every button, which would otherwise be read out.
        if self.settings.speak && !cfg!(test) {
            self.voice.say(&self.caption, self.settings.speech_rate);
        }
    }

    pub fn read_aloud(&self, text: &str) {
        self.voice.say(text, self.settings.speech_rate);
    }

    pub fn is_speaking(&self) -> bool {
        self.voice.is_speaking()
    }

    pub fn stop_speaking(&self) {
        self.voice.stop();
    }

    pub fn is_listening(&self) -> bool {
        self.listener.is_some()
    }

    pub fn listen(&mut self, ctx: &egui::Context) {
        self.voice.stop();
        self.can_hear = false;
        let ctx = ctx.clone();
        self.listener = Some(Listener::start(move || ctx.request_repaint()));
        self.caption = "One moment. I am getting the microphone ready.".into();
    }

    pub fn stop_listening(&mut self) {
        self.listener = None;
        self.say("I have stopped listening.");
    }

    fn hear(&mut self, ctx: &egui::Context) {
        while let Some(heard) = self.listener.as_ref().and_then(Listener::poll) {
            match heard {
                Heard::Ready => {
                    self.can_hear = true;
                    self.caption = "I am listening. Tell me what you need.".into();
                    continue;
                }
                Heard::Words(words) => {
                    self.ask = words.clone();
                    self.request(&words, ctx);
                }
                Heard::Nothing => self.say("I did not hear anything. Press the button to try again, or type instead."),
                Heard::Unavailable(why) => self.say(why),
            }
            self.listener = None;
        }
    }

    pub fn mood(&self) -> Mood {
        if self.listener.is_some() && self.can_hear {
            Mood::Listening
        } else if self.scan.is_some() || self.listener.is_some() {
            Mood::Working
        } else if self.voice.is_speaking() {
            Mood::Speaking
        } else {
            Mood::Ready
        }
    }

    // ---- Doing what was asked ---------------------------------------------

    pub fn request(&mut self, text: &str, ctx: &egui::Context) {
        match intent::understand(text, intent::today()) {
            Intent::Go(page) => {
                self.go(page, ctx);
                self.say(format!("Here is {}.", page_name(page)));
            }
            Intent::Find(search) => {
                self.go(Page::Files, ctx);
                self.list.search(search);
                let found = self.files.iter().filter(|item| self.list.shows(item)).count();
                self.say(match found {
                    _ if self.scan.is_some() => "I am looking through your files now.".to_owned(),
                    0 => "I could not find that. Try just one word from its name.".to_owned(),
                    1 => "I found one. Press Open to look at it.".to_owned(),
                    n => format!("I found {n}. The newest is at the top."),
                });
            }
            Intent::NewLetter => self.new_letter(ctx),
            Intent::SearchWeb(topic) => {
                self.go(Page::Internet, ctx);
                self.web = topic;
                self.say("I have typed that in for you. Press Search the internet when you are ready.");
            }
            Intent::Bank => {
                self.go(Page::Internet, ctx);
                self.web.clear();
                self.say("To see your bank, type the web address printed on your bank card or statement. Never use a link from an email or a text message.");
            }
            Intent::SpentThisMonth => {
                self.go(Page::Money, ctx);
                let spent = self.ledger.month(intent::today()).money_out;
                self.say(format!("You have written down {} of spending this month. I can only count what has been entered here.", pounds(spent)));
            }
            Intent::WhatWasIDoing => self.what_was_i_doing(ctx),
            Intent::TextSize { bigger } => {
                let changed = self.settings.step_text(bigger);
                self.settings_changed(ctx);
                self.say(match (changed, bigger) {
                    (true, true) => "I have made the writing bigger.",
                    (true, false) => "I have made the writing smaller.",
                    (false, true) => "The writing is already as big as it goes.",
                    (false, false) => "The writing is already at its smallest size.",
                });
            }
            Intent::WhatTime => {
                self.say(Local::now().format("It is %-I:%M %p on %A, %-d %B.").to_string());
            }
            Intent::ReturnToWindows => self.dialog = Some(Dialog::ReturnToWindows),
            Intent::TurnOff => self.dialog = Some(Dialog::TurnOff),
            Intent::Unknown => self.say("I did not understand that yet. Try “write a letter”, “show my photos” or “find my electricity bill”."),
        }
    }

    pub fn go(&mut self, page: Page, ctx: &egui::Context) {
        self.save_letter();
        if page == Page::Documents || page == Page::Files {
            self.letter = None;
        }
        self.photos.close();
        self.lesson = None;
        self.money.clear();
        self.list = FileList::default();
        self.page = page;
        let stale = self.scanned_at.is_none_or(|at| at.elapsed() > Duration::from_secs(20));
        let shows_files = matches!(
            page,
            Page::Documents | Page::Spreadsheets | Page::Presentations | Page::Photos | Page::Files
        );
        if shows_files && stale {
            self.look_for_files(ctx);
        }
    }

    pub fn is_looking_for_files(&self) -> bool {
        self.scan.is_some()
    }

    pub fn look_for_files(&mut self, ctx: &egui::Context) {
        if self.scan.is_some() {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        let (folders, ctx) = (self.folders.all(), ctx.clone());
        std::thread::spawn(move || {
            let _ = send.send(files::scan(&folders));
            ctx.request_repaint();
        });
        self.scan = Some(receive);
    }

    pub fn open(&mut self, path: &Path) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match platform::open_file(path) {
            Ok(()) => {
                self.note(Task::File(path.into()), format!("looking at “{name}”"));
                self.say(format!("I am opening “{name}”. Press the Home button on the screen to come back here."));
            }
            Err(why) => self.say(why),
        }
    }

    pub fn open_office(&mut self, app: OfficeApp) {
        match platform::open_office(app) {
            Ok(()) => self.say(format!("I am opening {}. Press the Home button on the screen to come back here.", app.name())),
            Err(why) => self.say(why),
        }
    }

    pub fn open_web(&mut self) {
        let Some(address) = web::address(&self.web) else {
            self.say("Please type what you are looking for first.");
            return;
        };
        match platform::open_web(&address) {
            Ok(()) => {
                self.note(Task::Web(self.web.clone()), format!("looking on the internet for “{}”", self.web.trim()));
                self.say("I am opening the internet. Press the Home button on the screen to come back here.");
            }
            Err(why) => self.say(why),
        }
    }

    pub fn new_letter(&mut self, ctx: &egui::Context) {
        self.go(Page::Documents, ctx);
        self.letter = Some(Letter::new(letters::template(&self.settings.name, intent::today())));
        self.say("I have started a letter for you. Replace the words in brackets with your own. It saves by itself.");
    }

    pub fn save_letter(&mut self) {
        let Some(letter) = &mut self.letter else { return };
        if !letter.needs_saving() {
            return;
        }
        let Some(folder) = self.folders.documents.as_ref().map(|d| d.join("Companion Letters")) else {
            self.say("I could not find your Documents folder, so your letter is not saved yet.");
            return;
        };
        match letter.save(&folder) {
            Ok(path) => {
                let title = letter.title().to_owned();
                self.note(Task::Letter(path), format!("writing a letter called “{title}”"));
            }
            Err(_) => {
                letter.failed();
                self.say("I could not save your letter. The disk may be full. Please leave this screen open.");
            }
        }
    }

    pub fn what_was_i_doing(&mut self, ctx: &egui::Context) {
        let Some(last) = self.recent.last().cloned() else {
            self.say("You have not started anything yet. Choose something, or tell me what you need.");
            return;
        };
        let mut text = format!("You were {}.", last.doing);
        match last.task {
            Task::Letter(path) => match letters::load(&path) {
                Ok(words) => {
                    self.go(Page::Documents, ctx);
                    self.letter = Some(Letter::opened(path, words));
                    text += " I have opened it again for you.";
                }
                Err(_) => text += " I can't find that letter now. It may have been moved.",
            },
            Task::File(path) => {
                self.go(Page::Files, ctx);
                self.list.only(path.file_stem().unwrap_or_default().to_string_lossy());
                text += " Press Open to carry on.";
            }
            Task::Web(topic) => {
                self.go(Page::Internet, ctx);
                self.web = topic;
                text += " Press Search the internet to carry on.";
            }
            Task::Money => {
                self.go(Page::Money, ctx);
                text += " Here it is.";
            }
        }
        self.say(text);
    }

    // ---- Saving -----------------------------------------------------------

    fn note(&mut self, task: Task, doing: String) {
        self.recent.note(task, doing);
        let _ = self.store.save("recent", &self.recent);
    }

    /// Returns false, and says so, when the change could not be written down.
    pub fn money_changed(&mut self) -> bool {
        self.note(Task::Money, "looking after your money records".into());
        let saved = self.store.save("money", &self.ledger).is_ok();
        if !saved {
            self.say("I could not save that. The disk may be full. Please ask for help before closing.");
        }
        saved
    }

    pub fn settings_changed(&mut self, ctx: &egui::Context) {
        self.look = Look::new(&self.settings);
        self.look.apply(ctx);
        if self.store.save("settings", &self.settings).is_err() {
            self.say("I could not save your settings, so they may change back next time.");
        }
    }

    pub fn set_start(&mut self, on: bool, mode: StartMode, ctx: &egui::Context) -> bool {
        match platform::set_starts_with_computer(on, mode == StartMode::InsteadOfWindows) {
            Ok(()) => {
                self.settings.start_mode = if on { mode } else { StartMode::OverWindows };
                self.settings_changed(ctx);
                true
            }
            Err(why) => {
                self.say(why);
                false
            }
        }
    }

    pub fn finish_setup(&mut self, ctx: &egui::Context) {
        self.settings.setup_done = true;
        self.settings_changed(ctx);
    }

    fn leave(&mut self, ctx: &egui::Context) {
        self.save_letter();
        self.voice.stop();
        self.leaving = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    // ---- Each frame -------------------------------------------------------

    fn background_work(&mut self, ctx: &egui::Context) {
        self.hear(ctx);
        if let Some(files) = self.scan.as_ref().and_then(|scan| scan.try_recv().ok()) {
            self.files = files;
            self.scan = None;
            self.scanned_at = Some(Instant::now());
        }
        if self.letter.as_ref().is_some_and(Letter::is_time_to_save) {
            self.save_letter();
        }
        if self.battery_at.is_none_or(|at| at.elapsed() > Duration::from_secs(30)) {
            self.battery = platform::battery();
            self.battery_at = Some(Instant::now());
        }
        if self.home_pressed.swap(false, Ordering::Relaxed) {
            self.go(Page::Home, ctx);
            platform::bring_to_front();
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.leaving {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::ReturnToWindows);
        }
        let in_front = ctx.input(|i| i.viewport().focused) != Some(false);
        let moving = self.settings.animations && in_front;
        let next = match self.mood() {
            Mood::Ready if moving && self.shows_orb() => 50,
            Mood::Ready => 1000,
            _ if moving => 33,
            _ => 250,
        };
        ctx.request_repaint_after(Duration::from_millis(next));
        if in_front {
            self.behind_since = None;
        } else {
            let since = *self.behind_since.get_or_insert_with(Instant::now);
            // A short wait, so it does not flash up while windows change over.
            let ready = since.elapsed() > Duration::from_millis(400);
            if ready && !ctx.embed_viewports() && platform::can_float_windows() {
                self.home_button(ctx);
            }
        }
    }

    fn shows_orb(&self) -> bool {
        self.page == Page::Home || !self.settings.setup_done
    }

    /// The way back from any other app: a small window that stays on top.
    fn home_button(&self, ctx: &egui::Context) {
        let look = self.look;
        let size = egui::vec2(190.0 + 40.0 * (look.scale - 1.0), 68.0 * look.scale.min(1.3));
        let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(egui::vec2(1280.0, 760.0));
        let pressed = self.home_pressed.clone();
        let builder = egui::ViewportBuilder::default()
            .with_title("Companion Home button")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_active(false)
            // On Linux this kind of window stays on top and never takes the
            // keyboard away from the app being used.
            .with_window_type(egui::X11WindowType::Dock)
            .with_inner_size(size)
            .with_position(egui::pos2(16.0, screen.y - size.y - 72.0));
        ctx.show_viewport_deferred(egui::ViewportId::from_hash_of("home button"), builder, move |ui, _| {
            egui::CentralPanel::default().frame(Frame::new().fill(look.accent)).show(ui, |ui| {
                let height = ui.available_height();
                let mut look = look;
                look.navigation = look.accent;
                look.on_dark = look.ink;
                if widgets::navigation(ui, &look, Icon::Home, "Home", true, height).clicked() {
                    pressed.store(true, Ordering::Relaxed);
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
        });
    }

    /// The picture fills the window without being stretched. Its gradient is part
    /// of the picture, and was checked to leave every word readable.
    fn paint_background(&self, ui: &Ui) {
        let whole = ui.ctx().content_rect();
        ui.painter().rect_filled(whole, 0.0, self.look.background);
        if self.settings.high_contrast || !self.settings.picture {
            return;
        }
        let part = widgets::crop(self.background.resolution_vec2(), whole.size());
        ui.painter().image(self.background.id(), whole, part, Color32::WHITE);
    }

    /// Makes the whole layout fit any screen. Text size is separate from this.
    fn fit_screen(ctx: &egui::Context) {
        let Some(native) = ctx.native_pixels_per_point() else { return };
        let pixels = ctx.content_rect().size() * ctx.pixels_per_point();
        if pixels.x < 200.0 || pixels.y < 200.0 {
            return;
        }
        let fit = (pixels.x / 1280.0).min(pixels.y / 760.0) / native;
        // Rounded, so tiny changes do not redraw everything.
        let fit = ((fit * 50.0).round() / 50.0).clamp(0.4, 4.0);
        if (ctx.zoom_factor() - fit).abs() > 0.015 {
            ctx.set_zoom_factor(fit);
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        Self::fit_screen(&ctx);
        self.background_work(&ctx);
        let look = self.look;
        self.paint_background(ui);
        if self.settings.setup_done {
            Panel::left("navigation")
                .exact_size(236.0 + 150.0 * (look.scale - 1.0))
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().fill(look.navigation.gamma_multiply(look.panel_strength)).inner_margin(Margin::symmetric(12, 14)))
                .show(ui, |ui| self.navigation(ui));
            Panel::bottom("assistant")
                .exact_size(100.0 * look.scale)
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().fill(look.navigation.gamma_multiply(look.panel_strength)).inner_margin(Margin::symmetric(24, 12)))
                .show(ui, |ui| self.assistant_bar(ui));
        }
        egui::CentralPanel::default().frame(Frame::new().inner_margin(Margin { left: 36, right: 12, top: 24, bottom: 8 })).show(ui, |ui| {
            // Each page keeps its own scroll position, starting at the top.
            ScrollArea::vertical().id_salt((self.page as u8, self.setup_step)).auto_shrink(false).show(ui, |ui| {
                ui.set_width(ui.available_width() - 24.0);
                if !self.settings.setup_done {
                    return self.setup_page(ui);
                }
                if self.settings.guided {
                    self.guide(ui);
                }
                match self.page {
                    Page::Home => self.home_page(ui),
                    Page::Internet => self.internet_page(ui),
                    Page::Money => self.money_page(ui),
                    Page::Documents => self.documents_page(ui),
                    Page::Spreadsheets => self.office_page(ui, OfficeApp::Excel),
                    Page::Presentations => self.office_page(ui, OfficeApp::PowerPoint),
                    Page::Photos => self.photos_page(ui),
                    Page::Files => self.files_page(ui),
                    Page::Help => self.help_page(ui),
                    Page::Settings => self.settings_page(ui),
                }
                ui.add_space(16.0);
            });
        });
        self.dialog(&ctx);
    }

    fn navigation(&mut self, ui: &mut Ui) {
        const PLACES: [(Icon, Page); 9] = [
            (Icon::Home, Page::Home),
            (Icon::Globe, Page::Internet),
            (Icon::Money, Page::Money),
            (Icon::Document, Page::Documents),
            (Icon::Grid, Page::Spreadsheets),
            (Icon::Slides, Page::Presentations),
            (Icon::Photo, Page::Photos),
            (Icon::Folder, Page::Files),
            (Icon::Help, Page::Help),
        ];
        let look = self.look;
        ui.spacing_mut().item_spacing.y = 5.0;
        let height = ((ui.available_height() - 16.0) / 12.0 - 5.0).clamp(36.0, 58.0);
        for (icon, page) in PLACES {
            self.place(ui, icon, page, height);
        }
        ui.add_space(5.0);
        let line = ui.available_rect_before_wrap();
        ui.painter().hline(line.x_range(), line.top(), Stroke::new(1.0, look.accent_soft));
        ui.add_space(5.0);
        self.place(ui, Icon::Settings, Page::Settings, height);
        if widgets::navigation(ui, &look, Icon::Power, "Turn off", false, height).clicked() {
            self.dialog = Some(Dialog::TurnOff);
        }
        if widgets::navigation(ui, &look, Icon::Desktop, platform::LEAVE_BUTTON, false, height).clicked() {
            self.dialog = Some(Dialog::ReturnToWindows);
        }
    }

    fn place(&mut self, ui: &mut Ui, icon: Icon, page: Page, height: f32) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        if widgets::navigation(ui, &look, icon, page_name(page), self.page == page, height).clicked() {
            self.go(page, &ctx);
            self.say(format!("This is {}.", page_name(page)));
        }
    }

    fn assistant_bar(&mut self, ui: &mut Ui) {
        let look = self.look;
        let mood = self.mood();
        // Fixed columns, so long messages never push the button or clock away.
        let (button, clock) = (170.0 * look.scale, 104.0 * look.scale);
        let height = ui.available_height();
        let text = ui.available_width() - button - clock - 2.0 * ui.spacing().item_spacing.x;
        let column = Layout::top_down(Align::Min);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(text, height), column, |ui| {
                ui.set_min_size(vec2(text, height));
                ui.spacing_mut().item_spacing.y = 2.0;
                let state = format!("Your assistant: {}", mood.label());
                ui.label(RichText::new(state).font(look.bold(17.0)).color(look.accent));
                let words = ui.label(RichText::new(&self.caption).font(look.text(19.0)).color(look.on_dark));
                // Screen readers announce each new message by themselves.
                ui.ctx().accesskit_node_builder(words.id, |node| node.set_live(egui::accesskit::Live::Polite));
            });
            ui.allocate_ui_with_layout(vec2(button, height), Layout::top_down(Align::Max), |ui| {
                ui.set_min_size(vec2(button, height));
                if self.is_speaking() {
                    if widgets::button(ui, &look, None, "Stop talking", Style::Outline).clicked() {
                        self.voice.stop();
                    }
                } else if widgets::button(ui, &look, None, "Say it again", Style::Outline).clicked() {
                    self.read_aloud(&self.caption);
                }
            });
            ui.allocate_ui_with_layout(vec2(clock, height), column, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let time = Local::now().format("%-I:%M %p").to_string();
                ui.label(RichText::new(time).font(look.bold(20.0)).color(look.on_dark));
                if let Some(battery) = self.battery {
                    let low = battery.percent <= 15 && !battery.charging;
                    let text = match (low, battery.charging) {
                        (true, _) => "Plug in now".to_owned(),
                        (_, true) => "Charging".to_owned(),
                        _ => format!("Battery {}%", battery.percent),
                    };
                    let colour = if low { look.warning } else { look.on_dark_soft };
                    ui.label(RichText::new(text).font(look.text(16.0)).color(colour));
                }
            });
        });
    }

    fn dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.dialog else { return };
        let look = self.look;
        let leave_title = format!("Go back to {}?", platform::NORMAL_DESKTOP);
        let (title, text, choices): (&str, String, Vec<(&str, Style)>) = match dialog {
            Dialog::ReturnToWindows if platform::starts_with_computer() => (
                &leave_title,
                "Your work here is saved. To come back, open Companion Desktop like any other app.".into(),
                vec![
                    ("Yes, just for now", Style::Main),
                    ("Yes, and stop starting Companion", Style::Plain),
                    ("Stay here", Style::Plain),
                ],
            ),
            Dialog::ReturnToWindows => (
                &leave_title,
                "Your work here is saved.".into(),
                vec![("Yes, go back", Style::Main), ("Stay here", Style::Plain)],
            ),
            Dialog::TurnOff => (
                "Turn off the computer?",
                "Other open apps will close. If you were working in one of them, save that work first.".into(),
                vec![("Turn off", Style::Danger), ("Restart", Style::Plain), ("Stay here", Style::Plain)],
            ),
            Dialog::RemoveEntry { what, .. } => (
                "Take this out of your records?",
                format!("“{what}” will be removed. You can put it back with Undo."),
                vec![("Take it out", Style::Danger), ("Keep it", Style::Plain)],
            ),
            Dialog::ReplaceWindows => (
                "Start Companion instead of Windows?",
                "The normal desktop, taskbar and Wi-Fi menu will not load until you press Normal Windows. \
                 This suits a computer that a helper has already set up. If Companion ever fails, normal Windows comes back by itself. \
                 Holding the Shift key while signing in also brings it back."
                    .into(),
                vec![("Yes, use Companion instead", Style::Main), ("Go back", Style::Plain)],
            ),
        };
        let mut picked = None;
        let frame = Frame::new()
            .fill(look.surface)
            .stroke(Stroke::new(3.0, look.accent))
            .corner_radius(18)
            .inner_margin(Margin::same(30));
        let modal = egui::Modal::new(egui::Id::unique("question")).frame(frame).backdrop_color(Color32::from_black_alpha(190)).show(ctx, |ui| {
            ui.set_width(560.0);
            widgets::ink(ui, &look, title, 28.0, true);
            widgets::ink(ui, &look, &text, 20.0, false);
            ui.add_space(8.0);
            for (index, (label, style)) in choices.iter().enumerate() {
                // White on white would hide the button, so plain ones are outlined.
                let style = if *style == Style::Plain { Style::Outline } else { *style };
                if widgets::button(ui, &look, None, label, style).clicked() {
                    picked = Some(index);
                }
            }
        });
        if modal.should_close() {
            picked = Some(choices.len() - 1);
        }
        let last = choices.len() - 1;
        let Some(picked) = picked else { return };
        let Some(dialog) = self.dialog.take() else { return };
        if picked == last {
            return;
        }
        match dialog {
            Dialog::ReturnToWindows => {
                if picked == 1 && !self.set_start(false, StartMode::OverWindows, ctx) {
                    return;
                }
                self.leave(ctx);
            }
            Dialog::TurnOff => {
                self.save_letter();
                let action = if picked == 0 { Power::TurnOff } else { Power::Restart };
                match platform::power(action) {
                    Ok(()) => self.say("The computer is closing down. Goodbye."),
                    Err(why) => self.say(why),
                }
            }
            Dialog::RemoveEntry { id, what } => {
                self.ledger.remove(id);
                if self.money_changed() {
                    self.say(format!("I have taken out “{what}”. Press Undo to put it back."));
                }
            }
            Dialog::ReplaceWindows => {
                if self.set_start(true, StartMode::InsteadOfWindows, ctx) {
                    self.say("Done. Next time you sign in, Companion will start instead of the normal desktop.");
                }
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_letter();
    }
}

fn load_background(ctx: &egui::Context) -> egui::TextureHandle {
    let picture = image::load_from_memory(include_bytes!("../../../assets/background.jpg")).expect("the picture is part of the program");
    let picture = picture.into_rgba8();
    let size = [picture.width() as usize, picture.height() as usize];
    let picture = egui::ColorImage::from_rgba_unmultiplied(size, &picture);
    ctx.load_texture("background", picture, egui::TextureOptions::LINEAR)
}

pub fn page_name(page: Page) -> &'static str {
    match page {
        Page::Home => "Home",
        Page::Internet => "SafeSerf",
        Page::Money => "My Money",
        Page::Documents => "Documents",
        Page::Spreadsheets => "Spreadsheets",
        Page::Presentations => "Presentations",
        Page::Photos => "Photos",
        Page::Files => "My Files",
        Page::Help => "Help",
        Page::Settings => "Settings",
    }
}

pub fn greeting() -> &'static str {
    match Local::now().hour() {
        5..12 => "Good morning",
        12..18 => "Good afternoon",
        _ => "Good evening",
    }
}
