//! Everything Companion Desktop asks of the operating system. The rest of the
//! program never calls Windows directly, and there is no general way to run a
//! command from here: each function does one named thing.

pub mod portable;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
pub use self::linux::*;

use std::path::PathBuf;

/// A wireless network that is close enough to use.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Network {
    pub name: String,
    /// From 0 to 100.
    pub strength: u8,
    pub needs_password: bool,
    /// Joined before, so the computer has its password.
    pub known: bool,
    /// The one being used.
    pub here: bool,
    /// Used by offices and universities, and set up by whoever runs it.
    pub needs_helper: bool,
}

/// What setup looks at before it puts Companion on a computer.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Computer {
    /// Whose account Companion would be for.
    pub account: String,
    /// Whose desktop it is. Empty when that can't be told.
    pub signed_in: String,
    pub new_enough: bool,
    pub free: Option<u64>,
    /// The version that is here already.
    pub installed: Option<String>,
    /// A screen reader is on, so nothing else should talk.
    pub screen_reader: bool,
    pub strong_contrast: bool,
}

/// How this computer reaches the internet.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Online {
    pub cable: bool,
    pub wifi: Option<String>,
    /// It is joined to something, and the internet answers.
    pub works: bool,
    pub has_wifi: bool,
    pub wifi_on: bool,
}

/// What a helper has to know before Companion takes the place of the desktop.
pub const BEFORE_INSTEAD: &str = "For a helper to choose. The normal desktop, Start menu and taskbar will not open, and nor will messages from other apps. Set up the internet, the printer and any other apps first. To get normal Windows back, press Normal Windows, or press Ctrl, Alt and Home together. If Companion ever fails, normal Windows comes back by itself.";

/// A key that changes the sound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pressed {
    Louder,
    Quieter,
    Mute,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    TurnOff,
    Restart,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Folders {
    pub documents: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub desktop: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub films: Option<PathBuf>,
    /// Finds anywhere else that the user's own files may be. It may have to wake
    /// a disk, so it is not for the thread that draws the screen.
    pub also: Option<fn() -> Vec<PathBuf>>,
}

/// What people call the folders they keep their things in.
fn is_familiar(name: &str) -> bool {
    const NAMES: [&str; 17] = ["documents", "my documents", "pictures", "my pictures", "photos", "photographs", "my photos", "music", "my music", "videos", "my videos", "films", "movies", "downloads", "desktop", "scans", "letters"];
    let name = name.trim().to_lowercase();
    NAMES.contains(&name.as_str()) || name.starts_with("onedrive")
}

/// The folders straight inside one that sound like somebody's own things.
fn familiar_in(folder: &std::path::Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|entry| is_familiar(&entry.file_name().to_string_lossy()) && entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect()
}

impl Folders {
    pub fn all(&self) -> Vec<PathBuf> {
        [&self.documents, &self.pictures, &self.downloads, &self.desktop, &self.music, &self.films]
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceKind {
    Stick,
    Drive,
    Card,
    Camera,
    Phone,
    Disc,
    MusicDisc,
    Headphones,
    Keyboard,
    Mouse,
    Other,
}

impl DeviceKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stick => "USB stick",
            Self::Drive => "External drive",
            Self::Card => "Memory card",
            Self::Camera => "Camera",
            Self::Phone => "Phone",
            Self::Disc => "Disc",
            Self::MusicDisc => "Music disc",
            Self::Headphones => "Headphones or speaker",
            Self::Keyboard => "Keyboard",
            Self::Mouse => "Mouse",
            Self::Other => "Device",
        }
    }

    /// Whether it holds files.
    pub fn is_storage(self) -> bool {
        !matches!(self, Self::Headphones | Self::Keyboard | Self::Mouse | Self::Other)
    }
}

/// Something plugged in, or joined without a wire.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Device {
    /// Only means something to this crate.
    pub id: String,
    pub kind: DeviceKind,
    pub name: String,
    /// Where its files are, once it is open.
    pub place: Option<PathBuf>,
    pub size: Option<u64>,
    pub free: Option<u64>,
    /// Stays the same each time this drive is plugged in.
    pub drive: Option<String>,
    pub read_only: bool,
    pub wireless: bool,
    /// For wireless devices: joined to this computer before, and in use now.
    pub known: bool,
    pub connected: bool,
    pub battery: Option<u8>,
    /// Why its files can't be opened, in plain words.
    pub trouble: Option<String>,
}

