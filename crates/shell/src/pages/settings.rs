use crate::{
    app::{App, Dialog},
    layout::{self, Kind, Tile},
    sheets::Sheet,
    theme::install_fonts,
    widgets::{self, Icon, Style},
};
use companion_core::{
    browse::{Cookies, PageColours},
    intent::Page,
    settings::{Background, Lettering, MenuColours, Pointer, Settings, Spacing, StartMode, Steady, Theme},
};
use companion_platform as platform;
use companion_voice::{Speech, VOICES, download};
use eframe::egui::{Context, ProgressBar, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Part {
    Hard,
    Reading,
    Looks,
    Needs,
    Typing,
    Voice,
    Assistant,
    Privacy,
    Backups,
    Around,
    Watch,
    Starting,
    Updates,
}

impl Part {
    pub const ALL: [(Self, Icon, &str, &str); 13] = [
        (Self::Hard, Icon::People, "What is hard for me", "Seeing, hearing, remembering, moving or speaking"),
        (Self::Reading, Icon::Eye, "Size and reading", "Bigger writing, clearer letters, your name"),
        (Self::Looks, Icon::Palette, "Colours and pictures", "Theme, background and menu colours"),
        (Self::Needs, Icon::Help, "Seeing, moving and reading", "Shaky hands, a bigger pointer, hearing what I point at"),
        (Self::Typing, Icon::Keyboard, "Typing and words", "The large typing box, offered words, and my dictionary"),
        (Self::Voice, Icon::Speaker, "Voice and talking", "Reading aloud, and who I sound like"),
        (Self::Assistant, Icon::Assistant, "AI assistant", "Which AI helps you, and what it may see"),
        (Self::Privacy, Icon::Lock, "Privacy and PIN", "Keep your records to yourself"),
        (Self::Backups, Icon::Backup, "Backups", "A second copy of your files, on a drive"),
        (Self::Around, Icon::Wifi, "Internet, sound and screen", "Wi-Fi, how loud, and how bright"),
        (Self::Watch, Icon::Television, "Television and films", "Watch iPlayer, YouTube, Disney+ and others from one place"),
        (Self::Starting, Icon::Power, "Starting up", "Open Companion with the computer"),
        (Self::Updates, Icon::Star, "New versions", "Look for one, or go back to the one before"),
    ];

    pub fn title(self) -> &'static str {
        Self::ALL.iter().find(|part| part.0 == self).map_or("Settings", |part| part.2)
    }
}

/// Something with several answers. Settings shows the answer now on a block,
/// and the others in a pop-up. Setup shows them all at once.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    Everything,
    Writing,
    Letters,
    Spacing,
    Theme,
    Background,
    Menu,
    Voice,
    Speed,
    Quiet,
    Cookies,
    Steady,
    Resting,
    Pointer,
    PageColours,
    Turns,
}

pub struct Choices {
    pub title: &'static str,
    icon: Icon,
    about: &'static str,
    /// A name, a few words about it, and whether it is the one in use.
    options: Vec<(String, String, bool)>,
    /// What to call an answer set by hand.
    by_hand: String,
}

impl Choices {
    pub fn now(&self) -> &str {
        self.options.iter().find(|option| option.2).map_or(self.by_hand.as_str(), |option| option.0.as_str())
    }
}

const THEMES: [(&str, &str, Theme); 4] = [
    ("Paper", "Writing paper and ink, in the style of the 1940s", Theme::Paper),
    ("Daylight", "Light and airy with dark writing", Theme::Daylight),
    ("Evening", "Dark blue with light writing. Restful for the eyes", Theme::Evening),
    ("Strong contrast", "Black and white, with clear edges", Theme::Strong),
];
const LETTERS: [(&str, &str, Lettering); 3] = [
    ("Clear", "Made for people with low vision", Lettering::Clear),
    ("Familiar", "Like the letters in most programs", Lettering::Familiar),
    ("Dyslexia friendly", "Heavier at the bottom, so letters stay the right way up", Lettering::Dyslexia),
];
const MENUS: [(&str, &str, MenuColours); 3] = [
    ("Pastel", "A soft colour for each place", MenuColours::Pastel),
    ("Colour blind", "Only blues and yellows, which are the easiest to tell apart", MenuColours::ColourBlind),
    ("Plain", "One colour for everything", MenuColours::Plain),
];
const SPACINGS: [(&str, &str, Spacing); 3] = [
    ("Close together", "More fits on the screen", Spacing::Close),
    ("Normal", "What most people like", Spacing::Normal),
    ("Roomy", "Further apart, so it is harder to press the wrong thing", Spacing::Roomy),
];
const BACKGROUNDS: [(&str, &str, Background); 3] =
    [("The farm", "Fields and trees", Background::Farm), ("Plain", "One calm colour", Background::Plain), ("My own picture", "The one you chose in Pictures", Background::Own)];
