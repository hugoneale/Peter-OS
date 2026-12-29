use crate::office::Work;
use crate::{
    calendar::Days,
    suggest::Words,
    email::Email,
    assistant::{Brain, Talk},
    devices::{self, Devices},
    layout,
    paper::{Printers, Printing},
    reader::{self, Reader},
    pages::{files::FileList, letter::Letter, money::MoneyForm, photos::{self, Photos}, privacy::PinForm, settings::Part},
    sheets::Sheet,
    finish::Finish,
    theme::{Look, install_fonts},
    weather::{News, Weather},
    web::{View, Web},
    widgets::{self, Icon, Style},
};
use chrono::{Local, Timelike};
use companion_core::{
    activity::{Recent, Task},
    files::{self, Item},
    intent::{self, Intent, Page},
    letters, log,
    money::{Direction, Ledger, pounds},
    settings::{Background, Settings, StartMode, Theme},
    storage::{Loaded, Store},
    vault::Vault,
    watch::{Service, Wanted, Watching},
};
use companion_platform::{self as platform, Battery, Folders, Listener, Power, Voice};
use companion_voice::{Speech, download::Download};
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, Panel, RichText, ScrollArea, Stroke, Ui, ViewportCommand, vec2};
use std::{
    sync::mpsc::Receiver,
    borrow::Cow,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub enum Dialog {
    ReturnToWindows,
    TurnOff,
    RemoveEntry { id: u64, what: String },
    ReplaceWindows,
    /// To the version of Companion before this one.
    GoBackAVersion,
    AddMoney { what: String, pence: i64, money_in: bool },
    /// May this private part be sent to the AI service?
    Share { part: &'static str, name: String },
    /// May the AI ask this service, which is not the AI itself? Holds what it is
    /// for and exactly what would be sent.
    UseLink { service: String, what: String, sending: String },
    RemovePin,
    ForgetWeb,
    /// A folder of pictures, by its name.
    RemoveAlbum(String),
    RestoreRecords,
    /// The AI suggested this search, so the user decides whether to make it.
    SearchWeb(String),
    /// Holds what the user should know before it goes.
    SendEmail(String),
    EraseEmail,
    ThrowEmailAway,
    RemoveEmailAccount(String),
    /// A link in an email, which goes to this address.
    OpenLink(String),
    /// Before Home looks in email or money, every time.
    LookIn(crate::chat::Private),
    /// Before faces are looked for in photographs.
    KnowFaces,
    ForgetLearnt,
}

/// What the assistant is doing. Always shown in words, and with a shape of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mood {
    Ready,
    /// Waiting for an answer to a question.
    Asking,
    Listening,
    Working,
    Speaking,
}

impl Mood {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Asking => "Asking",
            Self::Listening => "Listening",
            Self::Working => "Thinking",
            Self::Speaking => "Speaking",
        }
    }
}

/// Warnings about leaving are large and coloured, as well as worded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Calm,
    Yellow,
    Red,
}

pub struct App {
    /// For a helper: how long each picture of the screen takes, when
    /// COMPANION_TIMES names a file for it. Nothing about the user is in it.
    times: Option<std::io::LineWriter<std::fs::File>>,
    started: Instant,
    pub settings: Settings,
    pub look: Look,
    pub page: Page,
    pub ledger: Ledger,
    pub recent: Recent,
    pub files: Vec<Item>,
    /// Goes up each time the files have been looked for.
    pub files_round: u64,
    pub folders: Folders,
    pub lookout: crate::lookout::Lookout,
    background: Option<egui::TextureHandle>,
    /// Companion's logo, and the look that it was drawn for.
    logo: Option<(Theme, egui::TextureHandle)>,
    background_of: Option<(Background, Option<PathBuf>, bool)>,
    /// Made the first time the Paper theme is used.
    finish: Option<Finish>,
    pub dialog: Option<Dialog>,
    pub ask: String,
    pub web: Web,
    pub weather: Weather,
    pub news: News,
    pub days: Days,
    pub map: crate::map::Map,
    pub circle: crate::people::Circle,
    /// What is known about the user's own files.
    pub recall: crate::recall::Recall,
    /// Home as a conversation.
    pub chat: crate::chat::Chat,
    pub guides: crate::guides::Guides,
    /// Television, films and videos from the services the user has.
    pub watch: crate::watch::Watch,
    /// The internet, sound and brightness.
    pub around: crate::around::Around,
    /// New versions of Companion.
    pub updates: crate::update::Updates,
    pub words: Words,
    pub money: MoneyForm,
    pub list: FileList,
    /// Which page of a long list is showing.
    pub list_page: usize,
    /// Pictures and documents with a star.
    pub favourites: companion_core::favourites::Files,
    /// The favourites are being shown on Documents, instead of one kind.
    pub favourite_documents: bool,
    pub photos: Photos,
    /// A picture that is being changed.
    pub touch: Option<crate::pages::touch::Touch>,
    pub devices: Devices,
    pub letter: Option<Letter>,
    /// The user knows that their letter could not be saved.
    pub told_unsaved: bool,
    /// The moment on which leaving was refused, so that whatever asked for it
    /// does not then say that it has happened.
    stayed_at: Option<u64>,
    /// Letters, spreadsheets and slides.
    pub desk: crate::office::Desk,
    pub player: crate::player::Player,
    pub games: crate::games::Games,
    /// A document that is open to be read, on top of the page it came from.
    pub reader: Option<Reader>,
    pub wait_to_read: bool,
    pub printing: Option<Printing>,
    pub printers: Printers,
    /// A private folder for pages being prepared, emptied each time.
    pub scratch: PathBuf,
    /// The lesson being shown and the step it has reached.
    pub lesson: Option<(usize, usize)>,
    pub scam: crate::pages::scam::ScamCheck,
    /// Help for people who find something hard: see `helps`.
    pub helps: crate::helps::Helps,
    pub report: crate::report::Report,
    pub setup_step: usize,
    pub settings_part: Option<Part>,
    /// The pop-ups that are open. Only the last is on the screen.
    pub sheets: Vec<Sheet>,
    pub aloud: crate::aloud::Aloud,
    pub pin: PinForm,
    pub vault: Vault,
    pub vault_used: Instant,
    /// Has said that private records are about to lock.
    lock_warned: bool,
    pub email: Email,
    ledger_open: bool,
    pub brain: Brain,
    pub links: crate::links::Connections,
    /// SafeSerf has handed over what the AI asked for.
    pub carry_on: bool,
    /// Room for what the assistant last said.
    bar_height: f32,
    /// Everything in the list on the left, and in the assistant with its first
    /// button before the rest, for going from one to the other with F6.
    parts: (Vec<egui::Id>, Option<egui::Id>, Vec<egui::Id>),
    pub store: Store,
    caption: String,
    voice: Voice,
    pub speech: Speech,
    pub voice_folder: PathBuf,
    pub download: Option<Download>,
    pub talk: Option<Talk>,
    pub listener: Option<Listener>,
    pub scanned_at: Option<Instant>,
    battery: Option<Battery>,
    battery_at: Option<Instant>,
    home_pressed: Arc<AtomicBool>,
    /// The watcher wants this screen saved and closed.
    asked_to_leave: Arc<AtomicBool>,
    /// Volume keys, when there is no normal desktop to answer them.
    pressed: Option<Receiver<platform::Pressed>>,
    told_battery: bool,
    /// When another app came to the front.
    behind_since: Option<Instant>,
    leaving: bool,
}

/// Emptied every time, because what was being printed or read may be private.
/// The brown of an old photograph.
fn as_an_old_print(dot: &mut image::Rgba<u8>) {
    let [r, g, b, _] = dot.0.map(f32::from);
    let light = (0.35 * r + 0.5 * g + 0.15 * b) / 255.0;
    // The picture was taken near dusk, and an old print is paler than that.
    let light = ((light - 0.06) * 2.3).clamp(0.0, 1.0);
    let mix = |dark: f32, bright: f32| (dark + (bright - dark) * light.powf(0.85)) as u8;
    dot.0 = [mix(44.0, 250.0), mix(30.0, 238.0), mix(18.0, 208.0), 255];
}

fn fresh_scratch(data: &Path) -> PathBuf {
    let folder = data.join("scratch");
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::create_dir_all(&folder);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
    }
    folder
}

/// What the logo stands on, as each has a drawing of its own.
pub enum LogoOn {
    Light,
    Dark,
    Strong,
}

pub fn logo_picture(on: LogoOn) -> egui::ColorImage {
    let bytes: &[u8] = match on {
        LogoOn::Light => include_bytes!("../../../assets/logo/book.png"),
        LogoOn::Dark => include_bytes!("../../../assets/logo/book-on-dark.png"),
        LogoOn::Strong => include_bytes!("../../../assets/logo/book-strong-contrast.png"),
    };
    let picture = image::load_from_memory(bytes).expect("the logo is part of the program").into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], &picture)
}

