//! Fedora and other Linux desktops. Only ordinary desktop tools are used, each
//! started by name with fixed arguments and never through a shell.

mod devices;
mod around;
mod printers;
pub use around::*;
pub use devices::*;
pub use printers::*;

use crate::{Battery, Film, FilmDisc, Folders, Heard, NO_VLC, OfficeApp, Power, Result, VLC_FAILED, allow, is_safe_address};
use std::{
    env, fs,
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

/// The button that leaves Companion, and the same thing inside a sentence.
pub const LEAVE_BUTTON: &str = "Normal Desktop";
pub const NORMAL_DESKTOP: &str = "the normal desktop";
pub const BROWSER: &str = "your usual web browser";
pub const HOW_TO_REMOVE: &str = "You can turn it off again in Settings.";
/// Fedora has no built-in speech recognition, so this waits for a local model.
pub const CAN_LISTEN: bool = false;
/// A separate login session is planned. For now Companion opens over the desktop.
pub const CAN_REPLACE_DESKTOP: bool = false;
/// Here new versions come as a package, which needs an administrator.
pub const CAN_UPDATE: bool = false;

pub fn installed() -> Option<PathBuf> {
    None
}
pub fn is_installed_copy() -> bool {
    false
}
pub fn installed_version() -> Option<String> {
    None
}
pub fn set_installed_version(_: &str) {}
pub fn starts_instead_of_desktop() -> bool {
    false
}

const APP: &str = "companion-desktop";
const ICON: &[u8] = include_bytes!("../../../assets/icon.png");
const WAYLAND: &str = "WAYLAND_DISPLAY";
const SAVED_WAYLAND: &str = "COMPANION_WAYLAND_DISPLAY";

fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn xdg(name: &str, otherwise: &str) -> PathBuf {
    env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(|| home().join(otherwise))
}

pub fn data_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join(APP)
}

pub fn folders() -> Folders {
    let list = fs::read_to_string(xdg("XDG_CONFIG_HOME", ".config").join("user-dirs.dirs")).unwrap_or_default();
    let folder = |key: &str, otherwise: &str| Some(user_folder(&list, key, &home()).unwrap_or_else(|| home().join(otherwise)));
    Folders {
        documents: folder("DOCUMENTS", "Documents"),
        pictures: folder("PICTURES", "Pictures"),
        downloads: folder("DOWNLOAD", "Downloads"),
        desktop: folder("DESKTOP", "Desktop"),
        music: folder("MUSIC", "Music"),
        films: folder("VIDEOS", "Videos"),
        also: Some(also),
    }
}

/// A Windows disk that is open here, on a computer that has both: the folders of
/// whoever uses it. Sticks and backup drives have their own page.
fn also() -> Vec<PathBuf> {
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    // A space in a name is written as \040.
    let disks = mounts.lines().filter_map(|line| Some(line.split(' ').nth(1)?.replace("\\040", " "))).filter(|at| at != "/");
    disks.map(PathBuf::from).filter(|disk| disk.join("Windows/System32").is_dir()).flat_map(|disk| windows_people(&disk)).collect()
}

fn windows_people(disk: &Path) -> Vec<PathBuf> {
    let people = fs::read_dir(disk.join("Users")).into_iter().flatten().flatten();
    people.filter(|person| !person.file_name().to_string_lossy().starts_with("Default") && person.file_type().is_ok_and(|kind| kind.is_dir())).flat_map(|person| crate::familiar_in(&person.path())).collect()
}

/// Other people's files are only mentioned on Windows, where it is a common puzzle.
pub fn other_people() -> Vec<String> {
    Vec::new()
}

/// The folders to begin at, when choosing one.
pub fn beginnings() -> Vec<PathBuf> {
    let mut all = vec![home()];
    all.extend(["/mnt", "/media", "/srv"].map(PathBuf::from).into_iter().filter(|path| fs::read_dir(path).is_ok_and(|mut inside| inside.next().is_some())));
    all.extend(env::var_os("USER").map(|name| Path::new("/run/media").join(name)).filter(|path| path.is_dir()));
    all
}