const SPEEDS: [(&str, &str, i32); 5] = [("Slow", "", -5), ("Steady", "", -2), ("Normal", "", 0), ("Quick", "", 4), ("Very quick", "", 9)];
const QUIET: [(&str, &str, u32); 4] = [("1 minute", "", 1), ("2 minutes", "", 2), ("5 minutes", "", 5), ("10 minutes", "", 10)];
const COOKIES: [(&str, &str, Cookies); 3] = [
    ("Allow essential cookies only", "The best choice for most people. Advertisers can't use them to follow you", Cookies::Essential),
    ("Accept all cookies", "The question goes away on more websites, but advertisers learn more about you", Cookies::Accept),
    ("Ask me each time", "I show the question at the top of the page", Cookies::AskEachTime),
];

const STEADY: [(&str, &str, Steady); 3] = [
    ("Off", "Every press counts", Steady::Off),
    ("Some", "A second press straight after the first is not counted", Steady::Some),
    ("Most", "There must be nearly a second between presses", Steady::Most),
];
const RESTING: [(&str, &str, f32); 4] =
    [("Off", "Only pressing a button presses", 0.0), ("After 1 second", "", 1.0), ("After 2 seconds", "", 2.0), ("After 3 seconds", "", 3.0)];
const TURNS: [(&str, &str, f32); 5] = [("Off", "", 0.0), ("1 second each", "", 1.0), ("2 seconds each", "", 2.0), ("3 seconds each", "", 3.0), ("5 seconds each", "", 5.0)];
const POINTERS: [(&str, &str, Pointer); 3] = [("Normal", "", Pointer::Normal), ("Large", "", Pointer::Large), ("Very large", "", Pointer::VeryLarge)];
const PAGE_COLOURS: [(&str, &str, PageColours); 3] = [
    ("As they were made", "Each website's own colours", PageColours::AsMade),
    ("Stronger", "Black writing on white, with every link underlined", PageColours::Stronger),
    ("Dark", "Light writing on dark, which is softer on the eyes", PageColours::Dark),
];

fn options<T: PartialEq>(list: &[(&str, &str, T)], now: &T) -> Vec<(String, String, bool)> {
    list.iter().map(|(name, about, value)| ((*name).to_owned(), (*about).to_owned(), value == now)).collect()
}

fn sizes(list: &[(&str, f32)], now: f32) -> Vec<(String, String, bool)> {
    list.iter().map(|(name, size)| ((*name).to_owned(), String::new(), (now - size).abs() < 0.01)).collect()
}

