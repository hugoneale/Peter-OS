//! The internet, sound and brightness. Networks come from NetworkManager, sound
//! from WirePlumber or PulseAudio, and brightness from systemd. All of them are
//! part of Fedora Workstation.

use super::{command, devices::bus, on_path};
use crate::{Network, Online, Result};
use std::{
    collections::HashMap,
    fs,
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};
use zbus::{
    blocking::Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const NO_WIFI: &str = "This computer has no Wi-Fi of its own. It can use a cable instead.";

type Settings = HashMap<String, HashMap<String, OwnedValue>>;

fn at(path: &str, interface: &str) -> Option<Proxy<'static>> {
    let interface = if interface.is_empty() { NM.to_owned() } else { format!("{NM}.{interface}") };
    Proxy::new(bus()?, NM, path.to_owned(), interface).ok()
}

fn devices(kind: u32) -> Vec<String> {
    let all: Vec<OwnedObjectPath> = at(ROOT, "").and_then(|manager| manager.call("GetDevices", &()).ok()).unwrap_or_default();
    all.iter().map(|path| path.to_string()).filter(|path| at(path, "Device").and_then(|device| device.get_property::<u32>("DeviceType").ok()) == Some(kind)).collect()
}

fn state(device: &str) -> u32 {
    at(device, "Device").and_then(|device| device.get_property("State").ok()).unwrap_or(0)
}

const CABLE: u32 = 1;
const WIFI: u32 = 2;
const WORKING: u32 = 100;
const FAILED: u32 = 120;
/// It is waiting for a password that nobody will give it.
const NEEDS_PASSWORD: u32 = 60;

pub fn online() -> Online {
    let Some(manager) = at(ROOT, "") else { return Online::default() };
    let wifi = devices(WIFI);
    let here = wifi.iter().find(|device| state(device) == WORKING).and_then(|device| {
        let point: OwnedObjectPath = at(device, "Device.Wireless")?.get_property("ActiveAccessPoint").ok()?;
        name(&point)
    });
    let cable = devices(CABLE).iter().any(|device| state(device) == WORKING);
    // 4 is "everything answers". Where nothing checks, being joined has to do.
    let works = match manager.get_property::<u32>("Connectivity") {
        Ok(4) => true,
        Ok(0) | Err(_) => cable || here.is_some(),
        Ok(_) => false,
    };
    Online { cable, wifi: here, works, has_wifi: !wifi.is_empty(), wifi_on: manager.get_property("WirelessEnabled").unwrap_or(false) }
}

pub fn switch_wifi(on: bool) -> Result<()> {
    let set = at(ROOT, "").and_then(|manager| manager.set_property("WirelessEnabled", on).ok());
    set.ok_or_else(|| "I could not switch the Wi-Fi. Look for a switch or an aeroplane button on the computer.".into())
}

fn name(point: &OwnedObjectPath) -> Option<String> {
    let bytes: Vec<u8> = at(point.as_str(), "AccessPoint")?.get_property("Ssid").ok()?;
    let name = String::from_utf8_lossy(&bytes).trim_matches(['\0', ' ']).to_owned();
    (!name.is_empty()).then_some(name)
}

fn points(device: &str) -> Vec<OwnedObjectPath> {
    at(device, "Device.Wireless").and_then(|wifi| wifi.call("GetAllAccessPoints", &()).ok()).unwrap_or_default()
}

/// The networks that have been joined before, by name.
fn known() -> HashMap<String, OwnedObjectPath> {
    let list: Vec<OwnedObjectPath> = at(&format!("{ROOT}/Settings"), "Settings").and_then(|settings| settings.call("ListConnections", &()).ok()).unwrap_or_default();
    let named = |path: OwnedObjectPath| {
        let settings: Settings = at(path.as_str(), "Settings.Connection")?.call("GetSettings", &()).ok()?;
        let name = Vec::<u8>::try_from(settings.get("802-11-wireless")?.get("ssid")?.try_clone().ok()?).ok()?;
        Some((String::from_utf8_lossy(&name).into_owned(), path))
    };
    list.into_iter().filter_map(named).collect()
}

