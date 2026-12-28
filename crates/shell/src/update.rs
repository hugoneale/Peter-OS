//! New versions, as the user sees them. The changing over is done by `keeper`,
//! once this screen has closed.

use crate::app::{App, Dialog};
use crate::widgets::{self, Icon, Style};
use crate::layout::{self, Kind, Tile};
use companion_core::log;
use companion_platform as platform;
use companion_update::{Folder, State, Version, fetch, own, trial};
use eframe::egui::{Context, ProgressBar, Ui};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

/// Nothing has been pressed or moved for this long, so nobody will be interrupted.
const QUIET: Duration = Duration::from_secs(20 * 60);

static LEAVING: AtomicBool = AtomicBool::new(false);

/// Whether the screen is closing so that another version can open.
pub fn is_leaving() -> bool {
    LEAVING.load(Ordering::Relaxed)
}

/// This version runs from the folder of new versions until it is in place. The watcher
/// that puts it there is the version before, so if that goes wrong, only this one can
/// mend it. Without it, nothing would open the next time the computer starts.
pub fn watch_the_place(data: &std::path::Path) {
    const EVERY: Duration = Duration::from_secs(10);
    let folder = Folder::new(data);
    if !platform::CAN_UPDATE || !std::env::current_exe().is_ok_and(|exe| exe.parent().zip(folder.path.canonicalize().ok()).is_some_and(|(here, there)| here.canonicalize().is_ok_and(|here| here == there))) {
        return;
    }
    std::thread::spawn(move || {
        let mut missing = 0;
        loop {
            std::thread::sleep(EVERY);
            let gone = platform::installed_place().filter(|place| !place.exists());
            missing = if gone.is_some() { missing + 1 } else { 0 };
            // The watcher may be in the middle of it, or trying again.
            let Some(place) = gone.filter(|_| missing > 3) else { continue };
            match companion_update::place::mend(&place) {
                Ok(true) => log::note(MENDED),
                Ok(false) => {}
                Err(error) => log::fault("putting Companion back where it is installed", &error),
            }
        }
    });
}

/// `scripts/try-real-update.py` looks for these words.
const MENDED: &str = "Companion was missing from where it is installed, so the version before was put back there";

struct Looking {
    /// In thousandths.
    arrived: Arc<AtomicU32>,
    result: Receiver<Result<fetch::Found, String>>,
}

pub struct Updates {
    folder: Folder,
    /// Whether this computer can change versions by itself.
    pub possible: bool,
    pub state: State,
    read_at: Option<Instant>,
    looking: Option<Looking>,
    /// What came of looking, or what went wrong.
    said: Option<String>,
    /// This version is being tried, and has to show that it works.
    pub trial: bool,
    started: Instant,
    pictures: u32,
    touched: Instant,
}

impl Updates {
    pub fn new(data: &std::path::Path) -> Self {
        let folder = Folder::new(data);
        let state = folder.state();
        Self { folder, possible: platform::CAN_UPDATE && platform::installed().is_some(), state, read_at: None, looking: None, said: None, trial: false, started: Instant::now(), pictures: 0, touched: Instant::now() }
    }

    fn change(&mut self, change: impl FnOnce(&mut State)) -> bool {
        let done = self.folder.change(change).is_ok();
        self.state = self.folder.state();
        done
    }

    pub fn ready(&self) -> Option<Version> {
        self.state.ready.as_ref().map(|ready| ready.version).filter(|_| self.possible && !self.trial)
    }
}

/// What has happened since the user was last told.
fn told(state: &State) -> String {
    match (state.updated, state.refused.last()) {
        (Some(_), _) if state.now.as_ref().is_some_and(|now| now.version == own()) => {
            let news = if state.news.is_empty() { String::new() } else { format!(" {}", state.news) };
            format!("Companion has a new version, {}.{news} All your things are as you left them.", own())
        }
        (_, Some(refused)) => format!("I tried a new version, {}, and went back to the one before. {} Nothing of yours has been lost.", refused.version, refused.why),
        _ => String::new(),
    }
}