impl App {
    pub fn group(&self, group: Group) -> Choices {
        let settings = &self.settings;
        let percent = |size: f32| format!("Set by hand, {:.0}%", size * 100.0);
        let (title, icon, about, options, by_hand) = match group {
            Group::Everything => ("Size of everything", Icon::Eye, "Writing, buttons and pictures together.", sizes(&Settings::ZOOMS, settings.zoom), percent(settings.zoom)),
            Group::Writing => ("Size of the writing", Icon::Document, "Only the words.", sizes(&Settings::TEXT_SIZES, settings.text_scale), percent(settings.text_scale)),
            Group::Letters => ("Shape of the letters", Icon::Document, "", options(&LETTERS, &settings.lettering), String::new()),
            Group::Spacing => ("Space between things", Icon::Grid, "", options(&SPACINGS, &settings.spacing), String::new()),
            Group::Theme => ("Theme", Icon::Palette, "", options(&THEMES, &settings.theme), String::new()),
            Group::Background => {
                let mut list = options(&BACKGROUNDS, &settings.background);
                if settings.own_picture.is_none() {
                    list.pop();
                }
                ("Background", Icon::Photo, "To use your own, open it in Pictures, press More choices, then Use as my background.", list, String::new())
            }
            Group::Menu => ("Colours of the list on the left", Icon::Palette, "", options(&MENUS, &settings.menu), String::new()),
            Group::Voice => {
                let list = VOICES.iter().map(|voice| (voice.name.to_owned(), voice.about.to_owned(), settings.voice == voice.name)).collect();
                ("Who I sound like", Icon::Speaker, "", list, String::new())
            }
            Group::Speed => ("How fast I speak", Icon::Speaker, "", options(&SPEEDS, &settings.speech_rate), "Your own".into()),
            Group::Quiet => ("Lock when nothing is pressed for", Icon::Lock, "Private screens lock by themselves.", options(&QUIET, &settings.lock_minutes), format!("{} minutes", settings.lock_minutes)),
            Group::Cookies => ("When a website asks about cookies", Icon::Globe, "Cookies let a website remember you.", options(&COOKIES, &settings.cookies), "Not chosen yet".into()),
            Group::Steady => ("Steady my presses", Icon::Lock, "For hands that shake. It also stops a letter being typed again and again when a key is held.", options(&STEADY, &settings.needs.steady), String::new()),
            Group::Resting => ("Press by resting", Icon::Tick, "Hold the pointer still over something and it is pressed for you. A ring shows when.", options(&RESTING, &settings.needs.rest_to_press), format!("After {} seconds", settings.needs.rest_to_press)),
            Group::Pointer => ("Size of the pointer", Icon::Eye, "", options(&POINTERS, &settings.needs.pointer), String::new()),
            Group::Turns => ("One button", Icon::Keyboard, "Each choice lights up in turn. Press the space bar, Enter, or your own button when it is the right one. It may not reach everything inside a website.", options(&TURNS, &settings.needs.take_turns), format!("{} seconds each", settings.needs.take_turns)),
            Group::PageColours => ("Colours of websites", Icon::Globe, "Banks and other websites.", options(&PAGE_COLOURS, &settings.needs.page_colours), String::new()),
        };
        Choices { title, icon, about, options, by_hand }
    }

    fn choose(&mut self, group: Group, index: usize) {
        let settings = &mut self.settings;
        match group {
            Group::Everything => settings.zoom = Settings::ZOOMS[index].1,
            Group::Writing => settings.text_scale = Settings::TEXT_SIZES[index].1,
            Group::Letters => settings.lettering = LETTERS[index].2,
            Group::Spacing => settings.spacing = SPACINGS[index].2,
            Group::Theme => settings.theme = THEMES[index].2,
            Group::Background => settings.background = BACKGROUNDS[index].2,
            Group::Menu => settings.menu = MENUS[index].2,
            Group::Voice => settings.voice = VOICES[index].name.into(),
            Group::Speed => settings.speech_rate = SPEEDS[index].2,
            Group::Quiet => settings.lock_minutes = QUIET[index].2,
            Group::Cookies => settings.cookies = COOKIES[index].2,
            Group::Steady => settings.needs.steady = STEADY[index].2,
            Group::Resting => settings.needs.rest_to_press = RESTING[index].2,
            Group::Pointer => settings.needs.pointer = POINTERS[index].2,
            Group::Turns => settings.needs.take_turns = TURNS[index].2,
            Group::PageColours => settings.needs.page_colours = PAGE_COLOURS[index].2,
        }
    }

    /// All the answers, each on a block. Pressing one tries it straight away.
    pub fn group_choices(&mut self, ui: &mut Ui, group: Group) {
        let look = self.look;
        let choices = self.group(group);
        if !choices.about.is_empty() {
            widgets::words(ui, &look, choices.about);
        }
        let tiles: Vec<_> = choices.options.iter().map(|(title, about, on)| Tile { icon: None, title, about, kind: Kind::Choice(*on) }).collect();
        let least = if choices.options.iter().all(|option| option.1.is_empty()) { 140.0 } else { 215.0 };
        if let Some(index) = layout::tiles(ui, &look, least, 5, &tiles) {
            self.choose(group, index);
        }
        let by_hand = match group {
            Group::Everything => &mut self.settings.zoom,
            Group::Writing => &mut self.settings.text_scale,
            _ => return,
        };
        if !self.sheets.is_empty() {
            widgets::words(ui, &look, "Or a little at a time:");
            ui.horizontal(|ui| {
                ui.set_row_height(56.0);
                if widgets::button(ui, &look, None, "Smaller by a little", Style::Outline).clicked() {
                    *by_hand = Settings::nudge(*by_hand, false);
                }
                ui.label(eframe::egui::RichText::new(format!("{:.0}%", *by_hand * 100.0)).font(look.bold(24.0)).color(look.on_dark));
                if widgets::button(ui, &look, None, "Bigger by a little", Style::Outline).clicked() {
                    *by_hand = Settings::nudge(*by_hand, true);
                }
            });
        }
    }

