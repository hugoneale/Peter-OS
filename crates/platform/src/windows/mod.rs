mod around;
mod instead;
mod others;
mod own;
mod devices;
mod portable;
mod printers;
mod ready;
mod registry;
mod setup;
mod showing;
mod speech;

pub use around::*;
pub use devices::*;
pub use instead::*;
pub use others::*;
pub use own::*;
pub use printers::*;
pub use ready::*;
pub use setup::*;
pub use showing::{press_show, showing};
pub use speech::{Listener, Voice};

use crate::{Battery, Film, FilmDisc, Folders, NO_VLC, Power, Result, VLC_FAILED, allow, is_safe_address};
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        Security::{
            AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES,
            TOKEN_PRIVILEGES, TOKEN_QUERY,
        },
        System::{
            Com::CoTaskMemFree,
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Shutdown::{InitiateShutdownW, SHTDN_REASON_FLAG_PLANNED, SHUTDOWN_INSTALL_UPDATES, SHUTDOWN_POWEROFF, SHUTDOWN_RESTART},
            Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken},
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT},
            Shell::{
                FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData,
                FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
            },
            WindowsAndMessaging::{
                FindWindowW, GetSystemMetrics, IsIconic, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW,
                SM_SHUTTINGDOWN,                SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow,
            },
        },
    },
    core::{GUID, HSTRING, PCWSTR, w},
};

/// The button that leaves Companion, and the same thing inside a sentence.
pub const LEAVE_BUTTON: &str = "Normal Windows";
pub const NORMAL_DESKTOP: &str = "normal Windows";
pub const BROWSER: &str = "Microsoft Edge";
pub const HOW_TO_REMOVE: &str = "You can remove it in Windows Settings, under Installed apps.";
/// Whether speech can be turned into words here.
pub const CAN_LISTEN: bool = true;
/// Whether Companion can start in place of the normal desktop.
pub const CAN_REPLACE_DESKTOP: bool = true;

pub fn prepare_screen(_: &mut Command) {}
/// False while the user is signing out, when closing is not a fault.
pub fn desktop_is_running() -> bool {
    // SAFETY: reads one system value.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) == 0 }
}
pub fn can_float_windows() -> bool {
    true
}
pub fn when_called_back(_: impl Fn() + Send + 'static) {}

/// For trying Companion out on somebody's own computer: every folder is inside
/// this one, so nothing of theirs is read or changed. Windows itself can't be
/// asked for that, as OneDrive moves Documents and Pictures to a fixed place.
fn test_folder() -> Option<PathBuf> {
    std::env::var_os("COMPANION_TEST_FOLDER").map(PathBuf::from).filter(|folder| folder.is_absolute())
}

fn inside_test_folder(test: &Path, id: &GUID) -> PathBuf {
    let places = [
        (FOLDERID_LocalAppData, "AppData\\Local"),
        (FOLDERID_Documents, "Documents"),
        (FOLDERID_Pictures, "Pictures"),
        (FOLDERID_Downloads, "Downloads"),
        (FOLDERID_Desktop, "Desktop"),
        (FOLDERID_Music, "Music"),
        (FOLDERID_Videos, "Videos"),
    ];
    test.join(places.iter().find(|(place, _)| place == id).map_or("Other", |(_, name)| name))
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    if let Some(test) = test_folder() {
        return Some(inside_test_folder(&test, id));
    }
    // SAFETY: Windows returns a string that we copy and then free, as documented.
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        path.map(PathBuf::from)
    }
}

pub fn data_dir() -> PathBuf {
    known_folder(&FOLDERID_LocalAppData)
        .unwrap_or_else(std::env::temp_dir)
        .join("CompanionDesktop")
}

pub fn folders() -> Folders {
    Folders {
        documents: known_folder(&FOLDERID_Documents),
        pictures: known_folder(&FOLDERID_Pictures),
        downloads: known_folder(&FOLDERID_Downloads),
        desktop: known_folder(&FOLDERID_Desktop),
        music: known_folder(&FOLDERID_Music),
        films: known_folder(&FOLDERID_Videos),
        also: Some(also),
    }
}

/// True for the first copy. The lock is released by Windows when we exit.
pub fn only_copy_running() -> bool {
    // SAFETY: plain call with a constant name. The handle is kept open on purpose.
    unsafe {
        match CreateMutexW(None, true, w!("Local\\CompanionDesktop.Running")) {
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    }
}

pub fn bring_to_front() {
    // SAFETY: the window handle is only used while Windows says it exists.
    unsafe {
        if let Ok(window) = FindWindowW(PCWSTR::null(), w!("Companion Desktop")) {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
    }
}

pub fn rescue_key_held() -> bool {
    // SAFETY: reads the keyboard state only.
    unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0 }
}

pub fn show_message(title: &str, text: &str) {
    // SAFETY: both strings outlive the call.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
        );
    }
}

fn shell_open(verb: PCWSTR, file: &HSTRING, args: Option<&str>) -> bool {
    let args = args.map(HSTRING::from).unwrap_or_default();
    // SAFETY: all strings outlive the call. Values above 32 mean success.
    unsafe { ShellExecuteW(None, verb, file, &args, PCWSTR::null(), SW_SHOWNORMAL).0 as isize > 32 }
}

