//! What setup has to know about this computer before it puts Companion on it.

use super::{free_space, installed, known_folder, registry};
use crate::{Computer, Result};
use std::{
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            RemoteDesktop::{WTS_CURRENT_SESSION, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName},
            Threading::{GetCurrentProcessId, OpenMutexW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, SYNCHRONIZATION_SYNCHRONIZE, TerminateProcess},
            WindowsProgramming::GetUserNameW,
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Shell::FOLDERID_LocalAppData,
            WindowsAndMessaging::{FindWindowW, PostMessageW, SPI_GETHIGHCONTRAST, SPI_GETSCREENREADER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW, WM_CLOSE},
        },
    },
    core::{BOOL, PCWSTR, PWSTR, w},
};

pub const CAN_SET_UP: bool = true;

pub fn this_computer() -> Computer {
    let build = registry::machine_text("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuildNumber");
    Computer {
        account: account(),
        signed_in: signed_in(),
        // Windows 11 still calls itself 10 everywhere but in this number.
        new_enough: build.and_then(|build| build.parse::<u32>().ok()).is_none_or(|build| build >= 22000),
        free: known_folder(&FOLDERID_LocalAppData).and_then(|folder| free_space(&folder)),
        installed: installed().and_then(|_| super::installed_version()),
        screen_reader: screen_reader(),
        strong_contrast: strong_contrast(),
    }
}

/// Whose programs folder Companion would go in.
fn account() -> String {
    let mut name = [0u16; 257];
    let mut size = name.len() as u32;
    // SAFETY: Windows writes at most `size` letters, and counts the zero at the end.
    let found = unsafe { GetUserNameW(Some(PWSTR(name.as_mut_ptr())), &mut size) }.is_ok();
    if found { String::from_utf16_lossy(&name[..(size as usize).saturating_sub(1)]) } else { String::new() }
}

/// Who is using the screen. It is somebody else when setup was opened with
/// "Run as administrator" and another person's password.
fn signed_in() -> String {
    let mut name = PWSTR::null();
    let mut size = 0;
    // SAFETY: Windows returns a string that we copy and then free, as documented.
    unsafe {
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSUserName, &mut name, &mut size).is_err() {
            return String::new();
        }
        let text = name.to_string().unwrap_or_default();
        WTSFreeMemory(name.0.cast());
        text
    }
}

fn screen_reader() -> bool {
    let mut on = BOOL(0);
    // SAFETY: Windows writes one BOOL, which outlives the call.
    let asked = unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.is_ok() && on.as_bool()
}

fn strong_contrast() -> bool {
    let mut about = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: Windows fills in the structure, whose size it has been told.
    let asked = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, about.cbSize, Some((&raw mut about).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.is_ok() && about.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Whether Companion is open. Its program can't be taken away while it is.
pub fn is_open() -> bool {
    // SAFETY: plain call with a constant name. The handle is closed again.
    unsafe {
        OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\CompanionDesktop.Running")).is_ok_and(|lock| {
            let _ = CloseHandle(lock);
            true
        })
    }
}

fn screen() -> Option<HWND> {
    // SAFETY: looks a window up by a constant title.
    unsafe { FindWindowW(PCWSTR::null(), w!("Companion Desktop")) }.ok()
}

/// Asks the open Companion to close, which asks whoever is using it. One that
/// has no screen left to ask on is stopped, as it is only waiting to be mended.
pub fn ask_to_close() {
    if let Some(window) = screen() {
        // SAFETY: an ordinary message to a window that Windows has just found.
        let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        super::bring_to_front();
    } else {
        stop_open_copies();
        never_an_empty_screen();
    }
}

/// Where Windows starts Companion in place of the desktop, stopping it leaves
/// nothing at all on the screen, and nobody could go on from there.
fn never_an_empty_screen() {
    if super::starts_instead_of_desktop() {
        let _ = super::show_windows_desktop();
    }
}

/// For removing without anybody there to ask. Everything written is saved as it
/// is written, and nothing is lost by this.
pub fn close_without_asking() -> bool {
    if is_open() {
        stop_open_copies();
        never_an_empty_screen();
    }
    let until = Instant::now() + Duration::from_secs(10);
    while is_open() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    !is_open()
}

/// Every program running from Companion's own folder, but not this one.
fn stop_open_copies() {
    let Some(folder) = installed().and_then(|exe| exe.parent().map(PathBuf::from)) else { return };
    // SAFETY: the list and each program are closed again, and every structure
    // has the size Windows is told. A program is only stopped if it was started
    // from our own folder.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more {
            let id = entry.th32ProcessID;
            if id != GetCurrentProcessId() && String::from_utf16_lossy(&entry.szExeFile).starts_with("CompanionDesktop") {
                if let Ok(program) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, id) {
                    let mut path = [0u16; 1024];
                    let mut size = path.len() as u32;
                    let known = QueryFullProcessImageNameW(program, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut size).is_ok();
                    if known && PathBuf::from(String::from_utf16_lossy(&path[..size as usize])).parent() == Some(&folder) {
                        let _ = TerminateProcess(program, 0);
                    }
                    let _ = CloseHandle(program);
                }
            }
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
    }
}

pub fn open_installed() -> Result<()> {
    let program = installed().ok_or("Companion is not on this computer.")?;
    Command::new(program).spawn().map(|_| ()).map_err(|_| "Windows would not open Companion. Restart the computer, then open Companion Desktop from the desktop.".into())
}

/// Whether the copy that was put on the computer is the same as this one.
pub fn is_in_place() -> bool {
    let read = |path: Option<PathBuf>| path.and_then(|path| std::fs::read(path).ok());
    matches!((read(std::env::current_exe().ok()), read(installed())), (Some(ours), Some(theirs)) if ours == theirs)
}