    /// The answers there are now, on blocks. In setup, everything to choose from.
    pub fn groups(&mut self, ui: &mut Ui, groups: &[Group]) {
        let look = self.look;
        if !self.settings.setup_done {
            for group in groups {
                widgets::subheading(ui, &look, self.group(*group).title);
                self.group_choices(ui, *group);
            }
            return;
        }
        let all: Vec<_> = groups.iter().map(|group| self.group(*group)).collect();
        let tiles: Vec<_> = all.iter().map(|one| Tile { icon: Some(one.icon), title: one.title, about: "", kind: Kind::Now(one.now()) }).collect();
        if let Some(index) = layout::tiles(ui, &look, 270.0, 3, &tiles) {
            self.open_sheet(Sheet::Choose(groups[index]));
        }
    }

    pub fn open_settings(&mut self, part: Part, ctx: &Context) {
        self.go(Page::Settings, ctx);
        self.settings_part = Some(part);
    }

    /// The name of a part of Settings, with the way back. Returns whether to go back.
    fn settings_header(&mut self, ui: &mut Ui, part: Part) -> bool {
        let look = self.look;
        let about = if part == Part::Assistant { "You don't need an AI." } else { Part::ALL.iter().find(|one| one.0 == part).map_or("", |one| one.3) };
        widgets::header(ui, &look, part.title(), about, |ui| {
            if part == Part::Assistant {
                self.ai_answers(ui);
            }
            widgets::small_with(ui, &look, Some(Icon::Back), "Back to Settings", look.navigation, look.on_dark).clicked()
        })
    }

    pub fn settings_page(&mut self, ui: &mut Ui) {
        let look = self.look;
        if let Some(part) = self.settings_part {
            if self.pin.is_showing_code() {
                widgets::heading(ui, &look, part.title());
            } else if self.settings_header(ui, part) {
                self.settings_part = None;
                self.pin = Default::default();
            }
            return self.settings_part_page(ui, part);
        }
        widgets::header(ui, &look, "Settings", "Choose what you would like to change. Changes are saved for you.", |_| ());
        let tiles = Part::ALL.map(|(_, icon, title, about)| Tile { icon: Some(icon), title, about, kind: Kind::Open });
        if let Some(index) = layout::filled(ui, &look, 380.0, 3, &tiles, 8.0, 130.0) {
            self.settings_part = Some(Part::ALL[index].0);
        }
    }

    /// One group of settings. Setup shows the same ones.
    pub fn settings_part_page(&mut self, ui: &mut Ui, part: Part) {
        let ctx = ui.ctx().clone();
        let before = self.settings.clone();
        match part {
            Part::Hard => self.hard_section(ui),
            Part::Reading => self.reading_section(ui),
            Part::Looks => self.groups(ui, &[Group::Theme, Group::Background, Group::Menu]),
            Part::Needs => self.needs_section(ui),
            Part::Typing => self.typing_section(ui),
            Part::Voice => self.voice_section(ui),
            Part::Assistant => self.ai_page(ui),
            Part::Privacy => self.pin_section(ui),
            Part::Backups => self.backup_section(ui),
            Part::Around => self.around_section(ui),
            Part::Watch => self.watch_settings(ui),
            Part::Starting => self.starting_section(ui),
            Part::Updates => self.updates_section(ui),
        }
        self.settle_settings(&before, &ctx);
    }