impl Device {
    fn new(id: impl Into<String>, kind: DeviceKind, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind,
            name: name.into(),
            place: None,
            size: None,
            free: None,
            drive: None,
            read_only: false,
            wireless: false,
            known: true,
            connected: true,
            battery: None,
            trouble: None,
        }
    }
}

/// One song on a music disc, or one film on a film disc.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DiscSong {
    /// What the player is told to open. It is not always a real file.
    pub path: PathBuf,
    pub title: String,
    pub by: String,
    pub seconds: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DiscMusic {
    /// Empty when the disc does not say, as most do not.
    pub title: String,
    pub by: String,
    pub songs: Vec<DiscSong>,
}

/// A disc made for a television player.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilmDisc {
    Dvd,
    BluRay,
}

impl FilmDisc {
    /// What is on the disc that is open here, if it is one of these.
    pub fn at(root: &std::path::Path) -> Option<Self> {
        [("VIDEO_TS", Self::Dvd), ("BDMV", Self::BluRay)].into_iter().find(|(folder, _)| root.join(folder).is_dir()).map(|(_, kind)| kind)
    }

    /// What VLC is asked for. It stops at the end, and leaves the screen as it was.
    fn for_vlc(self, root: &std::path::Path) -> [String; 4] {
        let kind = if self == Self::Dvd { "dvd" } else { "bluray" };
        let place = root.to_string_lossy().replace('\\', "/");
        // Only what every VLC knows, because it will not start with anything else.
        ["--fullscreen".into(), "--play-and-exit".into(), "--no-video-title-show".into(), format!("{kind}:///{}", place.trim_start_matches('/'))]
    }
}

/// The films on a disc that is open here, when Companion can play them itself.
/// `None` when the disc is locked, or can't be read. This can take some seconds.
pub fn disc_films(root: &std::path::Path, name: &str) -> Option<DiscMusic> {
    let films = companion_disc::film::films(root).ok()?;
    let one = films.len() == 1;
    let songs = films.into_iter().enumerate().map(|(index, film)| DiscSong {
        path: film.path,
        title: if one { name.replace('_', " ") } else { format!("Film {}", index + 1) },
        by: String::new(),
        seconds: film.seconds as u32,
    });
    Some(DiscMusic { songs: songs.collect(), ..DiscMusic::default() })
}

/// VLC, while it plays a film disc.
pub struct Film(std::process::Child);

impl Film {
    pub fn is_on(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }

    /// Nothing is lost by this, as VLC only reads.
    pub fn stop(mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

const NO_VLC: &str = "VLC, the free program that plays film discs, is not on this computer.";
const VLC_FAILED: &str = "VLC did not start. Please try again, or ask a helper to look at it.";

const UNREADABLE_DISC: &str = "I could not read the music on this disc. Try wiping it with a soft cloth.";

/// What a wireless device needs before it will join.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum JoinStep {
    /// Type this on the new keyboard, then press Enter on it.
    TypeCode(String),
    /// Is the same number showing on the other device?
    SameCode(String),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Printer {
    /// Only means something to this crate.
    pub id: String,
    pub name: String,
    /// The make and model, if it says.
    pub make: String,
    pub usual: bool,
    pub ready: bool,
    /// How it is, in plain words.
    pub note: String,
    pub colour: bool,
    pub both_sides: bool,
}

pub struct PrintJob {
    pub printer: String,
    pub title: String,
    pub copies: u32,
    pub both_sides: bool,
    pub colour: bool,
}

/// The same pages twice: as a PDF file, and as pictures for computers that
/// can't print a PDF by themselves.
pub struct Paper<'a> {
    pub file: &'a std::path::Path,
    pub pages: usize,
    /// Draws one page this many dots across: its width, height and colours.
    pub draw: &'a dyn Fn(usize, u32) -> Option<(u32, u32, Vec<u8>)>,
}

/// A picture turned a quarter, for a page that is on its side.
#[cfg(any(windows, test))]
fn turned(width: u32, height: u32, colours: &[u8]) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    (0..width).flat_map(|x| (0..height).rev().flat_map(move |y| &colours[(y * width + x) * 3..][..3])).copied().collect()
}