/// Only Windows keeps small pictures for us.
pub fn small_picture(_: &Path, _: u32) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/// Reads a line such as `XDG_PICTURES_DIR="$HOME/Pictures"`. A folder set to the
/// home folder itself means "none", and would list everything, so it is ignored.
fn user_folder(list: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let start = format!("XDG_{key}_DIR=\"");
    let value = list.lines().find_map(|line| line.trim().strip_prefix(&start)?.strip_suffix('"'))?;
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

// ---- Installing and starting at sign-in ------------------------------------

/// The copy that should start with the computer. One installed from the Fedora
/// package is used where it is. Otherwise a copy goes in the user's own folder.
fn installed_exe() -> PathBuf {
    let system = Path::new("/usr/bin").join(APP);
    if system.exists() { system } else { home().join(".local/bin").join(APP) }
}

fn entry(exe: &Path, autostart: bool) -> String {
    // Quoting rules from the Desktop Entry specification.
    let mut path = String::new();
    for c in exe.to_string_lossy().chars() {
        if "\"`$\\".contains(c) {
            path.push_str("\\\\");
        }
        path.push(c);
        if c == '%' {
            path.push('%');
        }
    }
    let extra = if autostart { "X-GNOME-Autostart-enabled=true\n" } else { "Categories=Utility;Accessibility;\n" };
    format!(
        "[Desktop Entry]\nType=Application\nName=Companion Desktop\nComment=A calm, simple way to use this computer\n\
         Exec=\"{path}\"\nIcon={APP}\nTerminal=false\nStartupWMClass=CompanionDesktop\n{extra}"
    )
}

fn autostart_file() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("autostart").join(format!("{APP}.desktop"))
}

fn menu_file() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("applications").join(format!("{APP}.desktop"))
}

fn icon_file() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join(format!("icons/hicolor/256x256/apps/{APP}.png"))
}

fn write(path: &Path, data: &[u8]) -> Result<()> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, data))
        .map_err(|_| "I could not save that. The disk may be full.".to_owned())
}

pub fn install() -> Result<()> {
    if installed_exe().starts_with("/usr") {
        return Ok(());
    }
    copy_program()?;
    write(&icon_file(), ICON)?;
    write(&menu_file(), entry(&installed_exe(), false).as_bytes())
}

fn copy_program() -> Result<()> {
    let failed = |_| "I could not copy Companion to this computer.".to_owned();
    let (from, to) = (env::current_exe().map_err(failed)?, installed_exe());
    if from.canonicalize().ok() == to.canonicalize().ok() {
        return Ok(());
    }
    fs::create_dir_all(to.parent().expect("has a folder")).map_err(failed)?;
    // Renaming over a running program is safe on Linux. Writing over it is not.
    let incoming = to.with_extension("new");
    fs::copy(from, &incoming).map_err(failed)?;
    fs::rename(incoming, to).map_err(failed)
}

/// Running a newer build refreshes the copy that starts with the computer.
pub fn update_installed_copy() {
    let exe = installed_exe();
    if !exe.starts_with("/usr") && exe.exists() {
        let _ = copy_program();
    }
}

