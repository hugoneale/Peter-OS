//! Starting the other programs that open with the computer. It is the Windows
//! desktop that does this, so without it OneDrive would stop keeping copies of
//! photographs, and the programs that come with hearing aids or a special
//! keyboard would not be there.

use super::{EXE, known_folder, registry, registry::Whose, shell_open};
use std::path::Path;
use windows::{
    Win32::{
        Foundation::CloseHandle,
        System::Threading::{CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW},
        UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup},
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_32: &str = "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

/// Turned off under Startup apps in Windows Settings or in Task Manager. The
/// first number is even for on and odd for off.
fn is_turned_off(state: Option<Vec<u8>>) -> bool {
    state.is_some_and(|state| state.first().is_some_and(|first| first % 2 == 1))
}

fn is_ours(command: &str) -> bool {
    command.to_ascii_lowercase().contains(&EXE.to_ascii_lowercase())
}

/// The commands are those that Windows itself would run at this sign-in, with
/// the same rights, and nothing is added to them.
fn run(command: &str) {
    let mut line: Vec<u16> = command.encode_utf16().chain([0]).collect();
    let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut made = PROCESS_INFORMATION::default();
    // SAFETY: `line` is writable and ends with a zero, as is asked for. Both
    // handles are closed at once, and the program goes on by itself.
    unsafe {
        if CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_UNICODE_ENVIRONMENT, None, PCWSTR::null(), &start, &mut made).is_ok() {
            let _ = CloseHandle(made.hThread);
            let _ = CloseHandle(made.hProcess);
        }
    }
}

fn open_shortcuts(folder: &Path, whose: Whose) {
    for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !name.eq_ignore_ascii_case("desktop.ini") && !is_turned_off(registry::bytes(whose, &format!("{APPROVED}\\StartupFolder"), &name)) {
            shell_open(w!("open"), &HSTRING::from(path.as_path()), None);
        }
    }
}

pub fn open_other_programs() {
    for (whose, key, approved) in [(Whose::Computer, RUN, "Run"), (Whose::Computer, RUN_32, "Run32"), (Whose::User, RUN, "Run")] {
        for (name, command) in registry::texts(whose, key) {
            if !is_ours(&command) && !is_turned_off(registry::bytes(whose, &format!("{APPROVED}\\{approved}"), &name)) {
                run(&command);
            }
        }
    }
    for (id, whose) in [(&FOLDERID_CommonStartup, Whose::Computer), (&FOLDERID_Startup, Whose::User)] {
        if let Some(folder) = known_folder(id) {
            open_shortcuts(&folder, whose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_somebody_turned_off_stays_off() {
        assert!(is_turned_off(Some(vec![3, 0, 0, 0, 9, 9])) && is_turned_off(Some(vec![1])));
        assert!(!is_turned_off(Some(vec![2, 0, 0, 0])) && !is_turned_off(Some(vec![6])) && !is_turned_off(Some(vec![])) && !is_turned_off(None));
    }
}