impl App {
    pub fn new(ctx: &egui::Context, data: &Path, folders: Folders, web: bool) -> Self {
        let store = Store::new(data);
        let (settings, _) = store.load::<Settings>("settings");
        let settings = settings.cleaned();
        install_fonts(ctx, settings.lettering, settings.theme);
        let (mut services, _) = store.load::<companion_ai::Services>("assistant");
        services.complete();
        let (favourites, _) = store.load("favourites");
        let downloads = folders.downloads.clone().unwrap_or_else(|| data.join("downloads"));
        let voice_folder = data.join("voice");
        let (recent, _) = store.load::<Recent>("recent");
        let look = Look::new(&settings);
        look.apply(ctx);
        let scratch = fresh_scratch(data);
        let mut app = Self {
            times: std::env::var_os("COMPANION_TIMES").and_then(|path| std::fs::File::create(path).ok()).map(std::io::LineWriter::new),
            started: Instant::now(),
            look,
            page: Page::Home,
            ledger: Ledger::default(),
            recent,
            files: Vec::new(),
            files_round: 0,
            lookout: crate::lookout::Lookout::new(data, &folders, ctx),
            folders,
            background: None,
            logo: None,
            background_of: None,
            finish: None,
            dialog: None,
            ask: String::new(),
            words: Words { own: store.load("dictionary").0, before: store.load("typed-before").0, ..Words::default() },
            web: Web::new(data.join("safeserf"), downloads, web, favourites, settings.cookies),
            weather: Weather::new(&store),
            news: News::new(&store),
            days: Days::new(&store),
            map: crate::map::Map::new(&store, data.join("map-pieces")),
            circle: crate::people::Circle::new(&store, data.join("calls")),
            guides: crate::guides::Guides::new(&store, data.join("shows")),
            watch: crate::watch::Watch::new(&store, data.join("programmes"), data.join("shows"), ctx),
            around: crate::around::Around::new(web),
            updates: crate::update::Updates::new(data),
            money: MoneyForm::default(),
            list: FileList::default(),
            list_page: 0,
            favourites: store.load("favourite-files").0,
            favourite_documents: false,
            photos: Photos::new(ctx),
            touch: None,
            reader: None,
            wait_to_read: false,
            printing: None,
            printers: Printers::default(),
            recall: crate::recall::Recall::new(data, &scratch, ctx),
            chat: Default::default(),
            scratch,
            devices: Devices::new(ctx, store.load("backup").0),
            letter: None,
            told_unsaved: false,
            stayed_at: None,
            desk: crate::office::Desk::new(data.join("office"), web),
            games: crate::games::Games::new(&store),
            player: crate::player::Player::new(&store, data.join("stills"), web),
            lesson: None,
            scam: Default::default(),
            helps: crate::helps::Helps::new(&store),
            report: Default::default(),
            setup_step: 0,
            settings_part: None,
            sheets: Vec::new(),
            aloud: Default::default(),
            pin: PinForm::default(),
            vault: Vault::open(data),
            vault_used: Instant::now(),
            lock_warned: false,
            email: Email::default(),
            ledger_open: false,
            carry_on: false,
            bar_height: 74.0,
            parts: Default::default(),
            brain: Brain::new(services, data.to_owned(), ctx),
            links: crate::links::Connections::new(store.load("links").0),
            store,
            caption: String::new(),
            voice: Voice::new(),
            speech: Speech::new(voice_folder.clone()),
            voice_folder,
            download: None,
            talk: None,
            listener: None,
            scanned_at: None,
            battery: None,
            battery_at: None,
            home_pressed: Arc::default(),
            asked_to_leave: Arc::default(),
            pressed: None,
            told_battery: false,
            behind_since: None,
            leaving: false,
            settings,
        };
        app.load_background(ctx);
        ctx.add_plugin(crate::needs::Helper::default());
        app.web.set_checks(&app.settings.robot_checks);
        app.web.set_looks(app.settings.needs.page_colours, app.settings.text_scale);
        if app.settings.speak {
            app.speech.warm();
        }
        app.say("I'm here to help. Choose something, or tell me what you need.");
        app.look_for_files(ctx);
        // Opening Companion again brings back the copy that is already running.
        let (pressed, ctx) = (app.home_pressed.clone(), ctx.clone());
        platform::when_called_back(move || {
            pressed.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        });
        app
    }

    /// What only the real screen listens for, and not one made by a test.
    pub fn listen_to_computer(&mut self, ctx: &egui::Context) {
        let (asked, context) = (self.asked_to_leave.clone(), ctx.clone());
        platform::when_asked_to_leave(move || {
            asked.store(true, Ordering::Relaxed);
            context.request_repaint();
        });
        let (send, pressed) = std::sync::mpsc::channel();
        let context = ctx.clone();
        platform::listen_for_keys(move |key| {
            let _ = send.send(key);
            context.request_repaint();
        });
        self.pressed = Some(pressed);
    }

    // ---- Speaking and listening -------------------------------------------

    pub fn caption(&self) -> &str {
        &self.caption
    }

    /// Shows words without speaking them.
    pub fn show(&mut self, text: impl Into<String>) {
        self.caption = text.into();
    }

    /// Everything the assistant says is always written down, and also spoken
    /// when the user has asked for that or is talking with it.
    #[track_caller]
    pub fn say(&mut self, text: impl Into<Cow<'static, str>>) {
        if self.stayed_at.is_some() {
            return;
        }
        let text = text.into();
        // Words that are part of the program are the same for everybody. Any others
        // may hold a name, an amount or a search, so they are not written down.
        match text {
            Cow::Borrowed(words) => log::note(words),
            Cow::Owned(_) => log::said_privately(),
        }
        self.caption = text.into_owned();
        // A question in the middle of the screen speaks for itself.
        if self.page == Page::Home && self.chat.is_open() && self.dialog.is_none() {
            self.chat.add(false, &self.caption);
        }
        // The tests press every button, which would otherwise be read out.
        if (self.settings.speak || self.is_talking()) && !cfg!(test) {
            self.read_aloud(&self.caption);
        }
    }