// ---- What Windows says, made sense of -------------------------------------
// Kept here so that it is tested on every computer.

/// One line of what the Wi-Fi heard. A network can be heard several times.
#[cfg(any(windows, test))]
struct Sighting {
    name: String,
    strength: u8,
    /// Windows' own number for how it is locked.
    lock: i32,
    secured: bool,
    known: bool,
    here: bool,
}

/// Locks used by offices and universities: WPA, WPA2 and WPA3 "Enterprise".
#[cfg(any(windows, test))]
const BY_PERSON: [i32; 4] = [3, 6, 8, 11];
/// Secret on the way, although nobody needs a password.
#[cfg(any(windows, test))]
const OPEN_BUT_SECRET: i32 = 10;

/// One line for each name: the one in use first, then those joined before, then the strongest.
#[cfg(any(windows, test))]
fn merged_networks(heard: Vec<Sighting>) -> Vec<Network> {
    let mut found: Vec<Network> = Vec::new();
    for one in heard.into_iter().filter(|one| !one.name.is_empty()) {
        let needs_password = one.secured && one.lock != OPEN_BUT_SECRET && !BY_PERSON.contains(&one.lock);
        let needs_helper = BY_PERSON.contains(&one.lock);
        // A house may have several boxes with the same name.
        if let Some(same) = found.iter_mut().find(|network| network.name == one.name) {
            same.strength = same.strength.max(one.strength);
            same.known |= one.known;
            same.here |= one.here;
            same.needs_password |= needs_password;
            same.needs_helper &= needs_helper;
            continue;
        }
        found.push(Network { name: one.name, strength: one.strength, needs_password, known: one.known, here: one.here, needs_helper });
    }
    found.sort_by_key(|network| (!network.here, !network.known, std::cmp::Reverse(network.strength)));
    found
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lock {
    Open,
    OpenButSecret,
    Wpa,
    Wpa2,
    Wpa3,
}

/// The lock to write down for a network, from every way it was heard. WPA3 is
/// only used when there is nothing older, as not every Wi-Fi card manages it.
#[cfg(any(windows, test))]
fn lock_for(heard: &[(i32, bool)]) -> Lock {
    let has = |lock: i32| heard.contains(&(lock, true));
    match () {
        () if has(7) => Lock::Wpa2,
        () if has(4) => Lock::Wpa,
        () if has(9) => Lock::Wpa3,
        () if has(OPEN_BUT_SECRET) => Lock::OpenButSecret,
        () => Lock::Open,
    }
}

/// What Windows is told about a network before joining it.
#[cfg(any(windows, test))]
fn wifi_profile(name: &str, ssid: &[u8], lock: Lock, password: &str) -> String {
    let safe = |words: &str| {
        words.chars().filter(|c| !c.is_control()).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
    };
    let (name, hex) = (safe(name), ssid.iter().map(|byte| format!("{byte:02X}")).collect::<String>());
    let (lock, secret) = match lock {
        Lock::Open => ("open", "none"),
        Lock::OpenButSecret => ("OWE", "AES"),
        Lock::Wpa => ("WPAPSK", "TKIP"),
        Lock::Wpa2 => ("WPA2PSK", "AES"),
        Lock::Wpa3 => ("WPA3SAE", "AES"),
    };
    // Sixty-four of these is the key itself, not words that make one.
    let kind = if password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit()) { "networkKey" } else { "passPhrase" };
    let key = if matches!(lock, "open" | "OWE") {
        String::new()
    } else {
        format!("<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", safe(password))
    };
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name><SSIDConfig><SSID><hex>{hex}</hex><name>{name}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{lock}</authentication><encryption>{secret}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"
    )
}

