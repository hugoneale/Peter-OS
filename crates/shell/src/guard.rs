//! The copy that Windows starts in place of its desktop. Windows shows nothing
//! at all if this one stops, so it does as little as it can: it opens the copy
//! that watches, and waits. All the real work, and all that can go wrong with it,
//! is on the other side.

use crate::{report, show_windows};
use companion_core::log;
use companion_platform as platform;
use companion_update::place;
use std::{
    process::{Command, ExitCode},
    time::{Duration, Instant},
};

const MOST_FAULTS: usize = 3;
const WINDOW: Duration = Duration::from_secs(10 * 60);
/// Windows starts these after its desktop too, once the computer is less busy.
const BEFORE_OTHERS: Duration = Duration::from_secs(20);

/// Whether the watcher has stopped too often to be opened again.
fn is_too_many(faults: &mut Vec<Instant>, now: Instant) -> bool {
    faults.retain(|at| now.duration_since(*at) < WINDOW);
    faults.push(now);
    faults.len() >= MOST_FAULTS
}

/// The installed copy, or the one before it if that will not open.
fn open() -> Option<std::process::Child> {
    let installed = platform::installed().or_else(|| std::env::current_exe().ok())?;
    let before = place::before(&installed);
    [installed, before].iter().find_map(|program| Command::new(program).arg(platform::GUARDED).spawn().ok())
}

pub fn guard() -> ExitCode {
    platform::wait_for_own_screen();
    // Looked at here as well, while the key is most likely to be still held.
    if platform::rescue_key_held() || platform::is_safe_mode() {
        return show_windows();
    }
    std::thread::spawn(|| {
        std::thread::sleep(BEFORE_OTHERS);
        if !platform::is_desktop_showing() {
            platform::open_other_programs();
        }
    });
    let mut faults = Vec::new();
    while let Some(mut watcher) = open() {
        // Success means that the normal desktop is there, or that nobody is.
        if watcher.wait().is_ok_and(|status| status.success()) {
            return ExitCode::SUCCESS;
        }
        std::thread::sleep(Duration::from_secs(1));
        if !platform::desktop_is_running() {
            return ExitCode::SUCCESS;
        }
        if is_too_many(&mut faults, Instant::now()) {
            break;
        }
    }
    log::start(&report::folder(), "guard");
    log::note("FAILED the watcher kept stopping, so the normal desktop is shown from now on");
    platform::close_screen();
    let _ = platform::set_starts_with_computer(false, false);
    show_windows()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_faults_close_together_bring_the_desktop() {
        let (mut faults, start) = (Vec::new(), Instant::now());
        for hour in 0..20 {
            assert!(!is_too_many(&mut faults, start + Duration::from_secs(hour * 3600)));
        }
        let later = start + Duration::from_secs(90 * 3600);
        assert!(!is_too_many(&mut faults, later) && !is_too_many(&mut faults, later) && is_too_many(&mut faults, later));
    }
}