/// What is close by, strongest first. Looking again takes a few seconds, so call
/// it from another thread.
pub fn networks(look: bool) -> Result<Vec<Network>> {
    let device = devices(WIFI).into_iter().next().ok_or(NO_WIFI)?;
    let wifi = at(&device, "Device.Wireless").ok_or(NO_WIFI)?;
    if look {
        let before: i64 = wifi.get_property("LastScan").unwrap_or(0);
        // It refuses when it has only just looked, and then the list is fresh.
        if wifi.call::<_, _, ()>("RequestScan", &(HashMap::<&str, Value>::new(),)).is_ok() {
            let start = Instant::now();
            // Asked for afresh each time, because the first answer is kept.
            while start.elapsed() < Duration::from_secs(8) && at(&device, "Device.Wireless").and_then(|wifi| wifi.get_property("LastScan").ok()) == Some(before) {
                std::thread::sleep(Duration::from_millis(400));
            }
        }
    }
    let active: Option<OwnedObjectPath> = wifi.get_property("ActiveAccessPoint").ok();
    let here = active.and_then(|point| name(&point)).filter(|_| state(&device) == WORKING);
    let known = known();
    let mut found: Vec<Network> = Vec::new();
    for point in points(&device) {
        let (Some(name), Some(about)) = (name(&point), at(point.as_str(), "AccessPoint")) else { continue };
        let number = |what: &str| about.get_property::<u32>(what).unwrap_or(0);
        let keys = number("WpaFlags") | number("RsnFlags");
        let strength = about.get_property("Strength").unwrap_or(0);
        // A house may have several boxes with the same name.
        if let Some(same) = found.iter_mut().find(|network| network.name == name) {
            same.strength = same.strength.max(strength);
            continue;
        }
        found.push(Network {
            strength,
            needs_password: keys != 0 && keys & OPEN_BUT_SECRET == 0 || number("Flags") & 1 != 0,
            known: known.contains_key(&name),
            here: here.as_ref() == Some(&name),
            needs_helper: keys & BY_PERSON != 0 && keys & (BY_PASSWORD | BY_NEW_PASSWORD) == 0,
            name,
        });
    }
    found.sort_by_key(|network| (!network.here, !network.known, std::cmp::Reverse(network.strength)));
    Ok(found)
}

const BY_PASSWORD: u32 = 0x100;
const BY_PERSON: u32 = 0x200;
const BY_NEW_PASSWORD: u32 = 0x400;
/// Secret on the way, although nobody needs a password.
const OPEN_BUT_SECRET: u32 = 0x800;

/// Joins a network and waits until it works. Call it from another thread.
pub fn join_network(network: &Network, password: &str) -> Result<()> {
    let device = devices(WIFI).into_iter().next().ok_or(NO_WIFI)?;
    let failed = || format!("I could not join “{}”. Please try again, a little closer to the box if you can.", network.name);
    let wrong = || "That password did not work. It is usually on a sticker on the box, and capital letters matter.".to_owned();
    let manager = at(ROOT, "").ok_or_else(failed)?;
    let point = points(&device).into_iter().filter(|point| name(point).as_ref() == Some(&network.name)).max_by_key(|point| at(point.as_str(), "AccessPoint").and_then(|about| about.get_property::<u8>("Strength").ok())).ok_or_else(failed)?;
    let path = |path: &str| OwnedObjectPath::try_from(path.to_owned()).map_err(|_| failed());
    let old = known().remove(&network.name);
    let new = match old.clone().filter(|_| password.is_empty()) {
        Some(known) => {
            manager.call::<_, _, OwnedObjectPath>("ActivateConnection", &(known, path(&device)?, path("/")?)).map_err(|_| failed())?;
            None
        }
        None => {
            if network.needs_password && password.is_empty() {
                return Err("This one needs its password.".into());
            }
            let about = at(point.as_str(), "AccessPoint");
            let keys = about.map_or(0, |about| about.get_property::<u32>("RsnFlags").unwrap_or(0) | about.get_property::<u32>("WpaFlags").unwrap_or(0));
            let mut settings: HashMap<&str, HashMap<&str, Value>> = HashMap::new();
            settings.insert("connection", HashMap::from([("id", Value::from(network.name.as_str())), ("type", "802-11-wireless".into())]));
            if network.needs_password {
                let kind = if keys & BY_PASSWORD == 0 && keys & BY_NEW_PASSWORD != 0 { "sae" } else { "wpa-psk" };
                settings.insert("802-11-wireless-security", HashMap::from([("key-mgmt", Value::from(kind)), ("psk", password.into())]));
            }
            let (new, _): (OwnedObjectPath, OwnedObjectPath) = manager.call("AddAndActivateConnection", &(settings, path(&device)?, point)).map_err(|_| if network.needs_password { wrong() } else { failed() })?;
            Some(new)
        }
    };
    // A new password that did not work must not be tried again every day.
    let forget = |path: &OwnedObjectPath| {
        if let Some(settings) = at(path.as_str(), "Settings.Connection") {
            let _ = settings.call::<_, _, ()>("Delete", &());
        }
    };
    let start = Instant::now();
    std::thread::sleep(Duration::from_millis(300));
    while start.elapsed() < Duration::from_secs(40) {
        match state(&device) {
            WORKING => {
                // The one before it, with an old password, is not needed now.
                if let (Some(_), Some(old)) = (&new, &old) {
                    forget(old);
                }
                return Ok(());
            }
            FAILED | NEEDS_PASSWORD if start.elapsed() > Duration::from_secs(1) => break,
            _ => std::thread::sleep(Duration::from_millis(300)),
        }
    }
    if let Some(new) = &new {
        forget(new);
    }
    Err(if network.needs_password { wrong() } else { failed() })
}

