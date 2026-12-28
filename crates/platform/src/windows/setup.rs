//! Installing for the current user, starting at sign-in, and handing the screen
//! back to Windows.

use super::{known_folder, registry, windows_dir};
use crate::Result;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
        },
        UI::{
            Shell::{FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, ShellLink},
            WindowsAndMessaging::FindWindowW,
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const STARTUP_APPROVED: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
const SERIALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Serialize";
const WINLOGON: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon";
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\CompanionDesktop";
const OURS: &str = "Software\\CompanionDesktop";
const NAME: &str = "CompanionDesktop";
const EXE: &str = "CompanionDesktop.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Whether Companion can change to a new version by itself. The copy is the
/// user's own, so nobody has to be asked for an administrator's password.
pub const CAN_UPDATE: bool = true;

/// The copy that starts with the computer, if there is one.
pub fn installed() -> Option<PathBuf> {
    installed_exe().filter(|exe| exe.is_file())
}

pub fn is_installed_copy() -> bool {
    matches!((std::env::current_exe(), installed()), (Ok(current), Some(installed)) if same_file(&current, &installed))
}

pub fn installed_version() -> Option<String> {
    registry::text(UNINSTALL, "DisplayVersion")
}

/// Windows lists it under Installed apps.
pub fn set_installed_version(version: &str) {
    if super::test_folder().is_none() && installed_version().is_some() {
        let _ = registry::set_text(UNINSTALL, "DisplayVersion", version);
    }
}

fn installed_exe() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_LocalAppData)?.join("Programs\\Companion Desktop").join(EXE))
}

fn shortcuts() -> Vec<PathBuf> {
    [known_folder(&FOLDERID_Desktop), known_folder(&FOLDERID_Programs)]
        .into_iter()
        .flatten()
        .map(|folder| folder.join("Companion Desktop.lnk"))
        .collect()
}

/// Copies the program to the user's own Programs folder and adds shortcuts.
pub fn install() -> Result<()> {
    if super::test_folder().is_some() {
        return Err("This copy is only being tried out, so it is not installed.".into());
    }
    let target = copy_program()?;
    for link in shortcuts() {
        make_shortcut(&target, &link).map_err(|_| "I could not add the shortcut to the desktop.")?;
    }
    let path = target.display();
    registry::set_text(UNINSTALL, "DisplayName", "Companion Desktop")?;
    registry::set_text(UNINSTALL, "DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    registry::set_text(UNINSTALL, "Publisher", "Companion Desktop")?;
    registry::set_text(UNINSTALL, "DisplayIcon", &path.to_string())?;
    registry::set_text(UNINSTALL, "UninstallString", &format!("\"{path}\" --uninstall"))?;
    registry::set_text(UNINSTALL, "QuietUninstallString", &format!("\"{path}\" --uninstall --quiet"))?;
    registry::set_number(UNINSTALL, "NoModify", 1)?;
    registry::set_number(UNINSTALL, "NoRepair", 1)
}

fn copy_program() -> Result<PathBuf> {
    let failed = |_| "I could not copy Companion to this computer.".to_owned();
    let target = installed_exe().ok_or("I could not find your programs folder.")?;
    let current = std::env::current_exe().map_err(failed)?;
    if !same_file(&current, &target) {
        fs::create_dir_all(target.parent().expect("has a folder")).map_err(failed)?;
        let incoming = target.with_extension("new");
        fs::copy(&current, &incoming).map_err(failed)?;
        // A running program can be renamed but not overwritten.
        let old = target.with_extension("old");
        let _ = fs::remove_file(&old);
        if target.exists() {
            fs::rename(&target, &old).map_err(failed)?;
        }
        if let Err(error) = fs::rename(&incoming, &target) {
            let _ = fs::rename(&old, &target);
            return Err(failed(error));
        }
    }
    Ok(target)
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Running a newer download refreshes the copy that starts with the computer.
pub fn update_installed_copy() {
    if installed_exe().is_some_and(|exe| exe.exists()) {
        if copy_program().is_ok() {
            set_installed_version(env!("CARGO_PKG_VERSION"));
        }
    }
}

fn make_shortcut(target: &Path, link: &Path) -> windows::core::Result<()> {
    // SAFETY: ordinary COM use on one thread. Starting COM twice is harmless.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut.SetPath(&HSTRING::from(target))?;
        shortcut.SetDescription(w!("Open Companion Desktop"))?;
        shortcut.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)
    }
}

fn is_our_shell(value: &str) -> bool {
    value.to_ascii_lowercase().contains("companiondesktop.exe")
}

