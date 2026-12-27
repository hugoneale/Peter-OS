//! Starting in place of the Windows desktop, and never leaving anybody at an
//! empty screen because of it.
//!
//! What Windows 11 does, on Home and Pro alike, was tried on whole computers with
//! `scripts/computer`. If the program that its `Shell` setting names is missing,
//! the normal desktop comes. If that program stops, for any reason, nothing comes
//! at all. So the setting names a copy of Companion that does nothing but open
//! the real one and wait (`guard` in the shell). A long command there, or one that
//! hides a window, does not start, so the setting is kept short and plain.

use super::{EXE, installed_exe, registry, windows_dir};
use crate::{Pressed, Result};
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, GetCurrentProcessId, OpenEventW, OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            EVENT_MODIFY_STATE, SetEvent, TerminateProcess, WaitForSingleObject,
        },
        UI::{
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, VK_HOME, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
            },
            WindowsAndMessaging::{
                FindWindowW, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, IDYES, IsHungAppWindow, MB_ICONQUESTION,
                MB_SETFOREGROUND, MB_SYSTEMMODAL, MB_YESNO, MSG, MessageBoxW, SM_CLEANBOOT, WM_HOTKEY,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const WINLOGON: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon";
const SHELL: &str = "Shell";
/// What a helper has to know before Companion takes the place of the desktop.
pub const BEFORE_INSTEAD: &str = "For a helper to choose. The normal desktop, Start menu and taskbar will not open, and nor will messages from other apps. Set up the internet, the printer and any other apps first. To get normal Windows back, press Normal Windows, or press Ctrl, Alt and Home together, or hold Shift while signing in. If Companion ever fails, normal Windows comes back by itself.";
/// Companion was opened by Windows as its shell.
pub const AS_SHELL: &str = "--instead-of-windows";
/// Companion was opened by the copy above, which is waiting for it to close.
pub const GUARDED: &str = "--guarded";
/// Asks the open screen to save everything and close.
const LEAVE: PCWSTR = w!("Local\\CompanionDesktop.Leave");

fn command(exe: &Path) -> String {
    format!("\"{}\" {AS_SHELL}", exe.display())
}

fn is_ours(value: &str) -> bool {
    value.to_ascii_lowercase().contains(&EXE.to_ascii_lowercase())
}

fn setting() -> Option<String> {
    registry::text(WINLOGON, SHELL).filter(|value| is_ours(value))
}

/// Whether it is Companion, and not the normal desktop, that Windows starts.
pub fn starts_instead_of_desktop() -> bool {
    setting().is_some()
}

pub(super) fn start_instead() -> Result<()> {
    let exe = installed_exe().filter(|exe| exe.is_file()).ok_or("I could not find your programs folder.")?;
    let command = command(&exe);
    registry::set_text(WINLOGON, SHELL, &command)?;
    // A setting that can't be read back must not be what the next sign-in relies on.
    if registry::text(WINLOGON, SHELL).as_deref() == Some(&command) {
        return Ok(());
    }
    registry::remove(WINLOGON, SHELL)?;
    Err("Windows would not keep that setting, so it still starts as it always has.".into())
}

pub(super) fn stop_instead() -> Result<()> {
    if starts_instead_of_desktop() { registry::remove(WINLOGON, SHELL) } else { Ok(()) }
}

/// Version 0.18 wrote a setting with nothing to fall back on. Somebody who had
/// already chosen this gets the safe one. It is never switched on here.
pub fn mend_start() {
    if super::test_folder().is_none() && setting().is_some_and(|value| !value.contains(AS_SHELL)) {
        let _ = start_instead();
    }
}

/// Windows was started with as little as possible, to be mended.
pub fn is_safe_mode() -> bool {
    // SAFETY: reads one system value.
    unsafe { GetSystemMetrics(SM_CLEANBOOT) != 0 }
}

/// Whether the normal desktop has its taskbar on the screen.
pub fn is_desktop_showing() -> bool {
    // SAFETY: looks a window up by a constant class name.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).is_ok() }
}

/// Makes sure the normal desktop and taskbar are there.
///
/// Explorer only shows the desktop when the `Shell` setting names it. Otherwise
/// it opens a plain folder window. So our setting is taken away while Explorer
/// starts and put back afterwards. If the power fails in between, the computer
/// starts with normal Windows, which is the safe way round.
pub fn show_windows_desktop() -> Result<()> {
    if is_desktop_showing() {
        return Ok(());
    }
    let ours = setting();
    stop_instead()?;
    let started = Command::new(windows_dir().join("explorer.exe")).spawn();
    let deadline = Instant::now() + Duration::from_secs(20);
    while started.is_ok() && !is_desktop_showing() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    if !is_desktop_showing() {
        return Err("Windows is taking a long time to appear. Please restart the computer.".into());
    }
    if let Some(value) = ours {
        registry::set_text(WINLOGON, SHELL, &value)?;
    }
    Ok(())
}

// ---- The screen that is open -------------------------------------------------

fn screen_window() -> Option<HWND> {
    // SAFETY: looks a window up by its constant title.
    unsafe { FindWindowW(PCWSTR::null(), w!("Companion Desktop")).ok() }
}

/// Whether this process has a window that Windows says no longer answers.
pub fn screen_is_frozen() -> bool {
    screen_window().is_some_and(|window| {
        let mut owner = 0;
        // SAFETY: the handle may have gone, and then both only say so.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut owner));
            owner == GetCurrentProcessId() && IsHungAppWindow(window).as_bool()
        }
    })
}

