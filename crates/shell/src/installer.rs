//! The guided setup for Windows: a window that puts Companion on a computer, or
//! takes it off again, in short steps. It is the same program as Companion. It
//! opens this way when its file is called Companion-Setup, so that there is only
//! one thing to download, to sign and to keep up to date.

use crate::{
    app::{LogoOn, logo_picture},
    finish::Finish,
    layout::{self, Kind, Tile},
    report,
    theme::{Look, install_fonts},
    widgets::{self, Icon, Style},
};
use companion_core::{
    log,
    settings::{Need, Settings, StartMode, Theme},
    storage::Store,
    supervise::Graphics,
};
use companion_platform::{self as platform, Computer, Result};
use companion_update::{Version, own};
use eframe::egui::{self, Align, CentralPanel, Context, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, Ui, ViewportCommand, accesskit::Live};
use std::{
    path::Path,
    process::{Command, ExitCode},
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

/// What drawing the window is started with, and whether it is to take Companion off.
pub const SCREEN: &str = "--setup-screen";
pub const REMOVE: &str = "--remove";
const NAME: &str = "Companion Setup";
/// Companion, the version before it, a new one that is waiting, and room to spare.
const ROOM: u64 = 1_000_000_000;

/// Everything setup does to a computer, so that the tests can do it to none.
pub trait Hands: Send + Sync {
    fn computer(&self) -> Computer;
    fn is_open(&self) -> bool;
    fn ask_to_close(&self);
    fn install(&self) -> Result<()>;
    fn is_in_place(&self) -> bool;
    fn start(&self, with_computer: bool, instead: bool) -> Result<()>;
    fn open(&self) -> Result<()>;
    fn remove(&self) -> Result<()>;
    fn say(&self, words: &str);
    fn hush(&self);
}

#[derive(Default)]
struct Real(platform::Voice);

impl Hands for Real {
    fn computer(&self) -> Computer {
        platform::this_computer()
    }
    fn is_open(&self) -> bool {
        platform::is_open()
    }
    fn ask_to_close(&self) {
        platform::ask_to_close();
    }
    fn install(&self) -> Result<()> {
        put_on()
    }
    fn is_in_place(&self) -> bool {
        platform::is_in_place()
    }
    fn start(&self, with_computer: bool, instead: bool) -> Result<()> {
        platform::set_starts_with_computer(with_computer, instead)
    }
    fn open(&self) -> Result<()> {
        platform::open_installed()
    }
    fn remove(&self) -> Result<()> {
        platform::uninstall()
    }
    fn say(&self, words: &str) {
        self.0.say(words, Settings::default().speech_rate);
    }
    fn hush(&self) {
        self.0.stop();
    }
}

/// Windows is told the version that the updater goes by, which differs from the
/// one in Cargo.toml while updates are being tested.
fn put_on() -> Result<()> {
    platform::install()?;
    platform::set_installed_version(&own().to_string());
    Ok(())
}

/// Browsers write a dot for a space, and a number when it was fetched before.
pub fn is_named_so(program: &Path) -> bool {
    let name: String = program.file_stem().unwrap_or_default().to_string_lossy().to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    name.starts_with("companionsetup")
}

/// Opens the window, with the other graphics if the usual ones don't work here.
pub fn run(remove: bool) -> ExitCode {
    log::start(&report::folder(), "setup");
    let Ok(program) = std::env::current_exe() else { return ExitCode::FAILURE };
    for graphics in [None, Some("--alternative-graphics")] {
        let mut command = Command::new(&program);
        command.arg(SCREEN).args(remove.then_some(REMOVE)).args(graphics);
        if command.status().is_ok_and(|status| status.success()) {
            return ExitCode::SUCCESS;
        }
        log::note("the setup window closed by itself");
    }
    platform::show_message(NAME, "Setup could not draw its window on this computer. Nothing is lost.\n\nRestart the computer and open Companion Setup again. If this comes back, the screen driver may need an update, which is under Windows Update in Settings.");
    ExitCode::FAILURE
}

/// Without a window, for somebody who looks after many computers.
pub fn install_quietly(with_computer: bool) -> ExitCode {
    let older = platform::installed_version().and_then(|version| Version::read(&version)).is_none_or(|here| here <= own());
    if older && platform::close_without_asking() && put_on().is_ok() && (!with_computer || platform::set_starts_with_computer(true, false).is_ok()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub fn remove_quietly() -> ExitCode {
    if platform::close_without_asking() && platform::uninstall().is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

pub fn screen(graphics: Graphics, remove: bool) -> ExitCode {
    log::start(&report::folder(), "setup-screen");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(NAME).with_app_id("CompanionSetup").with_icon(crate::window_icon()).with_inner_size([1100.0, 700.0]).with_maximized(true).with_active(true),
        renderer: if graphics == Graphics::OpenGl { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    let made = eframe::run_native(NAME, options, Box::new(move |cc| Ok(Box::new(Setup::new(&cc.egui_ctx, Arc::new(Real::default()), &platform::data_dir(), remove)))));
    match made {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::fault("opening the setup window", &error);
            ExitCode::FAILURE
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Welcome,
    /// Companion is on this computer already.
    Here,
    Check,
    Helping,
    Opening,
    Ready,
    Working,
    Done,
    Trouble,
    Remove,
    Removing,
    Removed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Opens {
    WithComputer,
    ByHand,
    Instead,
}

/// A line with a sign beside it. One that stops setup says what to do.
struct Fact {
    fine: bool,
    /// Setup can go on, but this is worth knowing first.
    careful: bool,
    words: String,
}

impl Fact {
    fn new(fine: bool, words: impl Into<String>) -> Self {
        Self { fine, careful: false, words: words.into() }
    }
}

/// Everything on one page. It is drawn from this, and read aloud from this, so
/// that the two never differ.
#[derive(Default)]
struct Shown {
    title: String,
    words: Vec<String>,
    facts: Vec<Fact>,
    /// A picture, a name, some words about it, and whether it is chosen. Blocks
    /// that can't be chosen go straight on.
    tiles: Vec<(Icon, String, String, Option<bool>)>,
    main: Option<(Icon, &'static str)>,
    other: Option<&'static str>,
    back: bool,
}

pub struct Setup {
    hands: Arc<dyn Hands>,
    store: Store,
    settings: Settings,
    computer: Computer,
    look: Look,
    finish: Option<Finish>,
    sign: egui::TextureHandle,
    pub page: Page,
    /// Setting it up for somebody else.
    helper: bool,
    opens: Opens,
    /// Only the program is changed. What was chosen before stays.
    keep_choices: bool,
    /// Windows Settings asked for it to be taken off, and nothing else.
    only_removes: bool,
    /// The page came up just now, and its main button should be ready for Enter.
    fresh: bool,
    aloud: bool,
    /// Whether Companion was open when it was last looked at, and when that was.
    open: bool,
    looked: Instant,
    work: Option<Receiver<Result<()>>>,
    trouble: String,
}

impl Setup {
    pub fn new(ctx: &Context, hands: Arc<dyn Hands>, data: &Path, remove: bool) -> Self {
        let computer = hands.computer();
        let store = Store::new(data);
        let mut settings = store.load::<Settings>("settings").0;
        if !settings.setup_done && computer.strong_contrast {
            settings.theme = Theme::Strong;
        }
        let page = match (remove, &computer.installed) {
            (true, _) => Page::Remove,
            (false, Some(_)) => Page::Here,
            (false, None) => Page::Welcome,
        };
        let look = Look::new(&settings);
        look.apply(ctx);
        install_fonts(ctx, settings.lettering, settings.theme);
        let sign = sign(ctx, settings.theme);
        let setup = Self {
            open: hands.is_open(),
            looked: Instant::now(),
            aloud: !computer.screen_reader,
            hands,
            store,
            settings,
            computer,
            look,
            finish: None,
            sign,
            page,
            helper: false,
            opens: Opens::WithComputer,
            keep_choices: false,
            only_removes: remove,
            fresh: true,
            work: None,
            trouble: String::new(),
        };
        setup.read_page();
        setup
    }

    fn here(&self) -> Option<Version> {
        self.computer.installed.as_deref().and_then(Version::read)
    }

    /// The pages with a number, in order.
    fn steps(&self) -> &'static [Page] {
        if self.keep_choices {
            &[Page::Check, Page::Ready]
        } else if self.settings.setup_done {
            // Somebody had Companion before, and chose how it looks then.
            &[Page::Check, Page::Opening, Page::Ready]
        } else {
            &[Page::Check, Page::Helping, Page::Opening, Page::Ready]
        }
    }

    fn step(&self) -> Option<usize> {
        self.steps().iter().position(|page| *page == self.page)
    }

    fn go(&mut self, page: Page) {
        log::choice("setup page", &page);
        self.page = page;
        self.fresh = true;
        self.read_page();
    }

    /// The first page, or the one that says Companion is here already.
    fn first(&self) -> Page {
        if self.computer.installed.is_some() { Page::Here } else { Page::Welcome }
    }

    fn facts(&self) -> Vec<Fact> {
        let Computer { account, signed_in, new_enough, free, .. } = &self.computer;
        let mut facts = Vec::new();
        let mut add = |fine, words: String| facts.push(Fact::new(fine, words));
        if self.is_wrong_account() {
            add(false, format!("Setup was opened as {account}, but {signed_in} is using this computer. Companion would go to the wrong person. Close this, then open Setup again with an ordinary double-click, not with “Run as administrator”."));
        } else if !account.is_empty() {
            let more = if self.helper { " If that is not who will use Companion, close this, sign in to Windows as them, and open Setup again." } else { "" };
            add(true, format!("Companion will be for the person signed in now, {account}. Nobody else’s account is changed.{more}"));
        }
        if *new_enough {
            add(true, "This is Windows 11, which Companion is made for.".into());
        } else {
            facts.push(Fact { careful: true, ..Fact::new(true, "This is an older Windows. Companion is made for Windows 11 and has not been tried here, so some things may not work.") });
        }
        let mut add = |fine, words: String| facts.push(Fact::new(fine, words));
        match free {
            Some(free) if *free < ROOM => add(false, format!("There is not enough room. Companion needs 1 gigabyte, and this computer has {} megabytes free. Empty the Recycle Bin, or delete something large, then press Look again.", free / 1_000_000)),
            _ => add(true, "There is enough room.".into()),
        }
        if self.open {
            add(false, format!("Companion is open now, so it can’t be changed yet. Press Close Companion. If it asks about going back to {}, press “Yes, just for now” or “Yes, go back”. Setup carries on by itself.", platform::NORMAL_DESKTOP));
        }
        facts
    }

    fn is_wrong_account(&self) -> bool {
        let Computer { account, signed_in, .. } = &self.computer;
        !account.is_empty() && !signed_in.is_empty() && account.to_lowercase() != signed_in.to_lowercase()
    }

    fn shown(&self) -> Shown {
        let (who, whose) = if self.helper { ("they", "their") } else { ("you", "your") };
        let text = |words: &[&str]| words.iter().map(|words| (*words).to_owned()).collect::<Vec<_>>();
        match self.page {
            Page::Welcome => Shown {
                title: "Welcome to Companion".into(),
                words: text(&["This puts Companion on the computer, one short step at a time. It takes about two minutes. Nothing changes until you press Install.", "Who is Companion for?"]),
                tiles: vec![
                    (Icon::Home, "It is for me".into(), "I will use Companion on this computer".into(), None),
                    (Icon::People, "I am helping somebody".into(), "I am setting it up for a relative, a friend or someone I look after".into(), None),
                ],
                other: Some("Close Setup"),
                ..Shown::default()
            },
            Page::Here => {
                let here = self.here();
                let change = match here {
                    Some(here) if here > own() => None,
                    Some(here) if here == own() => Some((Icon::Settings, "Mend it".to_owned(), "Puts the program in again. Everything saved stays".to_owned(), None)),
                    _ => Some((Icon::Star, "Change to this newer version".to_owned(), format!("From {} to {}. Everything saved stays", self.computer.installed.as_deref().unwrap_or("an old one"), own()), None)),
                };
                let newer = here.is_some_and(|here| here > own());
                let mut tiles = vec![(Icon::Home, "Open Companion".to_owned(), "Leave it as it is".to_owned(), None)];
                tiles.extend(change);
                tiles.push((Icon::Power, "Take Companion off".to_owned(), "Letters, photographs and records stay on the computer".to_owned(), None));
                Shown {
                    title: "Companion is already here".into(),
                    words: text(&[if newer { "The Companion on this computer is newer than this Setup, so there is nothing to change." } else { "What would you like to do?" }]),
                    tiles,
                    other: Some("Close Setup"),
                    ..Shown::default()
                }
            }
            Page::Check => {
                let facts = self.facts();
                let fine = facts.iter().all(|fact| fact.fine);
                Shown {
                    title: "A quick look at this computer".into(),
                    words: text(&[if fine { "Everything is ready. Press Next." } else { "Something has to be put right first." }]),
                    main: Some(match (fine, self.open && facts.iter().filter(|fact| !fact.fine).count() == 1) {
                        (true, _) => (Icon::Tick, "Next"),
                        (false, true) => (Icon::Power, "Close Companion"),
                        (false, false) if self.is_wrong_account() => (Icon::Power, "Close Setup"),
                        (false, false) => (Icon::Eye, "Look again"),
                    }),
                    facts,
                    back: true,
                    ..Shown::default()
                }
            }
            Page::Helping => Shown {
                title: format!("What is hard for {}?", if self.helper { "them" } else { "you" }),
                words: text(&["Press everything that is hard, and press again to take it back. If nothing is, just press Next. All of it can be changed later, in Settings."]),
                tiles: Need::ALL.map(|need| (picture(need), need.name().into(), need.description().into(), Some(self.settings.hard.is(need)))).into(),
                main: Some((Icon::Tick, "Next")),
                back: true,
                ..Shown::default()
            },
            Page::Opening => {
                let mut tiles = vec![
                    (Icon::Power, "With the computer".to_owned(), format!("Best for most people. Companion is there as soon as {who} sign in. {} is one button away", capital(platform::NORMAL_DESKTOP)), Some(self.opens == Opens::WithComputer)),
                    (Icon::Desktop, "Only when I open it".to_owned(), format!("Windows starts as it always has. Companion waits on the desktop until {who} double-click it"), Some(self.opens == Opens::ByHand)),
                ];
                if self.helper {
                    tiles[1].1 = "Only when they open it".into();
                    if platform::CAN_REPLACE_DESKTOP || cfg!(test) {
                        tiles.push((Icon::Lock, "Instead of Windows".into(), "Only for somebody who gets lost in Windows. The normal desktop and its taskbar do not load at all, until Normal Windows is pressed".into(), Some(self.opens == Opens::Instead)));
                    }
                }
                Shown {
                    title: "How should Companion open?".into(),
                    words: match self.opens {
                        Opens::Instead => text(&[platform::BEFORE_INSTEAD, "This can be changed later, in Settings, under Starting up."]),
                        _ => text(&["This can be changed later, in Settings, under Starting up."]),
                    },
                    tiles,
                    main: Some((Icon::Tick, "Next")),
                    back: true,
                    ..Shown::default()
                }
            }
            Page::Ready => {
                let mut facts = vec![if self.keep_choices { "The new program takes the place of the old one.".to_owned() } else { format!("Companion goes in {whose} own programs. No administrator’s password is needed.") }];
                if self.keep_choices {
                    facts.push("How it looks and how it opens stay as they are.".into());
                } else {
                    facts.push("“Companion Desktop” is added to the desktop and to the Start menu.".into());
                    facts.push(match self.opens {
                        Opens::WithComputer => format!("It opens by itself each time {who} sign in."),
                        Opens::ByHand => format!("It opens when {who} double-click it, and at no other time."),
                        Opens::Instead => "It opens instead of the normal Windows desktop.".into(),
                    });
                }
                facts.push("New versions come by themselves, and one that does not work is put back.".into());
                facts.push("Letters, photographs, emails and everything else on the computer are left alone.".into());
                Shown {
                    title: "Ready to install".into(),
                    words: text(&["This is what will happen when you press Install."]),
                    facts: facts.into_iter().map(|words| Fact::new(true, words)).collect(),
                    main: Some((Icon::Tick, "Install")),
                    back: true,
                    ..Shown::default()
                }
            }
            Page::Working => Shown { title: "Putting Companion on the computer".into(), words: text(&["This takes less than a minute. Please leave the computer on."]), ..Shown::default() },
            Page::Done => {
                let mut facts = Vec::new();
                if self.keep_choices {
                    facts.push(format!("This is now version {}. Everything saved is still there.", own()));
                } else if self.settings.setup_done {
                    facts.push("Everything saved before is still there.".into());
                } else {
                    facts.push(match self.helper {
                        false => "The first time it opens, it asks what to call you, and a few more easy questions.".into(),
                        true => "The first time it opens, it asks their name and a few more easy questions. It is best to answer those together.".to_owned(),
                    });
                }
                facts.push(match self.opens {
                    Opens::Instead if !self.keep_choices => "Restart the computer to see it start instead of Windows.".into(),
                    _ => format!("The {} button, always on the left, goes back to {}.", platform::LEAVE_BUTTON, platform::NORMAL_DESKTOP),
                });
                facts.push("To take it off again, open Setup again, or look in Windows Settings under Installed apps.".into());
                Shown {
                    title: "Companion is ready".into(),
                    words: text(&["Setup has finished."]),
                    facts: facts.into_iter().map(|words| Fact::new(true, words)).collect(),
                    main: Some((Icon::Home, "Open Companion now")),
                    other: Some("Not now"),
                    ..Shown::default()
                }
            }
            Page::Trouble => Shown {
                title: "That did not work".into(),
                words: vec![self.trouble.clone(), "Nothing has been lost. You can go back and try again.".into()],
                main: Some((Icon::Back, "Go back")),
                other: Some("Close Setup"),
                ..Shown::default()
            },
            Page::Remove => {
                let mut facts = vec![
                    Fact::new(true, "Companion, and its signs on the desktop and in the Start menu, are taken away."),
                    Fact::new(true, "Letters, photographs, money records and settings stay on the computer. If Companion is put back, they are there again."),
                    Fact::new(true, "Windows starts as it did before Companion."),
                ];
                if self.open {
                    facts.push(Fact::new(false, "Companion is open now. Press Close Companion first. If it asks, press “Yes, just for now” or “Yes, go back”."));
                }
                Shown {
                    title: "Take Companion off this computer?".into(),
                    facts,
                    main: Some(if self.open { (Icon::Power, "Close Companion") } else { (Icon::Power, "Take it off") }),
                    other: Some("Keep Companion"),
                    ..Shown::default()
                }
            }
            Page::Removing => Shown { title: "Taking Companion off".into(), words: text(&["This takes a few seconds."]), ..Shown::default() },
            Page::Removed => Shown {
                title: "Companion has been taken off".into(),
                words: text(&["Letters and records are still on this computer. To have Companion back, open Setup again."]),
                main: Some((Icon::Tick, "Finish")),
                ..Shown::default()
            },
        }
    }

    /// Reads the page aloud, when that is on.
    fn read_page(&self) {
        if !self.aloud {
            return;
        }
        let shown = self.shown();
        let mut all = vec![shown.title];
        all.extend(shown.words);
        all.extend(shown.facts.into_iter().map(|fact| fact.words));
        all.extend(shown.tiles.into_iter().map(|(_, title, about, on)| format!("{title}{}. {about}", if on == Some(true) { ", which is chosen now" } else { "" })));
        if let Some((_, main)) = shown.main {
            all.push(format!("The main button, at the bottom right, is {main}"));
        }
        // A full stop is a short rest.
        let ended = all.into_iter().map(|line| if line.ends_with(['.', '?']) { line } else { line + "." });
        self.hands.say(&ended.collect::<Vec<_>>().join(" "));
    }

    fn set_aloud(&mut self, on: bool) {
        self.aloud = on;
        if on { self.read_page() } else { self.hands.hush() }
    }

    fn choose(&mut self, index: usize, ctx: &Context) {
        match self.page {
            Page::Welcome => {
                self.helper = index == 1;
                self.go(Page::Check);
            }
            Page::Here => {
                let newer = self.here().is_some_and(|here| here > own());
                match (index, newer) {
                    (0, _) => self.open_companion(ctx),
                    (1, false) => {
                        self.keep_choices = true;
                        self.go(Page::Check);
                    }
                    _ => self.go(Page::Remove),
                }
            }
            Page::Helping => {
                // The same list as in Companion, and more than one can be hard.
                let need = Need::ALL[index];
                let on = !self.settings.hard.is(need);
                self.settings.set_need(need, on);
                if self.computer.strong_contrast {
                    self.settings.theme = Theme::Strong;
                }
                self.show_looks(ctx);
                if on {
                    self.say_chosen(need.name());
                } else if self.aloud {
                    self.hands.say(&format!("{} is not chosen now.", need.name()));
                }
            }
            Page::Opening => {
                self.opens = [Opens::WithComputer, Opens::ByHand, Opens::Instead][index];
                self.say_chosen(["With the computer", "Only when it is opened", "Instead of Windows"][index]);
            }
            _ => {}
        }
    }

    fn say_chosen(&self, what: &str) {
        if self.aloud {
            let first = if self.page == Page::Opening && self.opens == Opens::Instead { platform::BEFORE_INSTEAD } else { "" };
            self.hands.say(&format!("{what} is chosen. {first} Press Next to go on."));
        }
    }

    fn show_looks(&mut self, ctx: &Context) {
        self.look = Look::new(&self.settings);
        self.look.apply(ctx);
        install_fonts(ctx, self.settings.lettering, self.settings.theme);
        self.sign = sign(ctx, self.settings.theme);
    }

    /// The main button, whatever it says on this page.
    fn press_main(&mut self, ctx: &Context) {
        match self.page {
            Page::Check if self.facts().iter().all(|fact| fact.fine) => self.next_step(),
            Page::Check if self.is_wrong_account() => close(ctx),
            Page::Check | Page::Remove if self.open => self.hands.ask_to_close(),
            Page::Check => {
                self.computer = self.hands.computer();
                self.read_page();
            }
            Page::Helping | Page::Opening => self.next_step(),
            Page::Ready => self.install(ctx),
            Page::Done => self.open_companion(ctx),
            Page::Trouble => {
                self.computer = self.hands.computer();
                // The choice of how it opens may be what was refused.
                self.keep_choices &= self.computer.installed.is_some();
                self.go(if self.steps().contains(&Page::Opening) { Page::Opening } else { self.first() });
            }
            Page::Remove => self.remove(ctx),
            Page::Removed => close(ctx),
            _ => {}
        }
    }

    fn press_other(&mut self, ctx: &Context) {
        if self.page == Page::Remove && !self.only_removes {
            return self.go(self.first());
        }
        close(ctx);
    }

    fn next_step(&mut self) {
        if let Some(next) = self.step().and_then(|step| self.steps().get(step + 1)) {
            self.go(*next);
        }
    }

    fn step_back(&mut self) {
        match self.step() {
            Some(0) | None => {
                self.keep_choices = false;
                self.go(self.first());
            }
            Some(step) => self.go(self.steps()[step - 1]),
        }
    }

    fn open_companion(&mut self, ctx: &Context) {
        match self.hands.open() {
            Ok(()) => close(ctx),
            Err(why) => self.fail(why),
        }
    }

    fn fail(&mut self, why: String) {
        log::note("setup could not finish");
        self.trouble = why;
        self.go(Page::Trouble);
    }

    fn install(&mut self, ctx: &Context) {
        if !self.keep_choices {
            // Companion's own first questions start from what was chosen here.
            self.settings.start_mode = if self.opens == Opens::Instead { StartMode::InsteadOfWindows } else { StartMode::OverWindows };
            if self.store.save("settings", &self.settings).is_err() {
                return self.fail("I could not save what you chose. The disk may be full.".into());
            }
        }
        let (hands, opens, keep) = (self.hands.clone(), self.opens, self.keep_choices);
        self.work(ctx, Page::Working, move || {
            hands.install()?;
            if !hands.is_in_place() {
                return Err("Companion was copied, but something took it away again. An antivirus program may have done that. Look there for a message about Companion, then try again.".into());
            }
            if keep { Ok(()) } else { hands.start(opens != Opens::ByHand, opens == Opens::Instead) }
        });
    }

    fn remove(&mut self, ctx: &Context) {
        let hands = self.hands.clone();
        self.work(ctx, Page::Removing, move || hands.remove());
    }

    /// Does something slow without the window freezing.
    fn work(&mut self, ctx: &Context, page: Page, job: impl FnOnce() -> Result<()> + Send + 'static) {
        self.go(page);
        let (done, finished) = channel();
        self.work = Some(finished);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = done.send(job());
            ctx.request_repaint();
        });
    }

    fn background(&mut self, ctx: &Context) {
        if let Some(work) = &self.work {
            let ended = match work.try_recv() {
                Ok(ended) => Some(ended),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("Setup stopped before it had finished.".into())),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            };
            if let Some(ended) = ended {
                self.work = None;
                match ended {
                    Ok(()) => self.go(if self.page == Page::Removing { Page::Removed } else { Page::Done }),
                    Err(why) => self.fail(why),
                }
            } else if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if matches!(self.page, Page::Check | Page::Remove) {
            if self.looked.elapsed() > Duration::from_millis(700) {
                self.looked = Instant::now();
                let open = self.hands.is_open();
                if open != self.open {
                    self.open = open;
                    self.fresh = true;
                    self.read_page();
                }
            }
            ctx.request_repaint_after(Duration::from_millis(750));
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F8)) {
            self.set_aloud(true);
        }
    }

    /// Always in the same place on every page.
    fn top(&mut self, ui: &mut Ui) {
        let look = self.look;
        let tall = widgets::small_height(ui, &look);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), tall), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(tall);
            ui.add(egui::Image::new(&self.sign).fit_to_exact_size(egui::Vec2::splat(tall)).alt_text(""));
            ui.label(RichText::new(NAME).font(look.title(20.0)).color(look.on_rail));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let sizes = Settings::TEXT_SIZES;
                let at = sizes.iter().position(|size| size.1 >= self.settings.text_scale - 0.01).unwrap_or(sizes.len() - 1);
                if at + 1 < sizes.len() && widgets::small(ui, &look, "Bigger writing", look.navigation, look.on_dark).clicked() {
                    self.settings.text_scale = sizes[at + 1].1;
                    self.show_looks(ui.ctx());
                }
                if at > 0 && widgets::small(ui, &look, "Smaller writing", look.navigation, look.on_dark).clicked() {
                    self.settings.text_scale = sizes[at - 1].1;
                    self.show_looks(ui.ctx());
                }
                let label = if self.aloud { "Stop reading aloud" } else { "Read aloud" };
                if widgets::small_with(ui, &look, Some(Icon::Speaker), label, look.navigation, look.on_dark).clicked() {
                    self.set_aloud(!self.aloud);
                }
            });
        });
    }

    fn bottom(&mut self, ui: &mut Ui, shown: &Shown) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let tall = 56.0_f32.max(30.0 * look.scale + 26.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), tall), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(tall);
            if let Some(step) = self.step() {
                ui.label(RichText::new(format!("Step {} of {}", step + 1, self.steps().len())).font(look.bold(20.0)).color(look.on_dark));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut pressed = false;
                if let Some((icon, label)) = shown.main {
                    let style = if label == "Take it off" { Style::Danger } else { Style::Main };
                    // Each has its own place in the keyboard's order, so that Enter
                    // pressed twice never presses the next page's button as well.
                    let button = ui.push_id((self.page as u8, label), |ui| widgets::button(ui, &look, Some(icon), label, style)).inner;
                    // Enter goes on, except where that would take something away.
                    if std::mem::take(&mut self.fresh) && style == Style::Main {
                        button.request_focus();
                    }
                    pressed = button.clicked();
                }
                if let Some(label) = shown.other {
                    if widgets::button(ui, &look, None, label, Style::Outline).clicked() {
                        self.press_other(&ctx);
                    }
                }
                if shown.back && widgets::button(ui, &look, Some(Icon::Back), "Back", Style::Outline).clicked() {
                    self.step_back();
                }
                if pressed {
                    self.press_main(&ctx);
                }
            });
        });
    }

    fn middle(&mut self, ui: &mut Ui, shown: &Shown) {
        let look = self.look;
        let title = ui.label(RichText::new(&shown.title).font(look.title(34.0)).color(look.on_dark));
        ui.ctx().accesskit_node_builder(title.id, |node| {
            node.set_role(egui::accesskit::Role::Heading);
            node.set_label(shown.title.as_str());
            // A screen reader says it when the page changes.
            node.set_live(Live::Polite);
        });
        for words in &shown.words {
            widgets::words(ui, &look, words);
        }
        ui.add_space(6.0);
        if matches!(self.page, Page::Working | Page::Removing) {
            ui.add(egui::Spinner::new().size(64.0).color(look.accent_words));
        }
        if !shown.facts.is_empty() {
            widgets::panel(ui, &look, |ui| {
                for fact in &shown.facts {
                    ui.horizontal_top(|ui| {
                        let size = 26.0 * look.scale;
                        let (place, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
                        let (icon, colour) = if fact.fine && !fact.careful { (Icon::Tick, look.good) } else { (Icon::Shield, look.danger_words) };
                        icon.paint(ui.painter(), place, colour);
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            widgets::ink(ui, &look, &fact.words, 20.0, !fact.fine);
                        });
                    });
                }
            });
        }
        let tiles: Vec<_> = shown.tiles.iter().map(|(icon, title, about, on)| Tile { icon: Some(*icon), title, about, kind: on.map_or(Kind::Open, if self.page == Page::Helping { Kind::Switch } else { Kind::Choice }) }).collect();
        if !tiles.is_empty() {
            let across = if self.page == Page::Helping { 3 } else { 2 };
            if let Some(index) = layout::filled(ui, &look, 330.0, across, &tiles, 8.0, 150.0) {
                self.choose(index, &ui.ctx().clone());
            }
        }
    }
}