    pub fn read_aloud(&self, text: &str) {
        if self.speech.is_ready() {
            self.speech.say(text, &self.settings.voice, self.settings.speech_rate);
        } else {
            self.voice.say(text, self.settings.speech_rate);
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.speech.is_speaking() || self.voice.is_speaking()
    }

    pub fn stop_speaking(&self) {
        self.speech.stop();
        self.voice.stop();
    }

    pub fn mood(&self) -> Mood {
        if self.is_speaking() {
            Mood::Speaking
        } else if self.brain.is_thinking() || self.links.is_asking() || self.lookout.looking || self.talk.as_ref().is_some_and(|talk| !talk.ready) {
            Mood::Working
        } else if self.dialog.is_some() || self.chat.unsure.is_some() {
            Mood::Asking
        } else if self.is_talking() {
            Mood::Listening
        } else {
            Mood::Ready
        }
    }

    // ---- Doing what was asked ---------------------------------------------

    /// Opens a question on the screen, and says that it is there.
    pub fn ask_first(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.say("Please look at the question on the screen, and press the button you want.");
    }

    pub fn carry_out(&mut self, intent: Intent, ctx: &egui::Context) {
        match intent {
            Intent::Go(page) => {
                self.go(page, ctx);
                self.say(if page == Page::Scam { "Tell me what happened. There is no hurry.".to_owned() } else { format!("Here is {}.", page_name(page)) });
            }
            // Everything with those words, or that means the same, and not only files.
            Intent::Find(search) if search.when.is_none() && !search.text.is_empty() && (self.show_found(&search.text, search.kind, false, ctx) || search.kind.is_some() && self.show_found(&search.text, None, false, ctx)) => {}
            Intent::Find(search) => {
                self.go(Page::Files, ctx);
                self.list.search(search);
                let found = self.files.iter().filter(|item| self.list.shows(item)).count();
                self.say(match found {
                    _ if self.lookout.looking => "I am looking through your files now.".to_owned(),
                    0 => "I could not find that. Try just one word from its name.".to_owned(),
                    1 => "I found one. Press Open to look at it.".to_owned(),
                    n => format!("I found {n}. The newest is at the top."),
                });
            }
            Intent::Remember(mut event) => {
                // "Every day at 9", said in the evening, begins tomorrow.
                let now = chrono::Local::now().naive_local();
                if event.repeat == companion_core::calendar::Repeat::Daily && event.date == now.date() && event.time.is_some_and(|time| time < now.time()) {
                    event.date = event.date + chrono::Days::new(1);
                }
                self.add_event(*event, ctx);
                self.sheets.retain(|sheet| *sheet != Sheet::Event);
                self.open_sheet(Sheet::CheckEvent);
                self.ask_about_event();
            }
            Intent::NewLetter => self.new_letter(ctx),
            Intent::NewWork(sort) => self.ask_for_name(sort, ctx),
            Intent::Call(said) => self.call_somebody(&said, ctx),
            // With Watch, "watch television" and "watch iPlayer" are for that.
            Intent::Guide(companion_core::guides::Guide::Entertainment, sought) if self.watch.shelf.on && self.is_for_watch(&sought) => {
                self.told_to_watch(Watching::Find(Wanted { service: Service::named(&sought), ..Wanted::default() }), ctx);
            }
            Intent::Guide(guide, sought) => self.look_in_guide(guide, &sought, ctx),
            Intent::Watch(what) => self.told_to_watch(what, ctx),
            Intent::Sound(sound) => self.change_sound(sound),
            Intent::Play(playing) => self.told_to_play(&playing, ctx),
            Intent::Game(kind) => self.open_game(kind, ctx),
            Intent::Journey(how, to) => self.plan_journey(how, &to, ctx),
            Intent::Network => {
                self.open_settings(crate::pages::settings::Part::Around, ctx);
                self.look_for_networks(ctx);
                self.say("Here is how this computer reaches the internet.");
            }
            Intent::SearchWeb(topic) => {
                if self.page != Page::Internet {
                    self.go(Page::Internet, ctx);
                }
                self.search_or_open(&topic, ctx);
                self.say(format!("I am searching the internet for {topic}."));
            }
            Intent::Shop(Some(shop)) => {
                self.open_shop(shop, "", ctx);
                self.say(format!("I am opening {}.", shop.name()));
            }
            Intent::Shop(None) => {
                self.go(Page::Internet, ctx);
                self.web.shopping = true;
                self.say("Here are the shops. Type what you would like, then press one.");
            }
            Intent::Bank => {
                self.go(Page::Money, ctx);
                self.say(if self.ledger_open { "Press your bank's name at the top. It opens the bank's own website." } else { "Please type your PIN first. Then press your bank's name at the top." });
            }
            Intent::SpentThisMonth => {
                self.go(Page::Money, ctx);
                if !self.ledger_open {
                    return self.say("Please type your PIN first. Then I can show you.");
                }
                let totals = self.ledger.totals(intent::today());
                let free = totals.free_in_words().map(|free| format!(", and {free}")).unwrap_or_default();
                self.say(format!("You have written down {} of spending this month{free}. I can only count what has been entered here.", pounds(totals.money_out)));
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
            Intent::ReturnToWindows => self.ask_first(Dialog::ReturnToWindows),
            Intent::TurnOff => self.ask_first(Dialog::TurnOff),
            Intent::Unknown => self.say("I did not understand that yet. Try “write a letter”, “show my pictures” or “find my electricity bill”."),
        }
    }

    /// False if something here is not saved yet, so that it has stayed.
    pub fn go(&mut self, page: Page, ctx: &egui::Context) -> bool {
        if self.stays_for_work(ctx) {
            return false;
        }
        log::choice("page", &page);
        if self.aloud.is_reading() {
            self.stop_reading();
        }
        self.save_letter();
        self.close_work();
        self.close_reader();
        self.leave_player();
        self.close_game();
        self.leave_map();
        self.watch.close();
        if page == Page::Player {
            self.player.open = self.player.on.as_ref().is_some_and(|on| !on.ended && on.trouble.is_none());
        }
        // A letter that could not be saved is still there to go back to.
        if (page == Page::Documents || page == Page::Files) && !self.letter_is_unsaved() {
            self.letter = None;
        }
        self.photos.close();
        self.circle.tree = None;
        if self.chat.is_open() {
            self.end_chat();
        }
        self.stop_looking(ctx);
        self.devices.screen = devices::Screen::Files;
        self.devices.browse = None;
        self.devices.sending = None;
        self.devices.missing = None;
        self.lesson = None;
        self.scam = Default::default();
        self.money.clear();
        self.list = FileList::default();
        self.settings_part = None;
        self.close_sheets(ctx);
        self.pin = PinForm::default();
        self.page = page;
        // Whoever is talking to Companion goes on seeing it.
        let talking = self.is_talking();
        self.chat.beside = page != Page::Home && (talking || self.chat.beside);
        self.chat.open = talking && page == Page::Home;
        self.list_page = 0;
        self.favourite_documents = false;
        self.close_details();
        self.web.view = View::Pages;
        self.web.shopping = false;
        self.web.logins = None;
        self.web.ready_to_type = if page == Page::Internet { 3 } else { 0 };
        if page == Page::Money { self.open_money() } else { self.close_money() }
        self.money.section = Default::default();
        self.money.clear();
        if page == Page::Email {
            self.vault_used = Instant::now();
            self.open_email(ctx);
        } else {
            self.save_draft();
        }
        let stale = self.scanned_at.is_none_or(|at| at.elapsed() > Duration::from_secs(20));
        let shows_files = matches!(
            page,
            Page::Documents | Page::Spreadsheets | Page::Presentations | Page::Photos | Page::Files | Page::Player
        );
        if shows_files && stale {
            self.look_for_files(ctx);
        }
        true
    }

    pub fn battery_percent(&self) -> Option<u8> {
        self.battery.map(|battery| battery.percent)
    }

    pub fn low_battery(&self) -> Option<u8> {
        self.battery.filter(|battery| battery.percent <= 15 && !battery.charging).map(|battery| battery.percent)
    }

    pub fn is_looking_for_files(&self) -> bool {
        self.lookout.looking
    }

    pub fn look_for_files(&mut self, _: &egui::Context) {
        if !self.lookout.looking {
            self.lookout.look(&self.settings.look_in, &self.settings.not_in, false);
        }
    }

    /// Everywhere, whatever is known already.
    pub fn look_everywhere(&mut self) {
        self.lookout.look(&self.settings.look_in, &self.settings.not_in, true);
    }

    /// Opens a file here if it can be, and only otherwise in another program.
    pub fn open(&mut self, path: &Path, ctx: &egui::Context) {
        if !path.exists() {
            return self.say("I can't find that file any more. It may have been moved or deleted.");
        }
        if self.player.is_possible() && matches!(files::Kind::of(path), Some(files::Kind::Film | files::Kind::Music)) {
            let all = self.on_device_beside(path).unwrap_or_else(|| crate::player::beside(&self.files, path));
            let film = files::Kind::of(path) == Some(files::Kind::Film);
            // Songs go on to the next one. A film is the one that was wanted.
            let queue = if film { vec![path.to_owned()] } else { all };
            let place = queue.iter().position(|one| one == path).unwrap_or(0);
            return self.play(queue, place, ctx);
        }
        if reader::can_show(path) { self.read_file(path, ctx) } else { self.open_elsewhere(path) }
    }

    pub fn open_elsewhere(&mut self, path: &Path) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match platform::open_file(path) {
            Ok(()) => {
                self.note(Task::File(path.into()), format!("looking at “{name}”"));
                self.say(format!("I am opening “{name}”. Press the Home button on the screen to come back here."));
            }
            Err(why) => self.say(why),
        }
    }

    pub fn note_web(&mut self, topic: &str) {
        self.note(Task::Web(topic.to_owned()), format!("looking on the internet for “{}”", topic.trim()));
    }

    /// The same for a document, spreadsheet or slides. The engine keeps trying to
    /// save it for as long as it is open.
    pub fn stays_for_work(&mut self, ctx: &egui::Context) -> bool {
        let unsaved = self.desk.work.as_ref().is_some_and(Work::may_be_lost);
        if self.told_unsaved || !unsaved {
            return self.stayed_at.is_some();
        }
        self.told_unsaved = true;
        self.say("The newest changes here are not saved, because the disk may be full, so I have stayed. Print it, or press the same button again to go without them.");
        self.stayed_at = Some(ctx.cumulative_pass_nr());
        true
    }

    fn letter_is_unsaved(&self) -> bool {
        self.letter.as_ref().is_some_and(Letter::needs_saving)
    }

    /// Goes back to a letter that could not be saved, so that nothing else takes its place.
    pub fn holds_letter(&mut self, ctx: &egui::Context) -> bool {
        self.save_letter();
        if !self.letter_is_unsaved() {
            return false;
        }
        self.go(Page::Documents, ctx);
        self.say("Your last letter is not saved yet, because the disk may be full. Here it is. Make some room, or print it, and then press Finish.");
        true
    }

    /// The first time somebody leaves with a letter that could not be saved, they
    /// are told. The second time they may go without it.
    fn stays_for_letter(&mut self, ctx: &egui::Context) -> bool {
        if self.told_unsaved || !self.holds_letter(ctx) {
            return false;
        }
        self.told_unsaved = true;
        self.say("Your letter is not saved, because the disk may be full, so I have stayed here. Print it, or press the same button again to go without it.");
        true
    }

    pub fn new_letter(&mut self, ctx: &egui::Context) {
        if self.holds_letter(ctx) {
            return;
        }
        if !self.go(Page::Documents, ctx) {
            return;
        }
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
        let had_trouble = letter.trouble;
        match letter.save(&folder) {
            Ok(path) => {
                self.told_unsaved = false;
                let title = letter.title().to_owned();
                self.note(Task::Letter(path), format!("writing a letter called “{title}”"));
                if had_trouble {
                    self.say("There is room again, and your letter is saved now.");
                }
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
            Task::Letter(_) if self.holds_letter(ctx) => return,
            Task::Letter(path) => match letters::load(&path) {
                Ok(words) => {
                    if !self.go(Page::Documents, ctx) {
                        return;
                    }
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
                self.search_or_open(&topic, ctx);
                text += " I am opening it again.";
            }
            Task::Money => {
                self.go(Page::Money, ctx);
                text += " Here it is.";
            }
        }
        self.say(text);
    }

    // ---- Private records ---------------------------------------------------

    pub fn money_is_open(&self) -> bool {
        self.ledger_open
    }

    /// Money records are decrypted only while My Money is on the screen.
    pub fn open_money(&mut self) {
        self.vault_used = Instant::now();
        if self.ledger_open {
            return;
        }
        let Some((ledger, state)) = self.vault.load::<Ledger>("money") else { return };
        self.ledger = ledger;
        self.ledger_open = true;
        match state {
            Loaded::FromBackup => self.say("Your money records were damaged, so I have used the last good copy. Please check the newest entries."),
            Loaded::Damaged => self.say("I could not read your money records. I have kept the damaged file. Please ask someone you trust to help."),
            Loaded::Normal | Loaded::New => {}
        }
        let done = self.ledger.catch_up(intent::today());
        if !done.is_empty() && self.money_changed() {
            self.say(format!("I have written down what was due: {}.", done.join(", ")));
        }
    }

    /// The files behind the vault have changed.
    pub fn reopen_vault(&mut self) {
        self.close_money();
        self.close_email();
        self.vault = Vault::open(self.store.dir());
    }

    /// The PIN has just been typed. Only the screen being used is opened.
    pub fn vault_opened(&mut self, ctx: &egui::Context) {
        self.vault_used = Instant::now();
        self.lock_warned = false;
        match self.page {
            Page::Money => self.open_money(),
            Page::Email => self.open_email(ctx),
            Page::Home if self.chat.looking.is_some() => self.look_now(ctx),
            _ => {}
        }
    }

    fn close_money(&mut self) {
        self.web.close_bank();
        self.ledger = Ledger::default();
        self.ledger_open = false;
    }

    /// Whether something on the screen needs the PIN.
    fn shows_private(&self) -> bool {
        self.chat.looking.is_some() || matches!(self.page, Page::Money | Page::Email | Page::Settings) || self.web.view != View::Pages || self.web.own.is_busy() || self.page == Page::Scam && self.scam.private
    }

    /// With a PIN, private records lock when they are left, and after a few
    /// quiet minutes. An email that is being written is kept first.
    fn lock_when_idle(&mut self, ctx: &egui::Context) {
        if !self.vault.has_pin() || self.vault.is_locked() || !self.settings.setup_done || self.pin.is_showing_code() {
            return;
        }
        // Being read to counts as using it.
        let busy = self.shows_private() && (ctx.input(|i| !i.events.is_empty()) || self.is_speaking());
        if busy || self.email.sending.is_some() {
            self.vault_used = Instant::now();
            self.lock_warned = false;
            return;
        }
        let quiet = self.vault_used.elapsed();
        let allowed = Duration::from_secs(u64::from(self.settings.lock_minutes.clamp(1, 60)).max(if self.web.bank.is_some() { 5 } else { 0 }) * 60);
        let left = self.settings.lock_on_leaving && !self.shows_private();
        if left || quiet > allowed {
            self.lock_now();
            if !left {
                self.say("I have locked your private things, because nothing has been pressed for a while. Nothing is lost.");
            }
        } else if quiet + Duration::from_secs(20) > allowed && self.shows_private() && !self.lock_warned {
            self.lock_warned = true;
            self.say("This will lock in 20 seconds. Move the mouse or press a key to keep it open.");
        }
    }

    pub fn lock_now(&mut self) {
        self.close_email();
        if self.scam.private {
            self.scam = Default::default();
        }
        self.close_reader();
        self.close_details();
        self.vault.lock();
        self.sheets.retain(|sheet| !sheet.is_private());
        self.close_money();
        self.money.clear();
        self.web.logins = None;
        self.dialog = None;
    }

    // ---- Saving -----------------------------------------------------------

    pub fn note(&mut self, task: Task, doing: String) {
        self.recent.note(task, doing);
        let _ = self.store.save("recent", &self.recent);
    }

    /// Returns false, and says so, when the change could not be written down.
    pub fn money_changed(&mut self) -> bool {
        self.note(Task::Money, "looking after your money records".into());
        let saved = self.ledger_open && self.vault.save("money", &self.ledger).is_ok();
        if !saved {
            self.say("I could not save that. The disk may be full. Please ask for help before closing.");
        }
        saved
    }

    pub fn settings_changed(&mut self, ctx: &egui::Context) {
        self.look = Look::new(&self.settings);
        self.look.apply(ctx);
        self.load_background(ctx);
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
        self.chat.meeting = true;
        self.settings_changed(ctx);
    }

    /// Whoever was here before the Paper theme keeps their colours, and is shown
    /// it once. Strong contrast was chosen to be able to read, so it is left alone.
    fn offer_paper(&mut self) {
        if self.settings.seen_paper || !self.settings.setup_done {
            return;
        }
        if matches!(self.settings.theme, Theme::Paper | Theme::Strong) {
            self.settings.seen_paper = true;
        } else if self.page == Page::Home && self.sheets.is_empty() && self.dialog.is_none() && !self.chat.is_open() {
            self.open_sheet(Sheet::TryPaper);
        }
    }

    pub fn try_paper_sheet(&mut self, ui: &mut Ui) {
        let look = self.look;
        for line in [
            "Companion can look like writing paper now, with ink, green book cloth and printed titles, in the style of the 1940s.",
            "The size of your writing and all your other choices stay as they are. You can change back any time in Settings, under Colours and pictures.",
        ] {
            widgets::ink(ui, &look, line, 20.0, false);
        }
        ui.add_space(8.0);
        let chosen = ui.horizontal_wrapped(|ui| {
            let paper = widgets::button(ui, &look, None, "Try the paper look", Style::Main).clicked();
            let keep = widgets::button(ui, &look, None, "Keep what I have", Style::Outline).clicked();
            (paper || keep).then_some(paper)
        });
        if let Some(paper) = chosen.inner {
            self.settings.seen_paper = true;
            self.sheets.pop();
            if paper {
                self.settings.theme = Theme::Paper;
                self.say("This is the paper look. If you would rather have the old colours, they are in Settings, under Colours and pictures.");
            }
        }
    }

    pub fn leave(&mut self, ctx: &egui::Context) {
        self.save_letter();
        self.save_work();
        self.save_draft();
        self.stop_reading();
        self.leaving = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// As if the watcher had asked for this screen to close.
    #[cfg(test)]
    pub fn pretend_asked_to_leave(&mut self) {
        self.asked_to_leave.store(true, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub fn pretend_battery(&mut self, percent: u8, charging: bool) {
        self.battery = Some(Battery { percent, charging });
        self.battery_at = Some(Instant::now());
        self.tell_battery();
    }

    /// Said once each time the battery gets low. Without the normal desktop
    /// nothing else would say it, and the computer would just go off.
    fn tell_battery(&mut self) {
        let low = self.low_battery();
        if let Some(percent) = low.filter(|_| !self.told_battery) {
            self.say(format!("The battery is at {percent}%. Please plug in the computer now."));
        }
        self.told_battery = low.is_some();
    }

    /// Nothing is open, playing or half done, so closing for a minute loses nothing.
    pub fn is_quiet(&self) -> bool {
        let writing = self.letter_is_unsaved() || self.letter.is_some() && self.page == Page::Documents || self.desk.work.is_some() || self.touch.is_some() || self.email.writing.is_some() || !self.ask.is_empty();
        let looking = self.reader.is_some() || !self.web.pages.is_empty() || self.web.bank.is_some() || self.web.popup.is_some() || self.dialog.is_some() || !self.sheets.is_empty();
        let busy = self.watch.on.is_some() || self.player.is_playing() || self.is_talking() || self.is_speaking() || self.printing.is_some() || self.download.is_some() || self.devices.is_busy() || self.devices.copying.is_some() || self.devices.backing.is_some() || self.brain.is_thinking();
        // Another app is in front, or a reminder is waiting to be seen.
        let elsewhere = self.behind_since.is_some() || !self.days.ringing.is_empty();
        !(writing || looking || busy || elsewhere)
    }

    // ---- Each frame -------------------------------------------------------

    fn background_work(&mut self, ctx: &egui::Context) {
        self.stayed_at = self.stayed_at.filter(|at| *at == ctx.cumulative_pass_nr());
        self.assistant_work(ctx);
        self.link_work(ctx);
        self.web_work(ctx);
        self.device_work(ctx);
        self.print_work(ctx);
        self.weather_work(ctx);
        self.calendar_work(ctx);
        self.helps_work(ctx);
        self.around_work(ctx);
        self.people_work(ctx);
        self.map_work(ctx);
        self.guides_work();
        self.watch_work(ctx);
        self.offer_paper();
        self.recall_work();
        self.chat_work(ctx);
        self.reader_work(ctx);
        self.work_work(ctx);
        self.player_work(ctx);
        self.email_work(ctx);
        self.lock_when_idle(ctx);
        self.update_work(ctx);
        while let Ok(news) = self.lookout.news.try_recv() {
            self.files = news.items;
            self.files_round += 1;
            if news.whole {
                (self.lookout.whole, self.lookout.looking, self.lookout.places) = (true, false, news.places);
                self.scanned_at = Some(Instant::now());
            }
        }
        if self.letter.as_ref().is_some_and(Letter::is_time_to_save) {
            self.save_letter();
        }
        if self.battery_at.is_none_or(|at| at.elapsed() > Duration::from_secs(30)) {
            self.battery = platform::battery();
            self.battery_at = Some(Instant::now());
            self.tell_battery();
        }
        if self.asked_to_leave.swap(false, Ordering::Relaxed) {
            self.leave(ctx);
        }
        while let Some(pressed) = self.pressed.as_ref().and_then(|pressed| pressed.try_recv().ok()) {
            self.sound_key(pressed);
        }
        if self.home_pressed.swap(false, Ordering::Relaxed) {
            // What was being watched is closed, so that nobody hears it from behind.
            self.stop_watching();
            self.go(Page::Home, ctx);
            self.stop_film_disc();
            platform::bring_to_front();
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.leaving {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::ReturnToWindows);
        }
        let in_front = ctx.input(|i| i.viewport().focused) != Some(false);
        crate::report::screen_is_alive(in_front);
        let next = if self.mood() == Mood::Ready { 1000 } else { 200 };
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

    /// The way back from any other app: a small window that stays on top. Over a
    /// programme it can also stop it, and make it louder.
    fn home_button(&self, ctx: &egui::Context) {
        let look = self.look;
        let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(egui::vec2(1280.0, 760.0));
        let show = self.watch.on.as_ref().map(|on| (on.hint.clone(), on.remote.clone()));
        let size = match &show {
            Some((hint, remote)) => crate::pages::watch::remote_size(&look, screen, hint, remote),
            None => egui::vec2(190.0 + 40.0 * (look.scale - 1.0), 68.0 * look.scale.min(1.3)),
        };
        let pressed = self.home_pressed.clone();
        // It also shows that a reminder is waiting.
        let (icon, label, (fill, ink)) = if self.days.ringing.is_empty() { (Icon::Home, "Home", (look.accent, look.on_accent)) } else { (Icon::Calendar, "Reminder", (YELLOW, Color32::BLACK)) };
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
            let frame = Frame::new().fill(if show.is_some() { look.navigation } else { fill }).inner_margin(Margin::same(if show.is_some() { 8 } else { 0 }));
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                let mut look = look;
                let home = match &show {
                    Some((hint, remote)) => crate::pages::watch::remote(ui, &look, (icon, label), hint, remote),
                    None => {
                        let height = ui.available_height();
                        (look.rail, look.on_rail) = (fill, ink);
                        widgets::navigation(ui, &look, icon, label, None, false, height).clicked()
                    }
                };
                if home {
                    pressed.store(true, Ordering::Relaxed);
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
        });
    }

    fn paint_background(&self, ui: &Ui) {
        ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, self.look.background);
    }

    /// The user's picture across the top of Home, behind the clock. It fades into
    /// a plain colour before it reaches any words.
    pub fn paint_banner(&self, ui: &Ui, rect: egui::Rect, words_end: f32) {
        let look = self.look;
        if look.paper {
            return self.paint_cover(ui, rect, words_end);
        }
        let round = 14;
        ui.painter().rect_filled(rect, round, look.rail);
        if let Some(picture) = &self.background {
            let area = egui::Rect::from_min_max(egui::pos2((words_end - 60.0).max(rect.left()).min(rect.right() - 1.0), rect.top()), rect.max);
            if area.width() > 90.0 {
                let part = widgets::crop(picture.resolution_vec2(), area.size());
                egui::Image::new(picture).uv(part).corner_radius(egui::CornerRadius { nw: 0, sw: 0, ne: round, se: round }).paint_at(ui, area);
                let mut fade = egui::Mesh::default();
                let clear = look.rail.gamma_multiply(0.0);
                let end = (area.left() + 60.0 + area.width() * 0.3).min(area.right());
                for (x, colour) in [(area.left() - 1.0, look.rail), (area.left() + 60.0, look.rail), (end, clear)] {
                    fade.colored_vertex(egui::pos2(x, rect.top()), colour);
                    fade.colored_vertex(egui::pos2(x, rect.bottom()), colour);
                }
                for at in [0, 2] {
                    fade.add_triangle(at, at + 1, at + 2);
                    fade.add_triangle(at + 1, at + 2, at + 3);
                }
                ui.painter().add(egui::Shape::mesh(fade));
            }
        }
        ui.painter().rect_stroke(rect, round, Stroke::new(look.outline, look.rail_line), egui::StrokeKind::Inside);
    }

    /// The same in the Paper theme: a cloth cover with a fine gold line, and the
    /// picture stuck on it as a print with a white edge.
    fn paint_cover(&self, ui: &Ui, rect: egui::Rect, words_end: f32) {
        let look = self.look;
        let painter = ui.painter();
        painter.rect_filled(rect, 4, look.rail);
        painter.rect_stroke(rect.shrink(5.0), 2, Stroke::new(1.5, look.rail_line), egui::StrokeKind::Inside);
        painter.rect_stroke(rect.shrink(9.0), 1, Stroke::new(0.75, look.rail_line), egui::StrokeKind::Inside);
        let Some(picture) = &self.background else { return };
        let room = egui::Rect::from_min_max(egui::pos2(words_end.max(rect.left()), rect.top() + 14.0), rect.max - egui::vec2(16.0, 14.0));
        if room.width() < 90.0 {
            return;
        }
        let print = egui::Rect::from_min_max(egui::pos2(room.left().max(room.right() - room.height() * 5.5), room.top()), room.max);
        let mut shadow = egui::epaint::RectShape::filled(print.translate(egui::vec2(0.0, 2.0)), 1, egui::Color32::from_black_alpha(110));
        shadow.blur_width = 6.0;
        painter.add(shadow);
        painter.rect_filled(print, 1, look.surface);
        let inside = print.shrink(5.0);
        egui::Image::new(picture).uv(widgets::crop(picture.resolution_vec2(), inside.size())).paint_at(ui, inside);
    }

    fn load_background(&mut self, ctx: &egui::Context) {
        let settings = &self.settings;
        let wanted = (settings.background, settings.own_picture.clone(), settings.theme == Theme::Paper);
        if settings.theme == Theme::Strong || settings.background == Background::Plain {
            self.background = None;
            self.background_of = None;
            return;
        }
        if self.background_of.as_ref() == Some(&wanted) {
            return;
        }
        let farm = |bytes: &[u8]| {
            let mut picture = image::load_from_memory(bytes).expect("the picture is part of the program").into_rgba8();
            if wanted.2 {
                picture.pixels_mut().for_each(as_an_old_print);
            }
            egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], &picture)
        };
        let picture = match (&wanted.0, &wanted.1) {
            (Background::Own, Some(path)) => photos::read(path, 1920),
            _ => Some(farm(include_bytes!("../../../assets/background.jpg"))),
        };
        self.background = picture.map(|picture| ctx.load_texture("background", picture, egui::TextureOptions::LINEAR));
        self.background_of = Some(wanted);
    }

    /// Companion's logo, in the drawing of it that shows up best on this look.
    pub fn logo(&mut self, ui: &mut Ui, size: f32) {
        let theme = self.settings.theme;
        if self.logo.as_ref().is_none_or(|(drawn_for, _)| *drawn_for != theme) {
            let picture = logo_picture(match theme {
                Theme::Strong => LogoOn::Strong,
                Theme::Evening => LogoOn::Dark,
                _ => LogoOn::Light,
            });
            self.logo = Some((theme, ui.ctx().load_texture("logo", picture, egui::TextureOptions::LINEAR)));
        }
        if let Some((_, picture)) = &self.logo {
            // The heading beside it says the name, so it is not read aloud as well.
            let (area, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
            egui::Image::new(picture).paint_at(ui, area);
        }
    }

    #[cfg(test)]
    pub fn shows_logo_for(&self, theme: Theme) -> bool {
        self.logo.as_ref().is_some_and(|(drawn_for, _)| *drawn_for == theme)
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        self.draw_everything(ui);
        if self.look.paper {
            let ctx = ui.ctx();
            self.finish.get_or_insert_with(|| Finish::new(ctx)).apply(ctx, &self.look);
        }
    }

    fn draw_everything(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        crate::layout::fit(&ctx, self.settings.zoom);
        self.needs_work(&ctx);
        self.next_part(&ctx);
        self.typing_work(&ctx);
        self.background_work(&ctx);
        let look = self.look;
        self.paint_background(ui);
        let web = self.page == Page::Internet && self.settings.setup_done;
        let mut large_web = false;
        // The list on the left needs room for itself and for the page beside it.
        let beside = 232.0 + 150.0 * (look.scale - 1.0).clamp(-0.2, 0.7);
        let roomy = ui.available_width() - beside > 560.0 && ui.available_height() > 480.0;
        let mut bar = None;
        if web && self.web.large && !self.web.pages.is_empty() && self.web.view == View::Pages {
            // The page has the whole screen, with "Smaller" always at its top.
            large_web = true;
        } else if self.settings.setup_done && !roomy {
            Panel::top("places")
                .show_separator_line(false)
                .frame(Frame::new().fill(look.rail).inner_margin(Margin::symmetric(12, 8)))
                .show(ui, |ui| self.places_bar(ui));
            bar = Some(self.assistant_panel(ui));
        } else if self.settings.setup_done {
            Panel::left("navigation")
                .exact_size(beside)
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().fill(look.rail).inner_margin(Margin { left: 12, right: 12, top: 12, bottom: 12 }))
                .show(ui, |ui| self.navigation(ui, true));
            bar = Some(self.assistant_panel(ui));
        } else {
            Panel::bottom("setup")
                .exact_size(84.0 * look.scale)
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().fill(look.navigation).inner_margin(Margin::symmetric(36, 12)))
                .show(ui, |ui| self.setup_bar(ui));
        }
        if self.is_printing() {
            Panel::top("printing").show_separator_line(false).frame(Frame::new().inner_margin(Margin { left: 14, right: 12, top: 10, bottom: 0 })).show(ui, |ui| self.print_banner(ui));
        }
        if roomy && !large_web && self.is_beside() {
            Panel::right("companion")
                .exact_size((ui.available_width() * 0.36).min(380.0 * look.scale.sqrt()))
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().fill(look.surface).stroke(look.edge()).inner_margin(Margin::symmetric(18, 14)))
                .show(ui, |ui| {
                    Self::is_the_page(ui);
                    self.companion_beside(ui);
                });
        }
        if web {
            let margin = Margin { left: 14, right: 12, top: 10, bottom: 6 };
            egui::CentralPanel::default().frame(Frame::new().inner_margin(margin)).show(ui, |ui| {
                Self::is_the_page(ui);
                self.internet_page(ui);
            });
        }
        egui::CentralPanel::default().frame(Frame::new().inner_margin(Margin { left: 26, right: 2, top: 18, bottom: 6 })).show(ui, |ui| {
            if web {
                return;
            }
            Self::is_the_page(ui);
            if self.reader.is_some() {
                return self.reader_page(ui);
            }
            if self.desk.work.is_some() {
                return self.work_page(ui);
            }
            if self.page == Page::Money && self.money_is_open() && self.web.bank.is_some() {
                return self.money_beside_bank(ui);
            }
            let height = ui.available_height();
            // Each page keeps its own scroll position, starting at the top.
            let shown = ScrollArea::vertical().id_salt((self.page as u8, self.setup_step, self.settings_part, self.devices.screen as u8, self.photos.place.clone(), self.email_place(), self.money.section, self.scam.place(), self.watch.place())).auto_shrink(false).show(ui, |ui| {
                layout::page_starts(ui, height);
                ui.set_width(ui.available_width() - 24.0);
                if !self.settings.setup_done {
                    return self.setup_page(ui);
                }
                // The simpler Home needs no instructions.
                if self.settings.guided && !(self.settings.simple.on && self.page == Page::Home) {
                    self.guide(ui);
                }
                match self.page {
                    Page::Home => self.home_page(ui),
                    Page::Internet => {}
                    Page::Money => self.money_page(ui),
                    Page::Documents => self.documents_page(ui),
                    Page::Spreadsheets => self.office_page(ui, companion_core::office::Sort::Sheet),
                    Page::Presentations => self.office_page(ui, companion_core::office::Sort::Slides),
                    Page::Photos => self.photos_page(ui),
                    Page::Email => self.email_page(ui),
                    Page::Files => self.files_page(ui),
                    Page::Help => self.help_page(ui),
                    Page::Scam => self.scam_page(ui),
                    Page::Settings => self.settings_page(ui),
                    Page::Weather => self.weather_page(ui),
                    Page::News => self.news_page(ui),
                    Page::Calendar => self.calendar_page(ui),
                    Page::People => self.people_page(ui),
                    Page::Hobbies => self.hobbies_page(ui),
                    Page::Player => self.player_page(ui),
                    Page::Games => self.games_page(ui),
                    Page::Map => self.map_page(ui),
                    Page::Watch => self.watch_page(ui),
                }
            });
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::unique("too tall by"), shown.content_size.y - height));
            #[cfg(not(test))]
            let _ = shown;
        });
        // Drawn last, so that it is also heard and reached last.
        if let Some(area) = bar {
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("assistant bar"));
            self.assistant_bar(&mut inside);
        }
        self.show_slides(&ctx);
        self.whole_film(&ctx);
        self.print_window(&ctx);
        if self.dialog.is_none() {
            if self.web.popup.is_some() {
                self.popup(&ctx);
            } else {
                self.sheet(&ctx);
            }
        }
        self.dialog(&ctx);
        if self.dialog.is_none() {
            self.web_boxes(&ctx);
        }
        self.web_rest();
        self.page_box(&ctx);
        self.draw_needs(&ctx);
    }

    /// Keeps its place along the bottom. Returns the room inside it.
    fn assistant_panel(&mut self, ui: &mut Ui) -> egui::Rect {
        let look = self.look;
        // Very large writing in a small window must still leave room for the page.
        let (least, part) = if ui.available_width() < 760.0 * look.scale { (76.0, 0.25) } else { (74.0, 0.36) };
        self.bar_height = self.bar_height.clamp(least * look.scale, (ui.available_height() * part).max(least * look.scale));
        let shown = Panel::bottom("assistant")
            .exact_size(self.bar_height)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(look.navigation).inner_margin(Margin::symmetric(24, 12)))
            .show(ui, |ui| ui.available_rect_before_wrap());
        let whole = shown.response.rect;
        ui.painter().hline(whole.x_range(), whole.top(), look.edge());
        if look.paper {
            ui.painter().hline(whole.x_range(), whole.top() + 3.0, look.edge());
        }
        shown.inner
    }

    /// In a narrow window, in place of the list on the left.
    fn places_bar(&mut self, ui: &mut Ui) {
        let look = self.look;
        ui.horizontal_wrapped(|ui| {
            let all = widgets::small_with(ui, &look, Some(Icon::Grid), "All places", look.accent, look.on_accent);
            self.parts.0 = vec![all.id];
            if all.clicked() {
                self.open_sheet(Sheet::Places);
            }
            let companion = widgets::small_with(ui, &look, Some(Icon::Assistant), "Ask Companion", look.navigation, look.on_dark);
            self.parts.0.push(companion.id);
            if companion.clicked() {
                let ctx = ui.ctx().clone();
                self.open_companion(false, &ctx);
            }
            for (icon, name, dialog) in [(Icon::Desktop, platform::LEAVE_BUTTON, Dialog::ReturnToWindows), (Icon::Power, "Turn off", Dialog::TurnOff)] {
                let shown = widgets::small_with(ui, &look, Some(icon), name, look.navigation, look.on_dark);
                self.parts.0.push(shown.id);
                if shown.clicked() {
                    self.dialog = Some(dialog);
                }
            }
        });
    }

    fn navigation(&mut self, ui: &mut Ui, roomy: bool) {
        let look = self.look;
        self.parts.0.clear();
        ui.spacing_mut().item_spacing.y = 4.0;
        let top = (44.0 * look.scale.min(1.2)).min(ui.available_height() * 0.07);
        let (name, companion) = ui.allocate_exact_size(vec2(ui.available_width(), top), egui::Sense::click());
        companion.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Ask Companion"));
        ui.painter().rect_filled(name, 10.0, widgets::shade(look.rail, &companion));
        let size = (36.0 * look.scale.min(1.2)).min(top);
        let orb = egui::Rect::from_center_size(egui::pos2(name.left() + 8.0 + size / 2.0, name.top() + size / 2.0), egui::Vec2::splat(size * 1.8));
        widgets::face(ui.painter(), orb, look.here, look.on_here, Mood::Ready, 0.0);
        ui.painter().text(egui::pos2(orb.center().x + size / 2.0 + 12.0, orb.center().y), egui::Align2::LEFT_CENTER, "Companion", look.title(20.0), look.on_rail);
        widgets::focus_ring(ui, &look, &companion, 10.0);
        self.parts.0.push(companion.id);
        if companion.clicked() {
            let ctx = ui.ctx().clone();
            self.open_companion(roomy, &ctx);
        }
        // With fewer places each has more room.
        let places = self.places();
        let (count, most) = if self.settings.simple.on { (places.len(), 72.0) } else { (places.len().max(PLACES.len()), 52.0) };
        let height = ((ui.available_height() - 24.0) / (count + 2) as f32 - 4.0).clamp(34.0, most);
        for (icon, page) in places {
            self.place(ui, icon, page, height);
        }
        // The ways out are kept apart, at the very bottom.
        ui.add_space((ui.available_height() - 2.0 * (height + 4.0) - 12.0).max(4.0));
        let line = ui.available_rect_before_wrap();
        ui.painter().hline(line.x_range(), line.top(), Stroke::new(look.outline, look.rail_line));
        ui.add_space(4.0);
        for (icon, name, dialog) in [(Icon::Desktop, platform::LEAVE_BUTTON, Dialog::ReturnToWindows), (Icon::Power, "Turn off", Dialog::TurnOff)] {
            let shown = widgets::navigation(ui, &look, icon, name, None, false, height);
            self.parts.0.push(shown.id);
            if shown.clicked() {
                self.dialog = Some(dialog);
            }
        }
    }

    fn place(&mut self, ui: &mut Ui, icon: Icon, page: Page, height: f32) {
        let (look, ctx) = (self.look, ui.ctx().clone());
        // Spreadsheets and slides live inside Documents.
        let here = self.page == page || page == Page::Documents && matches!(self.page, Page::Spreadsheets | Page::Presentations) || page == Page::Home && !self.places().iter().any(|(_, listed)| *listed == self.page) && (self.page == Page::Scam || MORE.iter().any(|(_, more)| *more == self.page));
        let shown = widgets::navigation(ui, &look, icon, page_name(page), look.menu_colour(page), here, height);
        self.parts.0.push(shown.id);
        if shown.clicked() {
            self.go(page, &ctx);
            self.say(format!("This is {}.", page_name(page)));
        }
    }

    /// F6 goes round the three parts of every screen: the list on the left, the
    /// page, and the assistant.
    fn next_part(&mut self, ctx: &egui::Context) {
        let free = self.settings.setup_done && self.dialog.is_none() && self.sheets.is_empty();
        if !free || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F6)) {
            return;
        }
        let (list, bar) = (&self.parts.0, self.parts.1);
        let focus = ctx.memory(|memory| memory.focused());
        ctx.memory_mut(|memory| match focus {
            Some(at) if list.contains(&at) => {
                // The first thing on the page is whatever comes after the list.
                if let Some(last) = list.last() {
                    memory.request_focus(*last);
                    memory.move_focus(egui::FocusDirection::Next);
                }
            }
            Some(at) if Some(at) != bar && !self.parts.2.contains(&at) && bar.is_some() => {
                if let Some(bar) = bar {
                    memory.request_focus(bar);
                }
            }
            _ => {
                if let Some(first) = list.first() {
                    memory.request_focus(*first);
                }
            }
        });
    }

    fn assistant_bar(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let mood = self.mood();
        // Fixed columns, so long messages never push the buttons or clock away.
        // With little room the clock and Say it again are left out, so that there
        // is still space to read.
        let tight = ui.available_width() < 800.0 * look.scale;
        let speaking = self.is_speaking() || self.aloud.is_reading();
        let mut buttons: Vec<(Option<Icon>, &str, bool)> = Vec::new();
        if speaking {
            buttons.push((None, "Stop speaking", true));
        } else {
            buttons.push((Some(Icon::Speaker), "Read this page", false));
            if !tight {
                buttons.push((None, "Say it again", false));
            }
        }
        // Companion's own page has a much larger one.
        let has_own = self.on_stage() && !self.is_talking() && !self.chat.meeting && self.chat.turns.is_empty();
        if self.can_talk() && !has_own && !self.chat.meeting {
            buttons.push((Some(Icon::Microphone), if self.is_talking() { "End talk" } else { "Talk" }, !speaking));
        }
        let gap = 10.0;
        ui.spacing_mut().item_spacing.x = gap;
        let wide = |ui: &Ui| buttons.iter().map(|(icon, label, _)| widgets::small_width(ui, &look, icon.is_some() && !tight, label) + gap).sum::<f32>();
        let (buttons_wide, clock) = (wide(ui), if tight { 0.0 } else { 104.0 * look.scale });
        let height = ui.available_height();
        let orb = if tight { 0.0 } else { (44.0 * look.scale.min(1.25)).min(height) };
        let text = ui.available_width() - buttons_wide - clock - orb - 3.0 * gap;
        let mut pressed = None;
        ui.horizontal_centered(|ui| {
            if orb > 0.0 {
                let (area, _) = ui.allocate_exact_size(egui::Vec2::splat(orb), egui::Sense::hover());
                widgets::face(ui.painter(), area.expand(orb * 0.18), look.accent, look.on_accent, mood, ui.input(|i| i.time) as f32);
            }
            ui.allocate_ui_with_layout(vec2(text, height), Layout::top_down(Align::Min), |ui| {
                ui.set_min_width(text);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(format!("Companion: {}", mood.label())).font(look.bold(17.0)).color(look.accent_words));
                // The bar grows for long answers, and very long ones can be scrolled.
                let used = ui.min_rect().height() + 2.0;
                let words = ScrollArea::vertical().id_salt("caption").max_height((height - used).max(20.0)).show(ui, |ui| {
                    // What is already written large is not written twice. It is still announced.
                    let shown = if self.on_stage() && !self.chat.turns.is_empty() && self.chat.unsure.is_none() && !self.is_talking() {
                        "My answer is above."
                    } else if self.is_beside() && !tight {
                        "My answer is beside the page."
                    } else {
                        self.caption.as_str()
                    };
                    let shown = ui.label(RichText::new(shown).font(look.text(19.0)).color(look.on_dark));
                    shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &self.caption));
                    shown
                });
                self.bar_height = 24.0 + used + words.content_size.y + 2.0;
                // Screen readers announce each new message by themselves.
                ui.ctx().accesskit_node_builder(words.inner.id, |node| node.set_live(egui::accesskit::Live::Polite));
            });
            self.parts.2.clear();
            for (index, (icon, label, main)) in buttons.iter().enumerate() {
                let (fill, ink) = look.accent_if(*main);
                let shown = widgets::small_with(ui, &look, icon.filter(|_| !tight), label, fill, ink);
                self.parts.2.push(shown.id);
                if index == 0 {
                    self.parts.1 = Some(shown.id);
                }
                if shown.clicked() {
                    pressed = Some(*label);
                }
            }
            if tight {
                return;
            }
            ui.allocate_ui_with_layout(vec2(clock, height), Layout::top_down(Align::Max), |ui| {
                ui.set_min_width(clock);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(((height - if self.battery.is_some() { 48.0 } else { 26.0 } * look.scale) / 2.0).max(0.0));
                // Home has a much larger clock of its own.
                if self.page != Page::Home || !self.settings.setup_done {
                    let time = Local::now().format("%-I:%M %p").to_string();
                    ui.label(RichText::new(time).font(look.bold(20.0)).color(look.on_dark));
                }
                if let Some(battery) = self.battery {
                    let low = battery.percent <= 15 && !battery.charging;
                    let text = match (low, battery.charging) {
                        (true, _) => "Plug in now".to_owned(),
                        (_, true) => "Charging".to_owned(),
                        _ => format!("Battery {}%", battery.percent),
                    };
                    let (font, colour) = if low { (look.bold(16.0), look.danger_words) } else { (look.text(16.0), look.on_dark_soft) };
                    ui.label(RichText::new(text).font(font).color(colour));
                }
            });
        });
        match pressed {
            Some("Stop speaking") => self.stop_reading(),
            Some("Read this page") => self.read_screen(&ctx),
            Some("Say it again") => self.read_aloud(self.caption()),
            Some("End talk") => self.end_talking("Goodbye. Press Talk whenever you need me."),
            Some("Talk") => self.start_talking(&ctx),
            _ => {}
        }
    }

    fn dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.dialog else { return };
        let look = self.look;
        let leave_title = format!("Go back to {}?", platform::NORMAL_DESKTOP);
        let service = self.brain.name();
        let share_title = match dialog {
            Dialog::Share { name, .. } => format!("May I send {name} to {service}?"),
            Dialog::UseLink { service, .. } => format!("May I ask {service}?"),
            _ => String::new(),
        };
        let tone = match dialog {
            Dialog::TurnOff => Tone::Red,
            Dialog::ReturnToWindows | Dialog::ReplaceWindows => Tone::Yellow,
            _ => Tone::Calm,
        };
        let (title, text, choices): (&str, String, Vec<(&str, Style)>) = match dialog {
            Dialog::AddMoney { what, pence, money_in } => (
                "Shall I write this down?",
                format!("“{what}”, {} {} today.", pounds(*pence), if *money_in { "received" } else { "spent" }),
                vec![("Yes, write it down", Style::Main), ("No", Style::Plain)],
            ),
            Dialog::Share { .. } => (
                &share_title,
                format!("I need it to answer your question. {service} is on the internet, so this would leave your computer. I will ask again next time."),
                vec![("Yes, this once", Style::Main), ("No, keep it private", Style::Plain)],
            ),
            Dialog::UseLink { service, what, sending } => (
                &share_title,
                format!("For: {what}.\n{}\n\n{service} is a service you connected. I will ask again next time.", if sending.is_empty() { "Nothing of yours would be sent.".to_owned() } else { format!("This is what I would send:\n{sending}") }),
                vec![("Yes, this once", Style::Main), ("No", Style::Plain)],
            ),
            Dialog::LookIn(place) => (
                if *place == crate::chat::Private::Email { "May I look in your email?" } else { "May I look in My Money?" },
                match self.chat.looking.as_ref().is_some_and(crate::chat::Looking::is_for_ai) {
                    true => format!("Only to answer this question. {service} would be sent what I find, and it is on the internet. It is locked again afterwards, and I will ask again next time."),
                    false => "Only to answer this question, and only on this computer. It is locked again afterwards, and I will ask again next time.".into(),
                },
                vec![("Yes, this once", Style::Main), ("No", Style::Plain)],
            ),
            Dialog::KnowFaces => (
                "Shall I learn who is in your pictures?",
                "I would look for faces in your photographs, so that you can ask for pictures of somebody. All of it stays on this computer, in secret code. No company is sent anything. You can switch it off in Settings, under Privacy and PIN.".into(),
                vec![("Yes, please", Style::Main), ("No, thank you", Style::Plain)],
            ),
            Dialog::ForgetLearnt => (
                "Forget what I have learnt?",
                "The names you gave to faces go, and what I know about your documents. Your files and pictures are not touched.".into(),
                vec![("Yes, forget it", Style::Danger), ("Keep it", Style::Plain)],
            ),
            Dialog::ForgetWeb => (
                "Forget where you have been?",
                "Every website will forget you, so you will have to sign in again. The searches and pages I remember go too. Your favourites and saved passwords stay.".into(),
                vec![("Yes, forget it all", Style::Danger), ("Keep it", Style::Plain)],
            ),
            Dialog::RemoveAlbum(name) => (
                "Remove this folder?",
                format!("“{name}” will go. Its photographs are kept, and move into Pictures."),
                vec![("Yes, remove the folder", Style::Main), ("Keep it", Style::Plain)],
            ),
            Dialog::RestoreRecords => (
                "Bring back your private records?",
                "Your money records and saved passwords go back to how they were in the backup. Anything newer here is set aside, not deleted.".into(),
                vec![("Yes, bring them back", Style::Danger), ("Keep what I have", Style::Plain)],
            ),
            Dialog::SearchWeb(topic) => (
                "Shall I search the internet?",
                format!("I would look for “{topic}”."),
                vec![("Yes, search", Style::Main), ("No", Style::Plain)],
            ),
            Dialog::SendEmail(text) => ("Send this email?", text.clone(), vec![("Yes, send it", Style::Main), ("Go back to it", Style::Plain)]),
            Dialog::EraseEmail => (
                "Delete this email for good?",
                "It can't be brought back after this.".into(),
                vec![("Yes, delete it", Style::Danger), ("Keep it", Style::Plain)],
            ),
            Dialog::ThrowEmailAway => (
                "Throw this email away?",
                "What you have written will be gone.".into(),
                vec![("Yes, throw it away", Style::Danger), ("Keep it", Style::Plain)],
            ),
            Dialog::RemoveEmailAccount(address) => (
                "Remove this address from Companion?",
                format!("{address} will no longer be shown here. Your emails stay with the email company, and you can add it again."),
                vec![("Yes, remove it", Style::Danger), ("Keep it", Style::Plain)],
            ),
            Dialog::OpenLink(address) => {
                let site = companion_core::browse::host(address).unwrap_or_default().trim_start_matches("www.");
                let warning = companion_core::safety::site_warning(site).map(|why| format!("\n\nBe careful. {why}")).unwrap_or_default();
                (
                    "Open this website?",
                    format!("The link really goes to {site}. Banks and the government never ask you to sign in from an email.{warning}"),
                    if warning.is_empty() { vec![("Yes, open it", Style::Main), ("No, stay here", Style::Plain)] } else { vec![("Open it anyway", Style::Danger), ("No, stay here", Style::Plain)] },
                )
            }
            Dialog::RemovePin => (
                "Stop using a PIN?",
                "Anyone who uses this computer will then be able to open your money records.".into(),
                vec![("Yes, stop using it", Style::Danger), ("Keep my PIN", Style::Plain)],
            ),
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
                vec![("Yes, turn off", Style::Main), ("Restart", Style::Plain), ("Stay here", Style::Plain)],
            ),
            Dialog::RemoveEntry { what, .. } => (
                "Take this out of your records?",
                format!("“{what}” will be removed. You can put it back with Undo."),
                vec![("Take it out", Style::Danger), ("Keep it", Style::Plain)],
            ),
            Dialog::GoBackAVersion => (
                "Go back to the version before?",
                "Companion closes and opens again, which takes about a minute. Everything you have written and saved stays. The next new version will come as usual.".into(),
                vec![("Yes, go back", Style::Main), ("Stay with this one", Style::Plain)],
            ),
            Dialog::ReplaceWindows => (
                "Start Companion instead of Windows?",
                format!("{} Nothing changes until the next sign-in.", platform::BEFORE_INSTEAD).into(),
                vec![("Yes, use Companion instead", Style::Main), ("Go back", Style::Plain)],
            ),
        };
        let mut picked = None;
        let (fill, ink, icon) = match tone {
            Tone::Calm => (look.surface, look.ink, None),
            Tone::Yellow => (YELLOW, Color32::BLACK, Some(Icon::Desktop)),
            Tone::Red => (look.danger, Color32::WHITE, Some(Icon::Power)),
        };
        let frame = Frame::new().fill(fill).stroke(if tone == Tone::Calm { Stroke::new(3.0, look.accent_words) } else { Stroke::new(5.0, ink) }).corner_radius(18).inner_margin(Margin::same(30));
        let big = tone != Tone::Calm;
        // Questions about what Companion may do are asked by its face, with
        // what it promises in lines of their own.
        let face = match dialog {
            Dialog::LookIn(_) | Dialog::Share { .. } | Dialog::UseLink { .. } | Dialog::KnowFaces => Some("I need a yes from you"),
            Dialog::AddMoney { .. } => Some("Is this right?"),
            Dialog::SearchWeb(_) => Some("Asking"),
            _ => None,
        };
        let promises: &[&str] = match dialog {
            Dialog::LookIn(_) if !self.chat.looking.as_ref().is_some_and(crate::chat::Looking::is_for_ai) => &["Only to answer this one question", "It stays on this computer", "It is locked again straight afterwards"],
            _ => &[],
        };
        let modal = egui::Modal::new(egui::Id::unique("question")).frame(frame).backdrop_color(Color32::from_black_alpha(200)).show(ctx, |ui| {
            Self::is_the_page(ui);
            ui.set_width((if big || face.is_some() { 760.0f32 } else { 620.0 }).min(ctx.content_rect().width() - 90.0));
            if let Some(word) = face {
                crate::pages::companion::asking(ui, &look, word);
            }
            ui.horizontal(|ui| {
                if let Some(icon) = icon {
                    let (area, _) = ui.allocate_exact_size(egui::Vec2::splat(72.0), egui::Sense::hover());
                    icon.paint(ui.painter(), area, ink);
                }
                let size = if big { 38.0 } else if face.is_some() { 32.0 } else { 28.0 };
                ui.add(egui::Label::new(RichText::new(title).font(look.bold(size)).color(ink)).wrap());
            });
            if promises.is_empty() {
                ui.label(RichText::new(&text).font(look.text(if big { 24.0 } else { 20.0 })).color(ink));
            } else {
                ui.label(RichText::new(format!("You asked: “{}”", self.chat.turns.iter().rev().find(|turn| turn.mine).map_or("", |turn| turn.text.as_str()))).font(look.text(20.0)).color(ink));
                crate::pages::companion::ticks(ui, &look, promises);
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (index, (label, style)) in choices.iter().enumerate() {
                    let style = match (tone, style) {
                        (Tone::Calm, style) => *style,
                        (Tone::Yellow, Style::Main) => Style::Bold,
                        _ => Style::Plain,
                    };
                    if widgets::button(ui, &look, None, label, style).clicked() {
                        picked = Some(index);
                    }
                }
            });
        });
        if modal.should_close() {
            picked = Some(choices.len() - 1);
        }
        let last = choices.len() - 1;
        let Some(picked) = picked else { return };
        let Some(dialog) = self.dialog.take() else { return };
        if let Dialog::Share { part, .. } = dialog {
            return self.shared(part, picked == 0, ctx);
        }
        if let Dialog::UseLink { .. } = dialog {
            return self.link_answered(picked == 0, ctx);
        }
        if let Dialog::LookIn(_) = dialog {
            return self.look_answered(picked == 0, ctx);
        }
        if picked == last {
            return;
        }
        match dialog {
            Dialog::ReturnToWindows | Dialog::TurnOff if self.stays_for_work(ctx) || self.stays_for_letter(ctx) => {}
            Dialog::ReturnToWindows => {
                if picked == 1 && !self.set_start(false, StartMode::OverWindows, ctx) {
                    return;
                }
                self.leave(ctx);
            }
            Dialog::TurnOff => {
                self.save_letter();
                self.save_work();
                self.save_draft();
                let action = if picked == 0 { Power::TurnOff } else { Power::Restart };
                match platform::power(action) {
                    Ok(()) => self.say("The computer is closing down. Goodbye."),
                    Err(why) => self.say(why),
                }
            }
            Dialog::RemoveEntry { id, what } => {
                self.ledger.remove(id);
                self.money.clear();
                if self.money_changed() {
                    self.say(format!("I have taken out “{what}”. Press Undo to put it back."));
                }
            }
            Dialog::AddMoney { what, pence, money_in } => {
                self.go(Page::Money, ctx);
                if !self.ledger_open {
                    return self.say("Please type your PIN, then ask me again.");
                }
                self.ledger.add(intent::today(), &what, pence, if money_in { Direction::In } else { Direction::Out });
                if self.money_changed() {
                    self.say(format!("I have written down {} for “{what}”.", pounds(pence)));
                }
            }
            Dialog::Share { .. } | Dialog::UseLink { .. } | Dialog::LookIn(_) => {}
            Dialog::KnowFaces => {
                self.settings.know_faces = true;
                self.settings_changed(ctx);
                self.open_sheet(Sheet::Faces);
            }
            Dialog::ForgetLearnt => {
                self.forget_learnt();
                self.settings.know_faces = false;
                self.settings_changed(ctx);
                self.say("I have forgotten it all.");
            }
            Dialog::SendEmail(_) => self.send_email(),
            Dialog::EraseEmail => self.erase_email(),
            Dialog::ThrowEmailAway => self.throw_draft_away(),
            Dialog::RemoveEmailAccount(address) => self.remove_account(&address),
            Dialog::OpenLink(address) => self.visit(&address, ctx),
            Dialog::ForgetWeb => self.forget_web(ctx),
            Dialog::RemoveAlbum(name) => self.remove_album(&name, ctx),
            Dialog::RestoreRecords => self.restore_records(),
            Dialog::SearchWeb(topic) => self.carry_out(Intent::SearchWeb(topic), ctx),
            Dialog::RemovePin => {
                let done = self.vault.remove_pin().is_ok();
                self.say(if done { "Your PIN has been taken away." } else { "Please type your PIN in My Money first." });
            }
            Dialog::GoBackAVersion => self.go_back_a_version(ctx),
            Dialog::ReplaceWindows => {
                if self.set_start(true, StartMode::InsteadOfWindows, ctx) {
                    self.say("Done. Next time you sign in, Companion will start instead of the normal desktop.");
                }
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let started = Instant::now();
        self.draw(ui);
        if let Some(times) = &mut self.times {
            use std::io::Write;
            // The whole of the picture before, the part of this one that is ours, and how
            // many pictures of web pages there have been.
            let before = frame.info().cpu_usage.unwrap_or_default() * 1000.0;
            let _ = writeln!(times, "{:.1},{:?},{:.2},{before:.2},{}", self.started.elapsed().as_secs_f64() * 1000.0, self.page, started.elapsed().as_secs_f64() * 1000.0, self.web.drawn.0);
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_letter();
        self.save_work();
        self.save_draft();
        self.leave_map();
    }
}

/// The list on the left, in the order it never changes from.
pub const PLACES: [(Icon, Page); 11] = [
    (Icon::Home, Page::Home),
    (Icon::Globe, Page::Internet),
    (Icon::Money, Page::Money),
    (Icon::Document, Page::Documents),
    (Icon::Photo, Page::Photos),
    (Icon::Mail, Page::Email),
    (Icon::People, Page::People),
    (Icon::Folder, Page::Files),
    (Icon::Map, Page::Map),
    (Icon::Help, Page::Help),
    (Icon::Settings, Page::Settings),
];

/// In the list on the left once the user has turned it on.
pub const WATCH: (Icon, Page) = (Icon::Television, Page::Watch);

/// Reached from Home, so that the list on the left stays short.
pub const MORE: [(Icon, Page); 6] = [(Icon::Weather, Page::Weather), (Icon::News, Page::News), (Icon::Calendar, Page::Calendar), (Icon::Music, Page::Player), (Icon::Dice, Page::Games), (Icon::Leaf, Page::Hobbies)];

/// Strong enough for a warning, and dark words on it stay above 12 to 1.
const YELLOW: Color32 = Color32::from_rgb(255, 214, 72);

pub fn page_name(page: Page) -> &'static str {
    match page {
        Page::Home => "Home",
        Page::Internet => "Internet",
        Page::Money => "My Money",
        Page::Documents => "Documents",
        Page::Spreadsheets => "Spreadsheets",
        Page::Presentations => "Slides",
        Page::Photos => "Pictures",
        Page::Email => "Email",
        Page::Files => "My Files",
        Page::Help => "Help",
        Page::Settings => "Settings",
        Page::Scam => "Is this a scam?",
        Page::Weather => "Weather",
        Page::News => "News",
        Page::Calendar => "Calendar",
        Page::People => "Contacts",
        Page::Hobbies => "Hobbies",
        Page::Player => "Music and films",
        Page::Games => "Games",
        Page::Map => "Map",
        Page::Watch => "Watch",
    }
}

pub fn greeting() -> &'static str {
    match Local::now().hour() {
        5..12 => "Good morning",
        12..18 => "Good afternoon",
        _ => "Good evening",
    }
}