fn replaces_shell() -> bool {
    registry::text(WINLOGON, "Shell").is_some_and(|value| is_our_shell(&value))
}

/// Whether it is Companion, and not the normal desktop, that Windows starts.
pub fn starts_instead_of_desktop() -> bool {
    replaces_shell()
}

pub fn starts_with_computer() -> bool {
    replaces_shell() || registry::text(RUN, NAME).is_some()
}

/// Chooses how Companion starts. `instead_of_windows` makes Windows start it in
/// place of Explorer, for this user only.
pub fn set_starts_with_computer(on: bool, instead_of_windows: bool) -> Result<()> {
    if super::test_folder().is_some() {
        return if on { Err("This copy is only being tried out, so it can't start with the computer.".into()) } else { Ok(()) };
    }
    if on {
        install()?;
        let command = format!("\"{}\"", installed_exe().ok_or("I could not find your programs folder.")?.display());
        // Turned off in Task Manager earlier? The user has now asked for it again.
        registry::remove(STARTUP_APPROVED, NAME)?;
        if instead_of_windows {
            registry::set_text(WINLOGON, "Shell", &command)?;
            registry::remove(RUN, NAME)?;
        } else {
            registry::set_text(RUN, NAME, &command)?;
            stop_replacing_shell()?;
            skip_startup_wait();
        }
    } else {
        registry::remove(RUN, NAME)?;
        stop_replacing_shell()?;
        restore_startup_wait();
    }
    Ok(())
}

fn stop_replacing_shell() -> Result<()> {
    if replaces_shell() { registry::remove(WINLOGON, "Shell") } else { Ok(()) }
}

/// Windows 11 holds start-up apps back until the computer is quiet, which can
/// take minutes. Only values that are not already set are added, and noted.
fn skip_startup_wait() {
    for name in ["StartupDelayInMSec", "WaitForIdleState"] {
        if registry::number(SERIALIZE, name).is_none() && registry::set_number(SERIALIZE, name, 0).is_ok() {
            let _ = registry::set_number(OURS, name, 1);
        }
    }
}

fn restore_startup_wait() {
    for name in ["StartupDelayInMSec", "WaitForIdleState"] {
        if registry::number(OURS, name).is_some() {
            let _ = registry::remove(SERIALIZE, name);
            let _ = registry::remove(OURS, name);
        }
    }
}

fn taskbar_is_showing() -> bool {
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
    if taskbar_is_showing() {
        return Ok(());
    }
    let ours = registry::text(WINLOGON, "Shell").filter(|value| is_our_shell(value));
    if ours.is_some() {
        registry::remove(WINLOGON, "Shell")?;
    }
    let started = Command::new(windows_dir().join("explorer.exe")).spawn();
    let deadline = Instant::now() + Duration::from_secs(20);
    while started.is_ok() && !taskbar_is_showing() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    let showing = taskbar_is_showing();
    if let (true, Some(value)) = (showing, ours) {
        registry::set_text(WINLOGON, "Shell", &value)?;
    }
    if showing {
        Ok(())
    } else {
        Err("Windows is taking a long time to appear. Please restart the computer.".into())
    }
}

/// Removes the program and every setting it made. Letters and money records stay.
pub fn uninstall() -> Result<()> {
    if super::test_folder().is_some() {
        return Err("This copy is only being tried out, so there is nothing to remove.".into());
    }
    set_starts_with_computer(false, false)?;
    for link in shortcuts() {
        let _ = fs::remove_file(link);
    }
    registry::remove_key(UNINSTALL);
    registry::remove_key(OURS);
    show_windows_desktop()?;
    if let Some(folder) = installed_exe().and_then(|exe| exe.parent().map(Path::to_owned)) {
        // A program cannot delete itself, so a short command does it once we
        // close, which is when whoever is reading the last page has finished. It
        // stops at once if Companion has been put on the computer again.
        let _ = Command::new(super::system_exe("cmd.exe"))
            .raw_arg(format!(
                "/d /c \"for /l %i in (1,1,1800) do @(\"{ping}\" -n 2 127.0.0.1 >nul & (\"{reg}\" query \"HKCU\\{UNINSTALL}\" >nul 2>&1 && exit) & del /q \"{dir}\\CompanionDesktop.*\" >nul 2>&1 & if not exist \"{dir}\\{EXE}\" (rmdir \"{dir}\" & exit))\"",
                ping = super::system_exe("ping.exe").display(),
                reg = super::system_exe("reg.exe").display(),
                dir = folder.display()
            ))
            .creation_flags(CREATE_NO_WINDOW)
            .current_dir(windows_dir())
            .spawn();
    }
    Ok(())
}