/// Opens a document or photograph. Anything that is not a familiar file type is
/// refused here as well as in the list the user picks from.
pub fn open_file(path: &Path) -> Result<()> {
    allow(path)?;
    if shell_open(w!("open"), &HSTRING::from(path), None) {
        return Ok(());
    }
    // Nothing is set up for this file type: let Windows ask which app to use.
    if shell_open(w!("openas"), &HSTRING::from(path), None) {
        return Ok(());
    }
    Err("Windows could not find an app that opens this file.".into())
}

fn vlc() -> Option<PathBuf> {
    let told = registry::machine_text("SOFTWARE\\VideoLAN\\VLC", "InstallDir").map(PathBuf::from);
    let usual = ["ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(std::env::var_os).map(|folder| PathBuf::from(folder).join("VideoLAN").join("VLC"));
    told.into_iter().chain(usual).map(|folder| folder.join("vlc.exe")).find(|program| program.is_file())
}

/// Whether there is a program for film discs, most of which are locked.
pub fn has_vlc() -> bool {
    vlc().is_some()
}

pub fn play_film_disc(kind: FilmDisc, root: &Path) -> Result<Film> {
    let program = vlc().ok_or(NO_VLC)?;
    Command::new(program).args(kind.for_vlc(root)).spawn().map(Film).map_err(|_| VLC_FAILED.into())
}

/// Shows a file that has just been saved, with it picked out in its folder.
pub fn show_in_folder(path: &Path) -> Result<()> {
    // Names on Windows can't have a quote in them, so this can't be broken out of.
    let shown = path.is_file() && shell_open(w!("open"), &HSTRING::from(windows_dir().join("explorer.exe").as_path()), Some(&format!("/select,\"{}\"", path.display())));
    if shown { Ok(()) } else { Err("I could not open the folder.".into()) }
}

/// Opens a secure web address in Microsoft Edge, or the usual browser.
pub fn open_web(address: &str) -> Result<()> {
    if !is_safe_address(address) {
        return Err("That web address does not look right, so I have not opened it.".into());
    }
    if shell_open(w!("open"), &HSTRING::from("msedge.exe"), Some(address))
        || shell_open(w!("open"), &HSTRING::from(address), None)
    {
        Ok(())
    } else {
        Err("I could not open the internet browser.".into())
    }
}

/// Whether Windows has updates that only go in when it restarts.
fn updates_are_waiting() -> bool {
    registry::machine_key_exists("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired")
}

/// Turning off from the Start menu puts updates in, and `shutdown.exe` does not.
/// Somebody who never sees the Start menu would never get them.
fn power_with_updates(action: Power) -> bool {
    let flag = match action {
        Power::TurnOff => SHUTDOWN_POWEROFF,
        Power::Restart => SHUTDOWN_RESTART,
    };
    // SAFETY: the token is opened, used and closed here, and the privilege is one
    // that every user of the computer has.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut wanted = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        wanted.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let allowed = LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut wanted.Privileges[0].Luid)
            .and_then(|()| AdjustTokenPrivileges(token, false, Some(&wanted), 0, None, None));
        let _ = CloseHandle(token);
        allowed.is_ok() && InitiateShutdownW(None, None, 0, flag | SHUTDOWN_INSTALL_UPDATES, SHTDN_REASON_FLAG_PLANNED) == 0
    }
}

pub fn power(action: Power) -> Result<()> {
    if updates_are_waiting() && power_with_updates(action) {
        return Ok(());
    }
    let flag = match action {
        Power::TurnOff => "/s",
        Power::Restart => "/r",
    };
    // Without /f, Windows still lets other apps ask about unsaved work.
    let done = Command::new(system_exe("shutdown.exe")).args([flag, "/t", "0"]).status();
    match done {
        Ok(status) if status.success() => Ok(()),
        _ => Err("Windows would not turn off. Please try again.".into()),
    }
}

/// The full path, so a file of the same name elsewhere is never run instead.
fn system_exe(name: &str) -> PathBuf {
    windows_dir().join("System32").join(name)
}

fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from)
}

pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: fills in the structure we pass.
    unsafe { GetSystemPowerStatus(&mut status).ok()? };
    let has_battery = status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100;
    has_battery.then_some(Battery {
        percent: status.BatteryLifePercent,
        charging: status.ACLineStatus == 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_being_tried_out_keeps_to_its_own_folder() {
        let test = Path::new("E:\\try");
        assert_eq!(inside_test_folder(test, &FOLDERID_LocalAppData), test.join("AppData\\Local"));
        assert_eq!(inside_test_folder(test, &FOLDERID_Documents), test.join("Documents"));
        // Nor does looking for more files lead out of it, and nothing is installed.
        // SAFETY: changing these is safe on Windows, whatever else is running.
        unsafe { std::env::set_var("COMPANION_TEST_FOLDER", test) };
        assert!(also().is_empty() && other_people().is_empty() && beginnings() == [test]);
        assert!(install().is_err() && set_starts_with_computer(true, false).is_err());
        unsafe { std::env::remove_var("COMPANION_TEST_FOLDER") };
        // Any other place is inside it too, and never the real one.
        assert_eq!(inside_test_folder(test, &windows::Win32::UI::Shell::FOLDERID_Programs), test.join("Other"));
    }
}