/// The logo as it shows up best on the band across the top, which is always dark.
fn sign(ctx: &Context, theme: Theme) -> egui::TextureHandle {
    let picture = logo_picture(if theme == Theme::Strong { LogoOn::Strong } else { LogoOn::Dark });
    ctx.load_texture("sign", picture, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)))
}

fn close(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Close);
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn picture(need: Need) -> Icon {
    match need {
        Need::Seeing => Icon::Eye,
        Need::Blind => Icon::Speaker,
        Need::Hearing => Icon::Microphone,
        Need::Memory => Icon::Calendar,
        Need::Hands => Icon::Mouse,
        Need::OneButton => Icon::Keyboard,
        Need::Speaking => Icon::People,
        Need::Reading => Icon::Document,
        Need::New => Icon::Help,
    }
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        layout::fit(&ctx, 1.0);
        self.background(&ctx);
        let look = self.look;
        let shown = self.shown();
        ui.painter().rect_filled(ctx.content_rect(), 0.0, look.background);
        Panel::top("setup name").show_separator_line(false).frame(Frame::new().fill(look.rail).inner_margin(Margin::symmetric(28, 10))).show(ui, |ui| self.top(ui));
        Panel::bottom("setup steps").show_separator_line(false).frame(Frame::new().fill(look.navigation).inner_margin(Margin::symmetric(28, 14))).show(ui, |ui| {
            self.bottom(ui, &shown);
        });
        CentralPanel::default().frame(Frame::new().inner_margin(Margin { left: 28, right: 12, top: 20, bottom: 8 })).show(ui, |ui| {
            ScrollArea::vertical().id_salt(self.page as u8).auto_shrink(false).show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 14.0).min(1180.0));
                self.middle(ui, &shown);
            });
        });
        if look.paper {
            self.finish.get_or_insert_with(|| Finish::new(&ctx)).apply(&ctx, &look);
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.hands.hush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use egui_kittest::{Harness, kittest::{NodeT, Queryable}};
    use std::sync::Mutex;

    #[derive(Default)]
    struct State {
        computer: Computer,
        open: bool,
        /// Something takes the program away as soon as it is there.
        vanishes: bool,
        refuses_start: bool,
        done: Vec<String>,
        said: Vec<String>,
    }

    #[derive(Default)]
    struct Pretend(Mutex<State>);

    impl Pretend {
        fn new(change: impl FnOnce(&mut State)) -> Arc<Self> {
            let mut state = State { computer: Computer { account: "Arthur".into(), signed_in: "arthur".into(), new_enough: true, free: Some(90_000_000_000), ..Computer::default() }, ..State::default() };
            change(&mut state);
            Arc::new(Self(Mutex::new(state)))
        }
        fn done(&self) -> Vec<String> {
            self.0.lock().unwrap().done.clone()
        }
        fn note(&self, what: String) {
            self.0.lock().unwrap().done.push(what);
        }
    }

    impl Hands for Pretend {
        fn computer(&self) -> Computer {
            self.0.lock().unwrap().computer.clone()
        }
        fn is_open(&self) -> bool {
            self.0.lock().unwrap().open
        }
        fn ask_to_close(&self) {
            self.0.lock().unwrap().open = false;
        }
        fn install(&self) -> Result<()> {
            self.note("install".into());
            Ok(())
        }
        fn is_in_place(&self) -> bool {
            !self.0.lock().unwrap().vanishes
        }
        fn start(&self, with_computer: bool, instead: bool) -> Result<()> {
            if self.0.lock().unwrap().refuses_start {
                return Err("This computer can’t do that.".into());
            }
            self.note(format!("start {with_computer} {instead}"));
            Ok(())
        }
        fn open(&self) -> Result<()> {
            self.note("open".into());
            Ok(())
        }
        fn remove(&self) -> Result<()> {
            self.note("remove".into());
            Ok(())
        }
        fn say(&self, words: &str) {
            self.0.lock().unwrap().said.push(words.into());
        }
        fn hush(&self) {}
    }

    struct Trial {
        harness: Harness<'static, Setup>,
        hands: Arc<Pretend>,
        dir: tempfile::TempDir,
    }

    impl Trial {
        fn open(hands: Arc<Pretend>, dir: tempfile::TempDir, size: [f32; 2], remove: bool) -> Self {
            let (given, data) = (hands.clone(), dir.path().to_owned());
            let harness = Harness::builder().with_size(size).with_max_steps(8).build_eframe(move |cc| Setup::new(&cc.egui_ctx, given, &data, remove));
            let mut trial = Self { harness, hands, dir };
            trial.settle();
            trial
        }

        fn new(change: impl FnOnce(&mut State)) -> Self {
            Self::open(Pretend::new(change), tempfile::tempdir().unwrap(), [1280.0, 760.0], false)
        }

        fn settle(&mut self) {
            for _ in 0..100 {
                self.harness.run_steps(2);
                if self.harness.state().work.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            self.harness.run_steps(3);
        }

        fn press(&mut self, role: Role, label: &str) {
            let names: Vec<String> = self.harness.get_all_by_role(role).filter_map(|node| node.accesskit_node().label()).filter(|name| name.starts_with(label)).collect();
            assert_eq!(names.len(), 1, "{label} on {:?}: {names:?}", self.page());
            let whole = names[0].clone();
            self.harness.get_by_role_and_label(role, &whole).scroll_to_me();
            self.harness.run_steps(3);
            self.harness.get_by_role_and_label(role, &whole).click();
            self.settle();
        }

        fn button(&mut self, label: &str) {
            self.press(Role::Button, label);
        }

        fn page(&self) -> Page {
            self.harness.state().page
        }

        fn settings(&self) -> Settings {
            Store::new(self.dir.path()).load("settings").0
        }

        /// For looking at, when SHOTS names a folder.
        fn picture(&mut self, name: &str) {
            if let Ok(folder) = std::env::var("SHOTS") {
                self.harness.run_steps(2);
                self.harness.render().unwrap().save(Path::new(&folder).join(format!("{name}.png"))).unwrap();
            }
        }
    }

    #[test]
    fn it_opens_as_setup_by_its_name_alone() {
        for name in ["Companion-Setup.exe", "Companion Setup.exe", "companion.setup (2).exe", "Companion-Setup-1.1.0.exe"] {
            assert!(is_named_so(Path::new(name)), "{name}");
        }
        // The installed one, the one before it, and new versions that are being tried.
        for name in ["CompanionDesktop.exe", "CompanionDesktop.previous.exe", "CompanionDesktop-1.1.0.exe", "CompanionDesktop (1).exe"] {
            assert!(!is_named_so(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn somebody_can_put_it_on_their_own_computer() {
        let mut t = Trial::new(|_| ());
        t.picture("1-welcome");
        t.button("It is for me");
        t.picture("2-check");
        assert!(t.hands.done().is_empty() && !t.dir.path().join("settings.json").exists(), "nothing changes before Install");
        t.button("Next");
        t.picture("3-helping");
        t.press(Role::CheckBox, Need::Hands.name());
        t.press(Role::CheckBox, Need::Hearing.name());
        t.press(Role::CheckBox, Need::Reading.name());
        t.press(Role::CheckBox, Need::Reading.name());
        t.picture("3-helping-chosen");
        t.button("Next");
        t.picture("4-opening");
        assert!(t.harness.query_by_role_and_label(Role::RadioButton, "Instead of Windows").is_none(), "only a helper is offered that");
        t.button("Next");
        t.picture("5-ready");
        assert!(t.hands.done().is_empty());
        t.button("Install");
        t.picture("6-done");
        assert_eq!((t.page(), t.hands.done()), (Page::Done, vec!["install".to_owned(), "start true false".into()]));
        let kept = t.settings();
        assert!(Need::ALL.into_iter().all(|need| kept.hard.is(need) == [Need::Hands, Need::Hearing].contains(&need)) && kept.needs.flash && !kept.setup_done && kept.start_mode == StartMode::OverWindows);
        t.button("Open Companion now");
        assert_eq!(t.hands.done()[2], "open");
        let commands = &t.harness.output().viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&ViewportCommand::Close) || commands.is_empty());
    }

    #[test]
    fn a_helper_can_choose_it_instead_of_windows_and_a_refusal_leads_back() {
        let mut t = Trial::new(|state| state.refuses_start = true);
        t.button("I am helping somebody");
        t.button("Next");
        t.button("Next");
        assert!(t.harness.query_by_label_contains(platform::BEFORE_INSTEAD).is_none());
        t.press(Role::RadioButton, "Instead of Windows");
        t.picture("helper-opening");
        assert!(t.harness.query_by_label_contains(platform::BEFORE_INSTEAD).is_some());
        t.button("Next");
        t.button("Install");
        t.picture("trouble");
        assert_eq!(t.page(), Page::Trouble);
        t.hands.0.lock().unwrap().refuses_start = false;
        t.button("Go back");
        assert_eq!(t.page(), Page::Opening);
        t.press(Role::RadioButton, "Only when they open it");
        t.button("Next");
        t.button("Install");
        t.picture("helper-done");
        assert_eq!(t.hands.done().last().unwrap(), "start false false");
        assert_eq!(t.settings().start_mode, StartMode::OverWindows);
    }

    #[test]
    fn it_stops_before_it_can_go_wrong() {
        let mut t = Trial::new(|state| state.computer.account = "Admin".into());
        t.button("It is for me");
        t.picture("wrong-account");
        assert!(t.harness.query_by_role_and_label(Role::Button, "Next").is_none());

        let mut t = Trial::new(|state| state.computer.free = Some(300_000_000));
        t.button("It is for me");
        assert!(t.harness.query_by_role_and_label(Role::Button, "Next").is_none());
        t.hands.0.lock().unwrap().computer.free = Some(3_000_000_000);
        t.button("Look again");
        t.button("Next");
        assert_eq!(t.page(), Page::Helping);

        let mut t = Trial::new(|state| state.vanishes = true);
        for _ in 0..4 {
            let name = if t.page() == Page::Welcome { "It is for me" } else { "Next" };
            t.button(name);
        }
        t.button("Install");
        assert_eq!((t.page(), t.hands.done()), (Page::Trouble, vec!["install".to_owned()]));
    }

    #[test]
    fn a_newer_one_takes_the_place_of_an_older_one_and_keeps_every_choice() {
        let dir = tempfile::tempdir().unwrap();
        let mine = Settings { setup_done: true, name: "Arthur".into(), start_mode: StartMode::InsteadOfWindows, theme: Theme::Evening, ..Settings::default() };
        Store::new(dir.path()).save("settings", &mine).unwrap();
        let before = std::fs::read(dir.path().join("settings.json")).unwrap();
        let hands = Pretend::new(|state| (state.computer.installed, state.open) = (Some("0.5.0".into()), true));
        let mut t = Trial::open(hands, dir, [1280.0, 760.0], false);
        t.picture("already-here");
        t.button("Change to this newer version");
        t.picture("still-open");
        t.button("Close Companion");
        std::thread::sleep(Duration::from_millis(750));
        t.settle();
        t.button("Next");
        t.button("Install");
        assert_eq!((t.page(), t.hands.done()), (Page::Done, vec!["install".to_owned()]));
        assert_eq!(std::fs::read(t.dir.path().join("settings.json")).unwrap(), before);
    }

    #[test]
    fn an_older_one_never_takes_the_place_of_a_newer_one() {
        let mut t = Trial::new(|state| state.computer.installed = Some("99.0.0".into()));
        assert!(t.harness.query_by_label_contains("Change to").is_none() && t.harness.query_by_label_contains("Mend").is_none());
        t.button("Take Companion off");
        assert_eq!(t.page(), Page::Remove);
        t.button("Keep Companion");
        assert_eq!(t.page(), Page::Here);
    }

    #[test]
    fn windows_settings_can_take_it_off() {
        let hands = Pretend::new(|state| (state.computer.installed, state.open) = (Some(own().to_string()), true));
        let mut t = Trial::open(hands, tempfile::tempdir().unwrap(), [1280.0, 760.0], true);
        assert!(t.harness.query_by_role_and_label(Role::Button, "Take it off").is_none());
        t.harness.key_press(Key::Enter);
        t.settle();
        std::thread::sleep(Duration::from_millis(750));
        t.settle();
        t.picture("remove");
        t.harness.key_press(Key::Enter);
        t.settle();
        assert_eq!(t.page(), Page::Remove, "Enter alone takes nothing away");
        t.button("Take it off");
        t.picture("removed");
        assert_eq!((t.page(), t.hands.done()), (Page::Removed, vec!["remove".to_owned()]));
    }

    #[test]
    fn it_reads_itself_aloud_unless_a_screen_reader_does() {
        let mut t = Trial::new(|_| ());
        t.button("I am helping somebody");
        let said = t.hands.0.lock().unwrap().said.clone();
        assert!(said[0].starts_with("Welcome to Companion.") && said[1].contains("Arthur") && said[1].contains("Next"), "{said:?}");
        t.button("Stop reading aloud");
        t.button("Next");
        assert_eq!(t.hands.0.lock().unwrap().said.len(), said.len());

        let mut t = Trial::new(|state| state.computer.screen_reader = true);
        t.button("It is for me");
        assert!(t.hands.0.lock().unwrap().said.is_empty());
    }

    /// The keyboard alone is enough, and the buttons are always on the screen.
    #[test]
    fn it_works_on_a_small_screen_with_the_largest_writing_and_no_mouse() {
        let hands = Pretend::new(|state| state.computer.strong_contrast = true);
        let mut t = Trial::open(hands, tempfile::tempdir().unwrap(), [1024.0, 560.0], false);
        for _ in 0..3 {
            t.button("Bigger writing");
        }
        t.picture("small-welcome");
        t.button("I am helping somebody");
        for page in [Page::Check, Page::Helping, Page::Opening, Page::Ready] {
            assert_eq!(t.page(), page);
            t.picture(&format!("small-{page:?}"));
            let main = if page == Page::Ready { "Install" } else { "Next" };
            let place = t.harness.get_by_role_and_label(Role::Button, main).rect();
            let screen = t.harness.ctx.content_rect();
            assert!(screen.contains_rect(place), "{page:?} {place:?} on {screen:?}");
            t.harness.key_press(Key::Enter);
            t.settle();
        }
        assert_eq!(t.page(), Page::Done);
        t.picture("small-done");
        assert_eq!(t.settings().theme, Theme::Strong);
    }
}
