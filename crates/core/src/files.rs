//! Finds the user's own documents and photographs. Only familiar file types are
//! listed, so a program can never be started from My Files.

use crate::intent::{When, words};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Document,
    Spreadsheet,
    Presentation,
    Photo,
    Film,
    Music,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "doc" | "docx" | "rtf" | "odt" | "txt" | "pdf" | "wps" | "wpd" | "xps" | "oxps" => Self::Document,
            "xls" | "xlsx" | "ods" | "csv" => Self::Spreadsheet,
            "ppt" | "pptx" | "pps" | "ppsx" | "odp" => Self::Presentation,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "avif" | "tif" | "tiff" | "jfif" | "jpe" => Self::Photo,
            "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "mts" | "mpg" | "mpeg" | "3gp" | "wmv" | "asf" => Self::Film,
            "mp3" | "m4a" | "ogg" | "oga" | "opus" | "flac" | "wav" | "wma" | "aac" => Self::Music,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Document => "Document",
            Self::Spreadsheet => "Spreadsheet",
            Self::Presentation => "Presentation",
            Self::Photo => "Photograph",
            Self::Film => "Film",
            Self::Music => "Music",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub kind: Kind,
    pub changed: DateTime<Local>,
    /// When a photograph was taken, if it says so. For anything else, the same as `changed`.
    pub taken: DateTime<Local>,
    /// Held in cloud storage only. Reading it would start a download.
    pub online_only: bool,
}

const MAX_ITEMS: usize = 20_000;
const MAX_DEPTH: usize = 8;

/// Looks through a device that was plugged in, and returns the newest files first.
/// The user's own places are looked through by [`crate::finder`].
pub fn scan(folders: &[PathBuf]) -> Vec<Item> {
    let mut items = Vec::new();
    for folder in folders {
        walk(folder, 0, &mut items);
    }
    items.sort_by(|a, b| a.path.cmp(&b.path));
    items.dedup_by(|a, b| a.path == b.path);
    items.sort_by_key(|item| std::cmp::Reverse(item.changed));
    items
}

fn walk(folder: &Path, depth: usize, items: &mut Vec<Item>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        if items.len() >= MAX_ITEMS {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        // `file_type` does not follow links, so a looping folder link is skipped.
        let Ok(kind) = entry.file_type() else { continue };
        if !passes(&name) {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            let machine_folder = matches!(name.as_str(), "node_modules" | "target" | "AppData");
            if depth < MAX_DEPTH && !machine_folder {
                walk(&path, depth + 1, items);
            }
        } else if let Some(kind) = Kind::of(&path) {
            let Ok(meta) = entry.metadata() else { continue };
            items.push(item(path, kind, &meta, taken));
        }
    }
}

/// Whether something with this name is the user's own, and not hidden away or
/// made for a moment by an office program.
pub(crate) fn passes(name: &str) -> bool {
    !name.starts_with('.') && !name.starts_with("~$")
}

/// `taken` is asked for photographs only.
pub(crate) fn item(path: PathBuf, kind: Kind, meta: &std::fs::Metadata, taken: impl Fn(&Path, DateTime<Local>, bool) -> DateTime<Local>) -> Item {
    let changed = meta.modified().map(DateTime::from).unwrap_or_default();
    let online_only = is_online_only(meta);
    let name = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    Item {
        name: name(path.file_stem()),
        folder: name(path.parent().and_then(Path::file_name)),
        kind,
        changed,
        taken: if kind == Kind::Photo { taken(&path, changed, online_only) } else { changed },
        online_only,
        path,
    }
}

/// The camera's own date, then a date in the name, then when the file changed.
/// Pictures are read once, and again only if they change.
fn taken(path: &Path, changed: DateTime<Local>, online_only: bool) -> DateTime<Local> {
    type Known = HashMap<PathBuf, (DateTime<Local>, DateTime<Local>)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    if let Some((when, taken)) = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner()).get(path)
        && *when == changed
    {
        return *taken;
    }
    // Reading one that is only in the cloud would download it.
    let taken = if online_only { None } else { camera_date(path) }.unwrap_or_else(|| guessed_date(path, changed));
    KNOWN.lock().unwrap_or_else(|broken| broken.into_inner()).insert(path.to_owned(), (changed, taken));
    taken
}

