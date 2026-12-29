//! The process that watches. It opens the screen and opens it again after a
//! fault. It also tries new versions, and goes back to the one before if they
//! fail, which is why the old version stays in charge until the new one works.

use crate::{report, show_windows};
use companion_core::{
    log,
    supervise::{EXIT_TO_WINDOWS, Graphics, Next, Supervisor},
};
use companion_platform as platform;
use companion_update::{
    EXIT_TO_UPDATE, Folder, Notice, Version, fetch, own, place,
    state::own_copy,
    trial::{self, MOST_TRIES, Outcome, PutBy},
};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// After the computer is switched on, once everything else has started.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const BETWEEN_LOOKS: Duration = Duration::from_secs(30 * 60);
/// While Companion cannot open at all, and is waiting to be mended.
const WHILE_BROKEN: Duration = Duration::from_secs(10 * 60);

/// How long Shift still brings the normal desktop once Companion is opening, and
/// how long it has to be held, so that a capital letter doesn't do it.
const SHIFT_COUNTS: Duration = Duration::from_secs(40);
const SHIFT_HELD: Duration = Duration::from_secs(2);

/// A helper has asked for the normal desktop with the keyboard.
static HELPER: AtomicBool = AtomicBool::new(false);

struct Keeper {
    in_window: bool,
    supervisor: Supervisor,
    /// The copy to open.
    program: PathBuf,
    folder: Folder,
}

/// `guarded` is whether this is in place of the normal desktop. Then anything but
/// success makes the guard open Companion again, or the desktop.
pub fn watch(in_window: bool, guarded: bool) -> ExitCode {
    // Safe mode is for mending the computer, so the normal desktop is wanted.
    if platform::rescue_key_held() || platform::is_safe_mode() {
        return show_windows();
    }
    if hand_over(in_window) {
        return ExitCode::SUCCESS;
    }
    if !platform::only_copy_running() {
        // A newer download was opened while the older copy is still open.
        let older = platform::installed_version().and_then(|version| Version::read(&version)).is_some_and(|version| version < own());
        if older && !platform::is_installed_copy() {
            platform::show_message(
                "Companion Desktop",
                &format!("This is a newer Companion, but the older one is still open.\n\nPress OK. Then press {} in Companion, and open this one again. Everything you have saved stays.", platform::LEAVE_BUTTON),
            );
        }
        platform::bring_to_front();
        return ExitCode::SUCCESS;
    }
    log::start(&report::folder(), "start");
    platform::mend_start();
    if guarded {
        log::note("opened in place of the normal desktop");
        // The watcher before this one stopped, and its screen is still there.
        platform::close_screen();
        std::thread::spawn(look_for_shift);
    }
    platform::listen_for_helper(|| {
        log::note("a helper asked for the normal desktop");
        leave_for_helper();
    });
    let program = std::env::current_exe().unwrap_or_else(|_| "CompanionDesktop.exe".into());
    let mut keeper = Keeper { in_window, supervisor: Supervisor::default(), program, folder: Folder::new(&platform::data_dir()) };
    if platform::CAN_UPDATE {
        keeper.settle();
    }
    keeper.keep()
}