pub fn starts_with_computer() -> bool {
    fs::read_to_string(autostart_file()).is_ok_and(|text| {
        !text.lines().any(|line| matches!(line.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false"))
    })
}

pub fn set_starts_with_computer(on: bool, _: bool) -> Result<()> {
    if on {
        install()?;
        return write(&autostart_file(), entry(&installed_exe(), true).as_bytes());
    }
    match fs::remove_file(autostart_file()) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err("I could not change that setting.".into()),
        _ => Ok(()),
    }
}

/// Removes what Companion added. Letters and money records stay.
pub fn uninstall() -> Result<()> {
    set_starts_with_computer(false, false)?;
    for file in [menu_file(), icon_file(), home().join(".local/bin").join(APP)] {
        let _ = fs::remove_file(file);
    }
    Ok(())
}

// ---- The screen ------------------------------------------------------------

/// The desktop is always there underneath, so closing Companion shows it.
pub fn show_windows_desktop() -> Result<()> {
    Ok(())
}

pub fn rescue_key_held() -> bool {
    false
}

/// Wayland does not let an app keep a small window on top, which the Home button
/// needs. So Companion itself uses the X11 support that Fedora includes.
pub fn prepare_screen(command: &mut Command) {
    if let (Some(wayland), true) = (env::var_os(WAYLAND), can_float_windows()) {
        command.env(SAVED_WAYLAND, wayland).env_remove(WAYLAND);
    }
}

/// False once the user has signed out, when closing is not a fault.
pub fn desktop_is_running() -> bool {
    if let Some(number) = env::var("DISPLAY").ok().as_deref().and_then(local_display) {
        return UnixStream::connect(format!("/tmp/.X11-unix/X{number}")).is_ok();
    }
    match env::var_os(WAYLAND) {
        Some(name) => {
            let folder = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default();
            UnixStream::connect(folder.join(name)).is_ok()
        }
        // Somewhere unusual, such as a remote display. Assume it is fine.
        None => true,
    }
}

/// The number in ":0" or ":1.0". Remote displays give None.
fn local_display(display: &str) -> Option<u32> {
    display.strip_prefix(':')?.split('.').next()?.parse().ok()
}

pub fn can_float_windows() -> bool {
    env::var_os("DISPLAY").is_some_and(|display| !display.is_empty())
}

/// Other apps get the normal display settings back.
fn command(name: &str) -> Command {
    let mut command = Command::new(name);
    if let Some(wayland) = env::var_os(SAVED_WAYLAND) {
        command.env(WAYLAND, wayland).env_remove(SAVED_WAYLAND);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

fn runtime_file(end: &str) -> PathBuf {
    // Without a private runtime folder, our own data folder is just as private.
    let folder = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|path| path.is_dir());
    let folder = folder.unwrap_or_else(|| {
        let folder = data_dir();
        let _ = fs::create_dir_all(&folder);
        folder
    });
    folder.join(format!("{APP}.{end}"))
}

/// True for the first copy. The lock ends by itself when we close.
pub fn only_copy_running() -> bool {
    static LOCK: OnceLock<fs::File> = OnceLock::new();
    let Ok(file) = fs::File::create(runtime_file("lock")) else { return true };
    let first = !matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock));
    if first {
        let _ = LOCK.set(file);
    }
    first
}

/// Asks the copy that is already running to come to the front.
pub fn bring_to_front() {
    let _ = UnixStream::connect(runtime_file("socket"));
}

pub fn when_called_back(called: impl Fn() + Send + 'static) {
    if cfg!(debug_assertions) && env::var_os("CARGO_MANIFEST_DIR").is_some() {
        // Tests open many copies at once and must not take over a real one.
        return;
    }
    let path = runtime_file("socket");
    let _ = fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(path) else { return };
    thread::spawn(move || listener.incoming().flatten().for_each(|_| called()));
}

pub fn show_message(title: &str, text: &str) {
    eprintln!("{title}: {text}");
    let title = format!("--title={title}");
    let shown = command("zenity").args(["--info", "--no-markup", "--width=460", &title]).arg(format!("--text={text}")).status();
    if shown.is_err() {
        let _ = command("kdialog").args([&title, "--msgbox", text]).status();
    }
}

// ---- Files and apps --------------------------------------------------------

/// Starts an app and notices if it fails straight away. The app is left running.
fn launch(mut command: Command) -> bool {
    let Ok(mut child) = command.spawn() else { return false };
    let deadline = Instant::now() + Duration::from_millis(700);
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return status.success();
        }
        thread::sleep(Duration::from_millis(20));
    }
    thread::spawn(move || child.wait());
    true
}

pub fn open_file(path: &Path) -> Result<()> {
    allow(path)?;
    let mut open = command("xdg-open");
    open.arg(path);
    if launch(open) { Ok(()) } else { Err("I could not find an app that opens this file.".into()) }
}

/// Whether there is a program for film discs, most of which are locked.
pub fn has_vlc() -> bool {
    on_path("vlc")
}