impl App {
    pub fn update_work(&mut self, ctx: &Context) {
        let updates = &mut self.updates;
        updates.pictures += 1;
        if ctx.input(|i| !i.events.is_empty()) {
            updates.touched = Instant::now();
        }
        if updates.trial && updates.pictures > 5 && updates.started.elapsed() > trial::LONG_ENOUGH && trial::say_working(&updates.folder).is_ok() {
            updates.trial = false;
        }
        if let Some(result) = updates.looking.as_ref().and_then(|looking| looking.result.try_recv().ok()) {
            updates.looking = None;
            updates.state = updates.folder.state();
            let said = match result {
                Ok(fetch::Found::Newest) => "You have the newest version.".to_owned(),
                Ok(fetch::Found::Ready(version)) => format!("Version {version} is here. Press Change to it now. It takes about a minute."),
                Ok(fetch::Found::Refused(version)) => format!("The newest version is {version}, but it did not suit this computer, so I am waiting for the next one."),
                Err(why) => why,
            };
            updates.said = Some(said.clone());
            self.say(said);
        }
        let updates = &mut self.updates;
        if updates.trial || updates.read_at.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
            return;
        }
        updates.read_at = Some(Instant::now());
        // Companion installs itself a moment after it is set up.
        updates.possible = updates.possible || platform::CAN_UPDATE && platform::installed().is_some();
        if !updates.possible {
            return;
        }
        updates.state = updates.folder.state();
        if updates.state.untold {
            let words = told(&updates.state);
            if updates.change(|state| state.untold = false) && !words.is_empty() {
                self.say(words);
            }
        }
        if self.updates.ready().is_some() && self.updates.touched.elapsed() > QUIET && self.is_quiet() {
            self.change_version(ctx);
        }
    }

    pub fn change_version(&mut self, ctx: &Context) {
        // Anything that could not be saved keeps Companion open.
        if self.stays_for_work(ctx) || self.holds_letter(ctx) {
            return;
        }
        LEAVING.store(true, Ordering::Relaxed);
        self.leave(ctx);
    }

    pub fn go_back_a_version(&mut self, ctx: &Context) {
        if self.updates.change(|state| state.go_back = true) {
            self.change_version(ctx);
        } else {
            self.say("I could not do that. The disk may be full.");
        }
    }

    fn look_for_version(&mut self, ctx: &Context) {
        let (send, result) = std::sync::mpsc::channel();
        let arrived = Arc::new(AtomicU32::new(0));
        let (folder, counter, ctx) = (self.updates.folder.clone(), arrived.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = fetch::look(&folder, &fetch::PUBLISHED, &|part| {
                counter.store((part * 1000.0) as u32, Ordering::Relaxed);
                ctx.request_repaint();
            });
            let _ = send.send(found);
            ctx.request_repaint();
        });
        self.updates.looking = Some(Looking { arrived, result });
        self.updates.said = None;
        self.say("I am looking for a new version.");
    }

    pub fn updates_section(&mut self, ui: &mut Ui) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let (mut now, mut search) = (false, false);
        let updates = &self.updates;
        let ready = updates.ready();
        widgets::panel(ui, &look, |ui| {
            widgets::ink(ui, &look, &format!("This is Companion {}", own()), 26.0, true);
            if !updates.possible {
                let why = if platform::CAN_UPDATE { "New versions come by themselves once Companion is set up. Please close it and open it again." } else { "On this computer, new versions come as a package. Ask whoever helps you." };
                return widgets::ink(ui, &look, why, 20.0, false);
            }
            if let Some(looking) = &updates.looking {
                let part = looking.arrived.load(Ordering::Relaxed) as f32 / 1000.0;
                widgets::ink(ui, &look, &if part > 0.0 { format!("A new version is coming. {:.0}% has arrived", part * 100.0) } else { "Looking for a new version…".to_owned() }, 20.0, true);
                ui.add(ProgressBar::new(part).desired_height(22.0).fill(look.accent));
                return;
            }
            if let Some(version) = ready {
                widgets::ink(ui, &look, &format!("Version {version} is ready. Companion closes and opens again, which takes about a minute. If anything goes wrong, this version comes back by itself."), 20.0, false);
                now = widgets::button(ui, &look, Some(Icon::Tick), "Change to it now", Style::Main).clicked();
                return;
            }
            let last = updates.state.checked.map(|at| at.format("I last looked on %-d %B at %-I:%M %p.").to_string());
            for line in updates.said.iter().chain(&last) {
                widgets::ink(ui, &look, line, 20.0, false);
            }
            search = widgets::button(ui, &look, Some(Icon::Globe), "Look for a new version", Style::Main).clicked();
        });
        if now {
            return self.change_version(&ctx);
        }
        if search {
            self.look_for_version(&ctx);
        }
        if !self.updates.possible {
            return;
        }
        if let Some(refused) = self.updates.state.refused.last().cloned() {
            widgets::panel(ui, &look, |ui| {
                widgets::ink(ui, &look, "For whoever helps you", 22.0, true);
                widgets::ink(ui, &look, &format!("Version {} was tried on {}. {}", refused.version, refused.at.format("%-d %B at %-I:%M %p"), refused.why), 20.0, false);
            });
        }
        let on = !self.updates.state.off;
        let back = self.updates.state.can_go_back().map(|version| format!("Go back to version {version}"));
        let mut tiles = vec![Tile { icon: Some(Icon::Tick), title: "Get new versions by itself", about: "They are put in when the computer starts, or when nobody has used it for a while", kind: Kind::Switch(on) }];
        if let Some(back) = &back {
            tiles.push(Tile { icon: Some(Icon::Back), title: back, about: "If something has stopped working since the last change", kind: Kind::Open });
        }
        match layout::tiles(ui, &look, 400.0, 2, &tiles) {
            Some(0) => {
                self.updates.change(|state| {
                    state.off = on;
                    if on {
                        state.ready = None;
                    }
                });
                self.say(if on { "New versions will not come by themselves. You can still look for one here." } else { "New versions will come by themselves from now on." });
            }
            Some(_) => self.ask_first(Dialog::GoBackAVersion),
            None => {}
        }
    }
}

#[cfg(test)]
impl Updates {
    /// As if this computer had a copy that could be changed.
    pub fn pretend(&mut self, state: State) {
        self.possible = true;
        self.change(|kept| *kept = state);
    }

    pub fn pretend_left_alone(&mut self) {
        self.touched = Instant::now().checked_sub(QUIET * 2).unwrap();
        self.read_at = None;
    }

    pub fn kept(&self) -> State {
        self.folder.state()
    }
}