/// Such as "Windows 11 Home 26H2". The product name still says 10 on Windows 11,
/// so the build number decides.
#[cfg(any(windows, test))]
fn windows_name(product: &str, build: &str, version: &str) -> String {
    let product = if product.is_empty() { "Windows" } else { product };
    let product = if build.parse::<u32>().is_ok_and(|build| build >= 22000) { product.replacen("Windows 10", "Windows 11", 1) } else { product.to_owned() };
    format!("{product} {version}").trim().to_owned()
}

/// What a wireless device is, from the numbers it gives for itself. Older ones
/// give a class and a smaller class, and low energy ones a category.
#[cfg(any(windows, test))]
fn wireless_kind(class: u16, smaller: u16, category: u16, sub: u16) -> DeviceKind {
    match (class, category) {
        // Sound and pictures.
        (4, _) | (_, 0x21 | 0x25) => DeviceKind::Headphones,
        // Things held in the hand, which say whether they have keys or point.
        (5, _) if smaller & 0x10 != 0 => DeviceKind::Keyboard,
        (5, _) if smaller & 0x20 != 0 => DeviceKind::Mouse,
        (_, 0x0f) if sub == 1 => DeviceKind::Keyboard,
        (_, 0x0f) if matches!(sub, 2 | 5) => DeviceKind::Mouse,
        _ => DeviceKind::Other,
    }
}

/// How bright, from 0 to 100, on a screen that counts from `least` to `most`.
#[cfg(any(windows, test))]
fn to_percent(least: u32, now: u32, most: u32) -> u8 {
    let range = most.saturating_sub(least).max(1);
    ((u64::from(now.saturating_sub(least)) * 100 + u64::from(range) / 2) / u64::from(range)).min(100) as u8
}

#[cfg(any(windows, test))]
fn from_percent(least: u32, percent: u8, most: u32) -> u32 {
    least + ((u64::from(most.saturating_sub(least)) * u64::from(percent.min(100)) + 50) / 100) as u32
}

/// What the microphone heard.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Heard {
    /// Listening has begun.
    Ready,
    Words(String),
    /// Listening ended without hearing anything.
    Nothing,
    /// Speech cannot be used on this computer, with a plain reason.
    Unavailable(String),
}

/// What a programme that is open on the whole screen is doing. Times in seconds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Showing {
    pub playing: bool,
    pub at: f64,
    /// 0 when it is not known, such as for a channel as it goes out.
    pub length: f64,
    pub can_skip: bool,
}

/// What may be asked of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Play,
    Pause,
    /// This many seconds on, or back.
    Skip(f64),
}

/// Errors are written to be shown to the user as they are.
pub type Result<T> = std::result::Result<T, String>;

/// Only familiar file types are ever handed to another app.
fn allow(path: &std::path::Path) -> Result<()> {
    const SAFE: &[&str] = &[
        "doc", "docx", "rtf", "odt", "txt", "pdf", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp",
        "wps", "wpd", "xps", "oxps", "pps", "ppsx",
        "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "avif", "tif", "tiff", "jfif", "jpe",
        "mp4", "m4v", "mov", "avi", "mkv", "webm", "mts", "mpg", "mpeg", "3gp", "wmv", "asf",
        "mp3", "m4a", "ogg", "oga", "opus", "flac", "wav", "wma", "aac",
    ];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !SAFE.contains(&ext.as_str()) {
        return Err("I only open documents, photographs, films and music. This is a different kind of file.".into());
    }
    if !path.exists() {
        return Err("I can't find that file any more. It may have been moved or deleted.".into());
    }
    Ok(())
}