/// Windows may forget that a key is held when the sign-in screen goes, and only
/// hear of it again a little later, when Companion is already opening.
fn look_for_shift() {
    let (start, mut since) = (Instant::now(), None);
    while start.elapsed() < SHIFT_COUNTS {
        if !platform::rescue_key_held() {
            since = None;
        } else if since.get_or_insert_with(Instant::now).elapsed() >= SHIFT_HELD {
            log::note("Shift was held, so the normal desktop is shown");
            return leave_for_helper();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn leave_for_helper() {
    HELPER.store(true, Ordering::Relaxed);
    // The screen may still be opening, with no window yet to close.
    for _ in 0..30 {
        platform::close_screen();
        std::thread::sleep(Duration::from_secs(1));
        if !HELPER.load(Ordering::Relaxed) {
            return;
        }
    }
}

/// Whether there is a place to put new versions. The first time Companion is
/// used, that is only so once it has been set up.
fn can_change() -> bool {
    platform::CAN_UPDATE && platform::installed().is_some()
}

/// An old download was opened, but this computer has a newer copy than that.
fn hand_over(in_window: bool) -> bool {
    let newer = platform::installed_version().and_then(|version| Version::read(&version)).is_some_and(|version| version > own());
    let Some(installed) = platform::installed().filter(|_| newer && !platform::is_installed_copy()) else { return false };
    let mut command = Command::new(installed);
    if in_window {
        command.arg("--window");
    }
    command.spawn().is_ok()
}

impl Keeper {
    fn settle(&mut self) {
        // The power went off while a new version was being tried.
        if let Some(copy) = self.folder.state().trying {
            log::note("the computer went off while a new version was being tried, so the records go back to how they were");
            if let Err(error) = PutBy::again(&self.folder, &copy).and_then(|by| by.restore()) {
                log::fault("putting the records back after a trial", &error);
            }
        }
        let _ = self.folder.change(|state| {
            state.trying = None;
            state.settle();
        });
        self.folder.tidy();
        if let Some(installed) = platform::installed() {
            place::tidy(&installed);
        }
        let folder = self.folder.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FIRST_LOOK);
            loop {
                if !folder.state().off && can_change() {
                    look(&folder);
                }
                std::thread::sleep(BETWEEN_LOOKS);
            }
        });
    }

    fn screen(&self, program: &Path, trial: bool) -> std::io::Result<Child> {
        let mut command = Command::new(program);
        command.arg("--screen").env(log::FOLDER, report::folder());
        if self.supervisor.graphics() == Graphics::Alternative {
            command.arg("--alternative-graphics");
        }
        if self.in_window {
            command.arg("--window");
        }
        if trial {
            command.arg("--trial");
        }
        platform::prepare_screen(&mut command);
        command.spawn()
    }

    fn keep(&mut self) -> ExitCode {
        loop {
            let started = Instant::now();
            let code = match self.try_new() {
                Some(Outcome::Works(mut child, _)) => child.wait().ok().and_then(|status| status.code()),
                Some(Outcome::Closed(code)) => code,
                // The version that was here before opens straight away.
                Some(Outcome::Failed(_)) => continue,
                None => self.screen(&self.program, false).and_then(|mut child| child.wait()).ok().and_then(|status| status.code()),
            };
            if HELPER.swap(false, Ordering::Relaxed) {
                return show_windows();
            }
            if code == Some(EXIT_TO_UPDATE) {
                if self.folder.state().go_back {
                    self.go_back("You asked to go back.");
                }
                continue;
            }
            if code != Some(EXIT_TO_WINDOWS) {
                // Signing out also ends the screen. Without this check that would
                // look like a fault, and stop Companion starting next time.
                std::thread::sleep(Duration::from_secs(1));
                if !platform::desktop_is_running() {
                    return ExitCode::SUCCESS;
                }
            }
            match self.supervisor.closed(code, started.elapsed(), Instant::now()) {
                Next::ShowWindows => return show_windows(),
                Next::TryAgain(_) => log::fault("the screen closed by itself, so it is started again", &code),
                Next::GiveUp => {
                    log::fault("the screen kept closing", &code);
                    if self.go_back("It kept stopping.") {
                        log::note("the version before is opened instead");
                    } else if !self.give_up() {
                        // The desktop is there, so nothing more has to be opened.
                        return if platform::is_desktop_showing() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
                    }
                    self.supervisor = Supervisor::default();
                }
            }
        }
    }

    /// The normal desktop comes back. Returns whether a new version has come that
    /// may mend it, which can be a long time later.
    fn give_up(&self) -> bool {
        log::note("the normal desktop is shown instead");
        let report = report::save_without_screen().map(|path| format!("\n\nA report for whoever is helping is saved here:\n{}", path.display())).unwrap_or_default();
        let starts = platform::starts_with_computer();
        // Also stops Companion starting next time, so a fault cannot repeat.
        let _ = platform::set_starts_with_computer(false, false);
        let _ = platform::show_windows_desktop();
        let tell = move || {
            platform::show_message(
                "Companion Desktop",
                &format!("Companion could not start, so the normal desktop is showing instead. Nothing has been lost.\n\nTo try again, open Companion Desktop like any other app.{report}"),
            );
        };
        if !can_change() || self.folder.state().off {
            tell();
            return false;
        }
        std::thread::spawn(tell);
        loop {
            if look(&self.folder) {
                if starts {
                    // On top of the desktop, even if it was in place of it before.
                    // That is for somebody to choose, and not for a new version.
                    let _ = platform::set_starts_with_computer(true, false);
                }
                return true;
            }
            std::thread::sleep(WHILE_BROKEN);
        }
    }

    /// Tries the version that is waiting, if there is one. The user sees Companion
    /// open as it always does.
    fn try_new(&mut self) -> Option<Outcome> {
        let installed = platform::installed()?;
        let notice = self.folder.state().ready?;
        let version = notice.version;
        let program = self.folder.program(version);
        // It is checked again here, as it may have waited for days.
        if !fetch::is_whole(&program, &notice) {
            let _ = self.folder.change(|state| state.ready = None);
            return None;
        }
        let tries = self.folder.change(|state| {
            state.tries += 1;
            state.tries
        });
        if tries.ok()? > MOST_TRIES {
            return Some(self.refuse(version, trial::DID_NOT_START));
        }
        let by = match PutBy::new(&self.folder, version) {
            Ok(by) => by,
            Err(error) => {
                log::fault("copying the records before trying a new version", &error);
                let _ = self.folder.change(|state| state.tries = 0);
                return None;
            }
        };
        self.folder.change(|state| state.trying = Some(by.copy().to_owned())).ok()?;
        log::version("trying a new version", numbers(version));
        let mut outcome = self.trial(&program, version, &by);
        if matches!(outcome, Outcome::Failed(trial::STOPPED)) {
            // Some computers can only draw one of the two ways, which is no fault
            // of the new version.
            log::note("the new version is tried again with the other graphics");
            self.supervisor.other_graphics();
            outcome = self.trial(&program, version, &by);
            if matches!(outcome, Outcome::Failed(_)) {
                self.supervisor.other_graphics();
            }
        }
        if matches!(outcome, Outcome::Failed(_)) {
            if let Err(error) = by.restore() {
                log::fault("putting the records back after a trial", &error);
            }
        }
        let _ = self.folder.change(|state| state.trying = None);
        Some(match outcome {
            Outcome::Works(child, records) => {
                self.accept(&program, &notice, &installed, records);
                Outcome::Works(child, records)
            }
            Outcome::Failed(why) => self.refuse(version, why),
            Outcome::Closed(code) => {
                let _ = self.folder.change(|state| state.tries = 0);
                Outcome::Closed(code)
            }
        })
    }

    fn trial(&self, program: &Path, version: Version, by: &PutBy) -> Outcome {
        match self.screen(program, true) {
            Ok(child) => trial::watch_over(&self.folder, version, child, by, trial::TOO_LONG, &|code| {
                if code == Some(EXIT_TO_WINDOWS) {
                    return true;
                }
                // Signing out also ends it, a moment before Windows says so.
                std::thread::sleep(Duration::from_secs(1));
                !platform::desktop_is_running()
            }),
            Err(error) => {
                log::fault("Windows would not open the new version", &error);
                Outcome::Failed("Windows would not open it.")
            }
        }
    }

    fn accept(&mut self, program: &Path, notice: &Notice, installed: &Path, records: u32) {
        if let Err(error) = place::put_in_place(program, notice, installed) {
            // It is being used all the same, and is put in place next time.
            log::fault("the new version works, but could not be put in place", &error);
            let _ = self.folder.change(|state| state.tries = 0);
            return;
        }
        log::version("the new version works, and is in place", numbers(notice.version));
        platform::set_installed_version(&notice.version.to_string());
        self.program = installed.to_owned();
        let _ = self.folder.change(|state| {
            let before = state.now.clone().unwrap_or_else(own_copy);
            state.accept(notice.version, records, before);
        });
    }

    fn refuse(&self, version: Version, why: &'static str) -> Outcome {
        log::version("a new version was not kept", numbers(version));
        log::note(why);
        let _ = self.folder.change(|state| state.refuse(version, why));
        Outcome::Failed(why)
    }

    fn go_back(&mut self, why: &'static str) -> bool {
        let Some(installed) = platform::installed() else { return false };
        let Some(before) = self.folder.state().can_go_back() else {
            let _ = self.folder.change(|state| state.go_back = false);
            return false;
        };
        if let Err(error) = place::put_back(&installed) {
            log::fault("putting the version before back", &error);
            let _ = self.folder.change(|state| state.go_back = false);
            return false;
        }
        log::version("the version before is back", numbers(before));
        log::note(why);
        platform::set_installed_version(&before.to_string());
        self.program = installed;
        let _ = self.folder.change(|state| state.went_back(why));
        true
    }
}

fn numbers(version: Version) -> (u32, u32, u32) {
    (version.0, version.1, version.2)
}

/// Returns whether a new version is waiting.
fn look(folder: &Folder) -> bool {
    match fetch::look(folder, &fetch::PUBLISHED, &|_| ()) {
        Ok(found) => matches!(found, fetch::Found::Ready(_)),
        // The words are written for the user, and hold nothing of theirs.
        Err(_) => {
            log::note("FAILED looking for a new version");
            false
        }
    }
}