/// Calls back when whoever is helping, or the process that watches, wants the
/// screen to save everything and close.
pub fn when_asked_to_leave(call: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        // SAFETY: the event is ours, and is kept for as long as the program runs.
        unsafe {
            let Ok(event) = CreateEventW(None, false, false, LEAVE) else { return };
            while WaitForSingleObject(event, u32::MAX) == WAIT_OBJECT_0 {
                call();
            }
        }
    });
}

/// Closes the open screen, giving it time to save. Used when it was left behind
/// by a watcher that stopped, and when a helper asks for normal Windows.
pub fn close_screen() {
    let Some(window) = screen_window() else { return };
    // SAFETY: handles are checked, used and closed here. A process that has already
    // gone makes these calls fail, which is what was wanted.
    unsafe {
        let mut owner = 0;
        GetWindowThreadProcessId(window, Some(&mut owner));
        if owner == 0 || owner == GetCurrentProcessId() {
            return;
        }
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, owner) else { return };
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, LEAVE) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
        if WaitForSingleObject(process, 8000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(process, 1);
            WaitForSingleObject(process, 5000);
        }
        let _ = CloseHandle(process);
    }
}

// ---- Keys that the Windows desktop would have answered ------------------------

/// Waits for these keys wherever the user is, until the program closes. A key
/// that something else already answers is left to it.
fn listen(keys: &[(HOT_KEY_MODIFIERS, u16)], pressed: impl Fn(usize)) {
    // SAFETY: the keys and the messages all belong to this thread.
    unsafe {
        let mut any = false;
        for (number, (with, key)) in keys.iter().enumerate() {
            any |= RegisterHotKey(None, number as i32, *with, u32::from(*key)).is_ok();
        }
        let mut message = MSG::default();
        while any && GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_HOTKEY {
                pressed(message.wParam.0);
            }
        }
    }
}

/// Ctrl, Alt and Home together ask for normal Windows, even when the screen has
/// frozen. `agreed` is called once the helper has said yes.
pub fn listen_for_helper(agreed: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        listen(&[(MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_HOME.0)], |_| {
            let text = "Go to normal Windows?\n\nThis is for whoever is helping. Companion saves what is open and closes. It opens again at the next sign-in, unless you turn that off in Settings, under Starting up.";
            // SAFETY: both strings outlive the call.
            let answer = unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Companion Desktop"), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_SYSTEMMODAL) };
            if answer == IDYES {
                agreed();
            }
        });
    });
}

/// Without the Windows desktop nothing answers the volume keys. Those that open
/// Magnifier and Narrator still work. Does nothing while the desktop is there.
pub fn listen_for_keys(call: impl Fn(Pressed) + Send + 'static) {
    std::thread::spawn(move || {
        if is_desktop_showing() {
            return;
        }
        let keys = [(VK_VOLUME_UP, Pressed::Louder), (VK_VOLUME_DOWN, Pressed::Quieter), (VK_VOLUME_MUTE, Pressed::Mute)];
        listen(&keys.map(|(key, _)| (HOT_KEY_MODIFIERS(0), key.0)), |number| call(keys[number].1));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_is_plain_and_known_again() {
        let command = command(Path::new("C:\\Users\\Ann Lee\\Programs\\Companion Desktop\\CompanionDesktop.exe"));
        assert_eq!(command, "\"C:\\Users\\Ann Lee\\Programs\\Companion Desktop\\CompanionDesktop.exe\" --instead-of-windows");
        assert!(is_ours(&command) && !is_ours("explorer.exe") && !is_ours(""));
    }
}
