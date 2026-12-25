//! Everything Companion Desktop asks of the operating system. The rest of the
//! program never calls Windows directly, and there is no general way to run a
//! command from here: each function does one named thing.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
pub use self::linux::*;

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OfficeApp {
    Word,
    Excel,
    PowerPoint,
}

impl OfficeApp {
    pub fn name(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Self::Word, true) => "Microsoft Word",
            (Self::Excel, true) => "Microsoft Excel",
            (Self::PowerPoint, true) => "Microsoft PowerPoint",
            (Self::Word, false) => "LibreOffice Writer",
            (Self::Excel, false) => "LibreOffice Calc",
            (Self::PowerPoint, false) => "LibreOffice Impress",
        }
    }
}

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

/// Errors are written to be shown to the user as they are.
pub type Result<T> = std::result::Result<T, String>;

/// Only familiar file types are ever handed to another app.
fn allow(path: &std::path::Path) -> Result<()> {
    const SAFE: &[&str] = &[
        "doc", "docx", "rtf", "odt", "txt", "pdf", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp",
        "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic",
        "mp4", "m4v", "mov", "avi", "mkv", "webm", "mts", "mpg", "mpeg", "3gp",
        "mp3", "m4a", "ogg", "oga", "opus", "flac", "wav",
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
    #[test]
    fn a_wide_page_is_turned_a_quarter() {
        // Three across and two down: what was on the left is at the top afterwards.
        let page: Vec<u8> = (0..6).flat_map(|dot| [dot; 3]).collect();
        let turned: Vec<u8> = super::turned(3, 2, &page).chunks(3).map(|dot| dot[0]).collect();
        assert_eq!(turned, [3, 0, 4, 1, 5, 2]);
    }
}