    /// Saves and shows whatever has just been changed.
    pub fn settle_settings(&mut self, before: &Settings, ctx: &Context) {
        if self.settings == *before {
            return;
        }
        if self.settings.lettering != before.lettering || self.settings.theme != before.theme {
            install_fonts(ctx, self.settings.lettering, self.settings.theme);
        }
        self.settings_changed(ctx);
        if self.settings.needs.page_colours != before.needs.page_colours || self.settings.text_scale != before.text_scale {
            self.web.set_looks(self.settings.needs.page_colours, self.settings.text_scale);
        }
        if self.settings.cookies != before.cookies {
            self.web.set_cookies(self.settings.cookies);
        }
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
        if !self.settings.setup_done {
            widgets::words(ui, &look, "Press a choice to try it. It changes straight away.");
            return self.groups(ui, &[Group::Writing, Group::Letters]);
        }
        widgets::words(ui, &look, "Press a block to change it.");
        self.groups(ui, &[Group::Everything, Group::Writing, Group::Letters, Group::Spacing]);
        let name = self.settings.name.trim().to_owned();
        let tiles = [
            Tile { icon: Some(Icon::Help), title: "Instructions on every screen", about: "Tells you where you are and what to do next", kind: Kind::Switch(self.settings.guided) },
            Tile { icon: Some(Icon::Home), title: "What I call you", about: "", kind: Kind::Now(if name.is_empty() { "Nothing yet" } else { &name }) },
        ];
        match layout::tiles(ui, &look, 270.0, 3, &tiles) {
            Some(0) => self.settings.guided = !self.settings.guided,
            Some(_) => self.open_sheet(Sheet::Name),
            None => {}
        }
    }

    fn needs_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        widgets::words(ui, &look, "These work on every screen, and on websites too.");
        let needs = self.settings.needs;
        let tiles = [
            Tile { icon: Some(Icon::Speaker), title: "Read out what I point at", about: "Rest the pointer on something, or move to it with the Tab key, and I say what it is", kind: Kind::Switch(needs.point_to_hear) },
            Tile { icon: Some(Icon::Document), title: "Reading band", about: "Makes everything darker except the lines around the pointer", kind: Kind::Switch(needs.band) },
            Tile { icon: Some(Icon::Calendar), title: "Light for reminders", about: "The edge of the screen slowly lights up when there is a reminder", kind: Kind::Switch(needs.flash) },
        ];
        match layout::tiles(ui, &look, 250.0, 3, &tiles) {
            Some(0) => self.settings.needs.point_to_hear = !needs.point_to_hear,
            Some(1) => self.settings.needs.band = !needs.band,
            Some(_) => self.settings.needs.flash = !needs.flash,
            None => {}
        }
        self.groups(ui, &[Group::Steady, Group::Resting, Group::Pointer, Group::PageColours, Group::Turns]);
    }

    fn voice_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let aloud = Tile { icon: Some(Icon::Speaker), title: "Read aloud", about: "I speak my messages. They are always written too", kind: Kind::Switch(self.settings.speak) };
        if layout::tiles(ui, &look, 400.0, 1, &[aloud]).is_some() {
            self.settings.speak = !self.settings.speak;
        }
        if self.speech.is_possible() && !self.speech.is_ready() {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, "A realistic voice, and talking with me", 24.0, true);
                widgets::ink(ui, &look, "This lets me speak like a person and hear you. It works on this computer, so what you say aloud is never recorded or sent as sound.", 20.0, false);
                widgets::ink(ui, &look, &format!("It needs one download of about {} megabytes.", download::megabytes(&self.voice_folder)), 20.0, false);
                if let Some(download) = &self.download {
                    let part = download.progress();
                    let text = if part > 0.995 { "Nearly ready. Unpacking…".to_owned() } else { format!("{:.0}% has arrived", part * 100.0) };
                    widgets::ink(ui, &look, &text, 20.0, true);
                    ui.add(ProgressBar::new(part).desired_height(22.0).fill(look.accent));
                } else if widgets::button(ui, &look, Some(Icon::Speaker), "Get the realistic voice", Style::Main).clicked() {
                    self.get_voice(&ctx);
                }
            });
        }
        if Speech::POSSIBLE && !self.speech.is_possible() {
            widgets::ink(ui, &look, "The realistic voice could not start on this computer, so I am using the computer's own voice.", 20.0, false);
        }
        if self.speech.is_ready() {
            self.groups(ui, &[Group::Voice, Group::Speed]);
        } else {
            self.groups(ui, &[Group::Speed]);
        }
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