pub fn play_film_disc(kind: FilmDisc, root: &Path) -> Result<Film> {
    if !has_vlc() {
        return Err(NO_VLC.into());
    }
    let mut vlc = command("vlc");
    vlc.args(kind.for_vlc(root));
    vlc.spawn().map(Film).map_err(|_| VLC_FAILED.into())
}

/// Shows a file that has just been saved, in the usual files program.
pub fn show_in_folder(path: &Path) -> Result<()> {
    let mut open = command("xdg-open");
    open.arg(path.parent().unwrap_or(path));
    if launch(open) { Ok(()) } else { Err("I could not open the folder.".into()) }
}

pub fn open_web(address: &str) -> Result<()> {
    if !is_safe_address(address) {
        return Err("That web address does not look right, so I have not opened it.".into());
    }
    let mut open = command("xdg-open");
    open.arg(address);
    if launch(open) { Ok(()) } else { Err("I could not open the internet browser.".into()) }
}

fn on_path(name: &str) -> bool {
    env::var_os("PATH").is_some_and(|path| env::split_paths(&path).any(|folder| folder.join(name).is_file()))
}

const FLATPAK_OFFICE: &str = "org.libreoffice.LibreOffice";

fn has_flatpak_office() -> bool {
    let place = format!("flatpak/exports/bin/{FLATPAK_OFFICE}");
    on_path("flatpak")
        && (Path::new("/var/lib").join(&place).exists() || xdg("XDG_DATA_HOME", ".local/share").join(place).exists())
}

pub fn has_office(_: OfficeApp) -> bool {
    on_path("libreoffice") || has_flatpak_office()
}

/// Whether letters and spreadsheets can be turned into pages to look at.
pub fn can_make_pdf() -> bool {
    on_path("soffice") || on_path("libreoffice")
}

/// Turns a letter, spreadsheet or slides into a PDF inside `folder`, without
/// showing anything. This can take half a minute the first time.
pub fn to_pdf(path: &Path, folder: &Path) -> Option<PathBuf> {
    allow(path).ok()?;
    let own = folder.join("office");
    let mut make = command(if on_path("soffice") { "soffice" } else { "libreoffice" });
    // Its own settings folder, so an open LibreOffice does not get in the way.
    // Nothing in the document may run.
    make.arg(format!("-env:UserInstallation=file://{}", own.to_str()?.replace(' ', "%20")));
    make.args(["--headless", "--norestore", "--nolockcheck", "--convert-to", "pdf", "--outdir"]).arg(folder);
    let mut child = make.arg(std::path::absolute(path).ok()?).spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(90);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let made = folder.join(path.file_stem()?).with_extension("pdf");
    made.exists().then_some(made)
}

pub fn open_office(app: OfficeApp) -> Result<()> {
    let part = match app {
        OfficeApp::Word => "--writer",
        OfficeApp::Excel => "--calc",
        OfficeApp::PowerPoint => "--impress",
    };
    let mut office = if on_path("libreoffice") {
        command("libreoffice")
    } else if has_flatpak_office() {
        let mut flatpak = command("flatpak");
        flatpak.args(["run", FLATPAK_OFFICE]);
        flatpak
    } else {
        return Err(format!("{} is not installed on this computer.", app.name()));
    };
    office.arg(part);
    if launch(office) { Ok(()) } else { Err(format!("I could not open {}.", app.name())) }
}

pub fn power(action: Power) -> Result<()> {
    let verb = match action {
        Power::TurnOff => "poweroff",
        Power::Restart => "reboot",
    };
    // An update or a file being saved can ask the computer to wait.
    match command("systemctl").args([verb, "--check-inhibitors=yes"]).status() {
        Ok(status) if status.success() => Ok(()),
        _ => Err("The computer is busy and would not turn off. Please try again in a minute.".into()),
    }
}

pub fn battery() -> Option<Battery> {
    read_battery(Path::new("/sys/class/power_supply"))
}