pub fn forget_network(name: &str) -> Result<()> {
    let path = known().remove(name).ok_or("I did not know that network.")?;
    let gone = at(path.as_str(), "Settings.Connection").and_then(|settings| settings.call::<_, _, ()>("Delete", &()).ok());
    gone.ok_or_else(|| "I could not forget that network.".into())
}

// ---- Sound ------------------------------------------------------------------

fn said(program: &str, with: &[&str]) -> Option<String> {
    let out = command(program).args(with).env("LC_ALL", "C").stdout(Stdio::piped()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// How loud it is, from 0 to 100, and whether the sound is off.
pub fn volume() -> Option<(u8, bool)> {
    if on_path("wpctl") {
        return read_wpctl(&said("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?);
    }
    let loud = said("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])?;
    let percent = loud.split('/').find_map(|part| part.trim().strip_suffix('%'))?.parse::<u32>().ok()?;
    let off = said("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])?.contains("yes");
    Some((percent.min(100) as u8, off))
}

fn read_wpctl(words: &str) -> Option<(u8, bool)> {
    let level: f32 = words.split_whitespace().nth(1)?.parse().ok()?;
    Some(((level * 100.0).round().clamp(0.0, 100.0) as u8, words.contains("MUTED")))
}

pub fn set_volume(percent: u8, off: bool) -> Result<()> {
    // Louder than this only spoils the sound, and can hurt.
    let percent = percent.min(100);
    let (level, off) = (format!("{percent}%"), if off { "1" } else { "0" });
    let done = if on_path("wpctl") {
        said("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &level]).and_then(|_| said("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", off]))
    } else {
        said("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &level]).and_then(|_| said("pactl", &["set-sink-mute", "@DEFAULT_SINK@", off]))
    };
    done.map(|_| ()).ok_or_else(|| "I could not change the sound. Check that speakers or headphones are connected.".into())
}

// ---- Brightness -------------------------------------------------------------

fn backlight() -> Option<(String, u32, u32)> {
    let folder = fs::read_dir("/sys/class/backlight").ok()?.flatten().next()?.path();
    let number = |name: &str| fs::read_to_string(folder.join(name)).ok()?.trim().parse::<u32>().ok();
    Some((folder.file_name()?.to_string_lossy().into_owned(), number("brightness")?, number("max_brightness")?.max(1)))
}

/// How bright the screen is, from 0 to 100. Only for screens that are part of
/// the computer.
pub fn brightness() -> Option<u8> {
    let (_, now, most) = backlight()?;
    Some((u64::from(now) * 100 / u64::from(most)).min(100) as u8)
}

pub fn set_brightness(percent: u8) -> Result<()> {
    // Never so dark that nobody could find the way back.
    let set = || {
        let (name, _, most) = backlight()?;
        let level = (u64::from(most) * u64::from(percent.clamp(10, 100)) / 100) as u32;
        let session = Proxy::new(bus()?, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session").ok()?;
        session.call::<_, _, ()>("SetBrightness", &("backlight", name, level)).ok()
    };
    set().ok_or_else(|| "I could not change how bright the screen is. There may be buttons for it on the screen itself.".into())
}

/// Such as "Fedora Linux 43 (Workstation Edition)".
pub fn about_computer() -> String {
    let about = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = about.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="));
    name.map_or_else(|| "Linux".into(), |name| name.trim_matches('"').to_owned())
}

// ---- Video calls ------------------------------------------------------------

/// Which browser is here that can carry a video call. WebKitGTK, which draws
/// SafeSerf, is not built with that part.
fn caller() -> Option<&'static str> {
    ["firefox", "google-chrome", "chromium-browser", "chromium", "microsoft-edge"].into_iter().find(|name| on_path(name))
}

/// Other browsers for a website that does not work in SafeSerf, best first: the
/// name people know, and what starts it. Fedora comes with Firefox and without
/// Chrome, so there is nearly always one. Those with a dot are Flatpaks.
const OTHERS: [(&str, &str); 7] = [
    ("Chrome", "google-chrome"),
    ("Chrome", "google-chrome-stable"),
    ("Chrome", "com.google.Chrome"),
    ("Chromium", "chromium-browser"),
    ("Chromium", "chromium"),
    ("Edge", "microsoft-edge"),
    ("Firefox", "firefox"),
];

fn best_other(here: impl Fn(&str) -> bool) -> Option<(&'static str, &'static str)> {
    OTHERS.into_iter().find(|(_, program)| here(program))
}

fn is_here(program: &str) -> bool {
    if !program.contains('.') {
        return super::on_path(program);
    }
    let place = format!("flatpak/exports/bin/{program}");
    super::on_path("flatpak") && (std::path::Path::new("/var/lib").join(&place).exists() || super::xdg("XDG_DATA_HOME", ".local/share").join(place).exists())
}

/// The name of the browser that `open_in_other_browser` opens.
pub fn other_browser() -> Option<&'static str> {
    best_other(is_here).map(|(name, _)| name)
}

pub fn open_in_other_browser(address: &str) -> Result<()> {
    let (name, program) = best_other(is_here).ok_or("This needs Chrome, which is free. A helper can install it from Software.")?;
    if !super::is_safe_address(address) {
        return Err("That web address does not look right, so I have not opened it.".into());
    }
    let mut open = if program.contains('.') {
        let mut flatpak = command("flatpak");
        flatpak.args(["run", program]);
        flatpak
    } else {
        command(program)
    };
    open.arg(address);
    if super::launch(open) { Ok(()) } else { Err(format!("I could not open {name}.")) }
}

#[cfg(test)]
mod other_browsers {
    use super::*;

    #[test]
    fn chrome_comes_first_and_the_button_never_names_one_that_is_not_here() {
        let named = |here: &[&str]| best_other(|program| here.contains(&program)).map(|(name, _)| name);
        assert_eq!(named(&["firefox", "chromium", "google-chrome"]), Some("Chrome"));
        assert_eq!(named(&["firefox", "com.google.Chrome"]), Some("Chrome"));
        assert_eq!(named(&["firefox"]), Some("Firefox"));
        assert_eq!(named(&[]), None);
    }
}

pub fn can_call() -> bool {
    caller().is_some()
}

/// A video call that is open. It ends when this is dropped.
pub struct Call(std::process::Child);

impl Call {
    pub fn is_open(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }

    /// For asking what is playing in it, from another thread.
    pub fn id(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        // Asked first, so that the others see that it has ended.
        let _ = command("kill").arg(self.0.id().to_string()).status();
        for _ in 0..20 {
            if !self.is_open() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Opens a call on the whole screen, with the camera and microphone allowed. The
/// settings folder is only ever used for calls, so nothing else gets that.
pub fn open_call(address: &str, folder: &std::path::Path) -> Result<Call> {
    whole_screen(address, folder, true)
}

/// Opens television, films or music on the whole screen. SafeSerf's own engine
/// can't play what the big services lock. Has no camera or microphone, and its
/// own settings folder, so that people stay signed in.
pub fn open_show(address: &str, folder: &std::path::Path) -> Result<Call> {
    whole_screen(address, folder, false)
}

fn whole_screen(address: &str, folder: &std::path::Path, camera: bool) -> Result<Call> {
    let failed = || "I could not open that.".to_owned();
    let program = caller().ok_or("This needs Firefox, which is free. A helper can install it from Software.")?;
    if !address.starts_with("https://") {
        return Err(failed());
    }
    fs::create_dir_all(folder).map_err(|_| failed())?;
    let mut call = command(program);
    if program == "firefox" {
        const CHOICES: &str = r#"user_pref("media.autoplay.default", 0);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.sessionstore.resume_from_crash", false);
user_pref("browser.translations.automaticallyPopup", false);
"#;
        let more = if camera {
            "user_pref(\"media.navigator.permission.disabled\", true);\n"
        } else {
            "user_pref(\"media.navigator.enabled\", false);\nuser_pref(\"media.eme.enabled\", true);\nuser_pref(\"permissions.default.desktop-notification\", 2);\nuser_pref(\"permissions.default.geo\", 2);\n"
        };
        fs::write(folder.join("user.js"), format!("{CHOICES}{more}")).map_err(|_| failed())?;
        call.args(["--new-instance", "--profile"]).arg(folder).args(["--kiosk", address]);
    } else {
        call.arg(format!("--user-data-dir={}", folder.display())).args(["--no-first-run", "--no-default-browser-check", "--start-fullscreen"]).args(camera.then_some("--auto-accept-camera-and-microphone-capture")).arg(format!("--app={address}"));
    }
    call.spawn().map(Call).map_err(|_| failed())
}

/// The screen stays on until this is called again with `false`. Whatever draws
/// the desktop forgets the wish by itself if Companion is no longer there.
pub fn keep_awake(on: bool) {
    static ASKED: Mutex<Option<(zbus::blocking::Connection, u32)>> = Mutex::new(None);
    std::thread::spawn(move || {
        let Ok(mut asked) = ASKED.lock() else { return };
        let saver = |bus: &zbus::blocking::Connection| Proxy::new(bus, "org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver").ok();
        match (on, asked.take()) {
            (true, None) => {
                *asked = zbus::blocking::Connection::session().ok().and_then(|bus| {
                    let number: u32 = saver(&bus)?.call("Inhibit", &("Companion Desktop", "A film is playing")).ok()?;
                    Some((bus, number))
                });
            }
            (false, Some((bus, number))) => {
                let _ = saver(&bus).and_then(|saver| saver.call::<_, _, ()>("UnInhibit", &number).ok());
            }
            (_, same) => *asked = same,
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "changes the sound of the computer it runs on, and needs a sound server"]
    fn the_sound_is_changed() {
        set_volume(35, false).unwrap();
        assert_eq!(volume(), Some((35, false)));
        set_volume(35, true).unwrap();
        assert_eq!(volume(), Some((35, true)));
    }

    #[test]
    #[ignore = "opens the browser that is on the path"]
    fn a_call_opens_and_ends() {
        let folder = std::env::temp_dir().join(format!("companion-call-{}", std::process::id()));
        assert!(open_call("http://meet.google.com/a", &folder).is_err());
        let mut call = open_call("https://meet.google.com/a", &folder).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(call.is_open());
        drop(call);
        assert!(fs::read_to_string(folder.join("user.js")).unwrap().contains("permission.disabled"));
        drop(open_show("https://www.bbc.co.uk/sounds", &folder).unwrap());
        let choices = fs::read_to_string(folder.join("user.js")).unwrap();
        assert!(!choices.contains("permission.disabled") && choices.contains("media.navigator.enabled\", false"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_volume_is_read() {
        assert_eq!(read_wpctl("Volume: 0.45\n"), Some((45, false)));
        assert_eq!(read_wpctl("Volume: 1.20 [MUTED]\n"), Some((100, true)));
        assert_eq!(read_wpctl("oh"), None);
    }

    /// Run with a pretend NetworkManager: see `scripts/pretend-network.py`.
    #[test]
    #[ignore = "needs the pretend network"]
    fn a_network_is_found_joined_and_forgotten() {
        let found = networks(true).unwrap();
        println!("{found:#?}\n{:?}", online());
        let home = found.iter().find(|network| network.name == "Home Hub").unwrap();
        assert!(home.needs_password && !home.known);
        assert!(join_network(home, "").is_err());
        join_network(home, "correct horse").unwrap();
        assert_eq!(online().wifi.as_deref(), Some("Home Hub"));
        let again = networks(false).unwrap();
        assert!(again[0].here && again[0].known && again[0].name == "Home Hub");
        assert!(found.iter().any(|network| network.needs_helper) && found.iter().any(|network| !network.needs_password));
        forget_network("Home Hub").unwrap();
        assert!(networks(false).unwrap().iter().all(|network| !network.known));
        assert!(join_network(home, "wrong password").unwrap_err().contains("password"));
        assert!(networks(false).unwrap().iter().all(|network| !network.known), "a wrong one is not kept");
    }
}