fn is_safe_address(address: &str) -> bool {
    address.starts_with("https://")
        && !address.bytes().any(|b| b <= b' ' || b == b'"' || b == b'\'' || b >= 0x7f)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(name: &str, strength: u8, lock: i32, known: bool, here: bool) -> Sighting {
        Sighting { name: name.into(), strength, lock, secured: lock != 1, known, here }
    }

    #[test]
    fn each_network_is_listed_once_and_the_one_in_use_first() {
        let found = merged_networks(vec![heard("Cafe", 90, 1, false, false), heard("Home", 40, 7, false, false), heard("Work", 70, 6, false, false), heard("Home", 60, 7, true, true), heard("", 99, 7, false, false), heard("Gran", 20, 9, true, false)]);
        let names: Vec<_> = found.iter().map(|network| (network.name.as_str(), network.strength, network.needs_password, network.needs_helper)).collect();
        assert_eq!(names, [("Home", 60, true, false), ("Gran", 20, true, false), ("Cafe", 90, false, false), ("Work", 70, false, true)]);
        assert!(found[0].here && found[0].known);
    }

    #[test]
    fn the_newest_lock_is_only_used_when_there_is_no_older_one() {
        assert_eq!(lock_for(&[(9, true), (7, true)]), Lock::Wpa2);
        assert_eq!(lock_for(&[(9, true)]), Lock::Wpa3);
        assert_eq!(lock_for(&[(4, true)]), Lock::Wpa);
        assert_eq!(lock_for(&[(10, true)]), Lock::OpenButSecret);
        assert_eq!(lock_for(&[(1, false)]), Lock::Open);
    }

    #[test]
    fn a_password_cannot_break_out_of_the_profile() {
        let profile = wifi_profile("Tom & <Jo>", b"Tom & <Jo>", Lock::Wpa2, "a\"b'</keyMaterial>");
        assert!(profile.contains("<name>Tom &amp; &lt;Jo&gt;</name>"));
        assert!(profile.contains("<hex>546F6D2026203C4A6F3E</hex>"));
        assert!(profile.contains("<keyMaterial>a&quot;b&apos;&lt;/keyMaterial&gt;</keyMaterial>"));
        assert!(profile.contains("WPA2PSK") && profile.contains("passPhrase"));
        assert!(wifi_profile("a", b"a", Lock::Wpa2, &"0f".repeat(32)).contains("networkKey"));
        let open = wifi_profile("a", b"a", Lock::Open, "");
        assert!(open.contains("<encryption>none</encryption>") && !open.contains("sharedKey"));
    }

    #[test]
    fn vlc_is_given_the_whole_disc() {
        let last = |kind: FilmDisc, root: &str| kind.for_vlc(std::path::Path::new(root))[3].clone();
        assert_eq!(last(FilmDisc::Dvd, "D:\\"), "dvd:///D:/");
        assert_eq!(last(FilmDisc::BluRay, "E:\\"), "bluray:///E:/");
        assert_eq!(last(FilmDisc::Dvd, "/run/media/ann/A FILM"), "dvd:///run/media/ann/A FILM");
    }

    #[test]
    fn windows_11_is_not_called_windows_10() {
        assert_eq!(windows_name("Windows 10 Home", "26200", "25H2"), "Windows 11 Home 25H2");
        assert_eq!(windows_name("Windows 10 Pro", "19045", "22H2"), "Windows 10 Pro 22H2");
        assert_eq!(windows_name("", "", ""), "Windows");
    }

    #[test]
    fn wireless_devices_are_named_for_what_they_are() {
        assert_eq!(wireless_kind(4, 1, 0, 0), DeviceKind::Headphones);
        assert_eq!(wireless_kind(5, 0x10, 0, 0), DeviceKind::Keyboard);
        assert_eq!(wireless_kind(0, 0, 0x0f, 2), DeviceKind::Mouse);
        assert_eq!(wireless_kind(2, 0, 0, 0), DeviceKind::Other);
    }

    #[test]
    fn brightness_is_counted_from_the_screens_own_lowest() {
        assert_eq!(to_percent(0, 50, 100), 50);
        assert_eq!(to_percent(20, 20, 220), 0);
        assert_eq!(from_percent(20, 50, 220), 120);
        assert_eq!(to_percent(20, from_percent(20, 35, 75), 75), 35);
        assert_eq!(to_percent(5, 5, 5), 0);
    }

    #[test]
    fn a_wide_page_is_turned_a_quarter() {
        // Three across and two down: what was on the left is at the top afterwards.
        let page: Vec<u8> = (0..6).flat_map(|dot| [dot; 3]).collect();
        let turned: Vec<u8> = super::turned(3, 2, &page).chunks(3).map(|dot| dot[0]).collect();
        assert_eq!(turned, [3, 0, 4, 1, 5, 2]);
    }
}