fn read_battery(folder: &Path) -> Option<Battery> {
    let read = |path: PathBuf| fs::read_to_string(path).map(|text| text.trim().to_owned()).unwrap_or_default();
    fs::read_dir(folder).ok()?.flatten().find_map(|supply| {
        let path = supply.path();
        // Mice and headphones also report batteries, marked as "Device".
        if read(path.join("type")) != "Battery" || read(path.join("scope")) == "Device" {
            return None;
        }
        Some(Battery {
            percent: read(path.join("capacity")).parse().ok().filter(|percent| *percent <= 100)?,
            charging: read(path.join("status")) != "Discharging",
        })
    })
}

// ---- Speech ----------------------------------------------------------------

/// Speaks through Speech Dispatcher, the same service Fedora's screen reader uses.
#[derive(Default)]
pub struct Voice(Mutex<Option<Child>>);

impl Voice {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn say(&self, text: &str, rate: i32) {
        self.stop();
        let rate = (rate.clamp(-10, 10) * 10).to_string();
        // After "--" the words can never be mistaken for an option.
        let Ok(child) = command("spd-say").args(["--wait", "--rate", &rate, "--"]).arg(text).spawn() else { return };
        *self.0.lock().unwrap() = Some(child);
    }

    pub fn stop(&self) {
        if let Some(mut child) = self.0.lock().unwrap().take() {
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = command("spd-say").arg("--stop").spawn().map(|mut c| thread::spawn(move || c.wait()));
            }
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.0.lock().unwrap().as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }
}

pub struct Listener;

impl Listener {
    pub fn start(_: impl Fn() + Send + 'static) -> Self {
        Self
    }
    pub fn poll(&self) -> Option<Heard> {
        Some(Heard::Unavailable("I can't listen on this computer yet. Please type instead.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_folders_on_a_windows_disk() {
        let disk = tempfile::tempdir().unwrap();
        for folder in ["Users/Peter/Documents", "Users/Peter/OneDrive", "Users/Peter/AppData", "Users/Default/Documents"] {
            fs::create_dir_all(disk.path().join(folder)).unwrap();
        }
        let mut found = windows_people(disk.path());
        found.sort_unstable();
        assert_eq!(found, ["Users/Peter/Documents", "Users/Peter/OneDrive"].map(|folder| disk.path().join(folder)));
    }

    #[test]
    fn reads_the_folders_the_user_chose() {
        let list = "# comment\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\nXDG_DOCUMENTS_DIR=\"/data/docs\"\nXDG_DESKTOP_DIR=\"$HOME/\"\n";
        let home = Path::new("/home/m");
        assert_eq!(user_folder(list, "PICTURES", home), Some("/home/m/Bilder".into()));
        assert_eq!(user_folder(list, "DOCUMENTS", home), Some("/data/docs".into()));
        assert_eq!(user_folder(list, "DESKTOP", home), None);
        assert_eq!(user_folder(list, "DOWNLOAD", home), None);
    }

    #[test]
    fn reads_the_display_number() {
        assert_eq!(local_display(":0"), Some(0));
        assert_eq!(local_display(":12.0"), Some(12));
        assert_eq!(local_display("elsewhere:0"), None);
    }

    #[test]
    fn a_mouse_is_not_the_computers_battery() {
        let dir = env::temp_dir().join(format!("companion-battery-{}", std::process::id()));
        let supply = |name: &str, files: &[(&str, &str)]| {
            fs::create_dir_all(dir.join(name)).unwrap();
            files.iter().for_each(|(file, text)| fs::write(dir.join(name).join(file), text).unwrap());
        };
        supply("mouse", &[("type", "Battery\n"), ("scope", "Device\n"), ("capacity", "5\n")]);
        supply("AC", &[("type", "Mains\n")]);
        assert_eq!(read_battery(&dir), None);
        supply("BAT0", &[("type", "Battery\n"), ("capacity", "80\n"), ("status", "Discharging\n")]);
        assert_eq!(read_battery(&dir), Some(Battery { percent: 80, charging: false }));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unusual_folder_names_are_quoted() {
        assert!(entry(Path::new("/home/a b/100%/$x"), true).contains("Exec=\"/home/a b/100%%/\\\\$x\"\n"));
    }
}