/// What the camera wrote inside the picture.
pub(crate) fn camera_date(path: &Path) -> Option<DateTime<Local>> {
    let file = std::fs::File::open(path).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()?;
    let field = exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?;
    let exif::Value::Ascii(said) = &field.value else { return None };
    let said = std::str::from_utf8(said.first()?).ok()?;
    let when = NaiveDateTime::parse_from_str(said.trim(), "%Y:%m:%d %H:%M:%S").ok()?;
    // A camera whose clock was never set says something impossible.
    let sensible = (1900..=Local::now().year()).contains(&when.year()) && when != chrono::DateTime::UNIX_EPOCH.naive_utc();
    sensible.then(|| Local.from_local_datetime(&when).earliest())?
}

/// As near as can be told without opening it.
pub(crate) fn guessed_date(path: &Path, changed: DateTime<Local>) -> DateTime<Local> {
    let named = || date_in_name(&path.file_stem()?.to_string_lossy())?.and_hms_opt(12, 0, 0);
    named().and_then(|when| Local.from_local_datetime(&when).earliest()).unwrap_or(changed)
}

/// Phones and messages use names such as IMG_20150612_101500 and "WhatsApp Image 2015-06-12".
fn date_in_name(name: &str) -> Option<NaiveDate> {
    let runs: Vec<&str> = name.split(|c: char| !c.is_ascii_digit()).filter(|run| !run.is_empty()).collect();
    let date = |year: &str, month: &str, day: &str| NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).filter(|date| (1990..=Local::now().year()).contains(&date.year()));
    let whole = runs.iter().filter(|run| run.len() == 8).find_map(|run| date(&run[..4], &run[4..6], &run[6..]));
    whole.or_else(|| runs.windows(3).filter(|part| part[0].len() == 4 && part[1].len() == 2 && part[2].len() == 2).find_map(|part| date(part[0], part[1], part[2])))
}

#[cfg(windows)]
fn is_online_only(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
fn is_online_only(_: &std::fs::Metadata) -> bool {
    false
}

pub fn is_only_online(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| is_online_only(&meta))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    pub text: String,
    pub kind: Option<Kind>,
    pub when: Option<When>,
}

impl Search {
    pub fn matches(&self, item: &Item) -> bool {
        let wanted = words(&self.text);
        let name = item.name.to_lowercase();
        let folder = item.folder.to_lowercase();
        self.kind.is_none_or(|kind| kind == item.kind)
            && self.when.is_none_or(|when| when.contains(item.taken.date_naive()))
            && wanted.iter().all(|word| {
                // "bills" should find "Bill March".
                let stem = word.strip_suffix('s').filter(|s| s.len() > 2).unwrap_or(word);
                name.contains(stem) || folder.contains(stem)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_a_picture_was_taken_is_found() {
        let day = |year, month, day| NaiveDate::from_ymd_opt(year, month, day);
        assert_eq!(date_in_name("IMG_20150612_101500"), day(2015, 6, 12));
        assert_eq!(date_in_name("WhatsApp Image 2019-12-25 at 10.11.12"), day(2019, 12, 25));
        assert_eq!(date_in_name("12345678"), None);
        assert_eq!(date_in_name("Boat 3"), None);
        // The camera's own date, which wins over the one in the name.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("IMG_20150612.jpg");
        let mut tiff = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0".to_vec();
        tiff.extend(b"\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\x002009:07:04 15:30:00\0");
        let mut jpeg = b"\xff\xd8\xff\xe1".to_vec();
        jpeg.extend(((tiff.len() + 8) as u16).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(tiff);
        jpeg.extend(b"\xff\xd9");
        std::fs::write(&path, jpeg).unwrap();
        assert_eq!(scan(&[dir.path().into()])[0].taken.date_naive(), day(2009, 7, 4).unwrap());
    }

    #[test]
    fn programs_are_never_listed() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.exe", "b.bat", "photo.jpg.exe", "c.lnk", "d.js", "e.docm", "Letter.DOCX", "~$Letter.docx"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let sub = dir.path().join("Holiday 2019");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join("IMG_1.jpg"), b"x").unwrap();
        // The same folder twice must not list files twice.
        let items = scan(&[dir.path().into(), dir.path().into()]);
        let mut names: Vec<_> = items.iter().map(|item| item.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["IMG_1", "Letter"]);
        let search = Search { text: "holidays".into(), kind: Some(Kind::Photo), when: None };
        assert_eq!(items.iter().filter(|item| search.matches(item)).count(), 1);
    }
}
