//! Finds the user's own documents and photographs. Only familiar file types are
//! listed, so a program can never be started from My Files.

use crate::intent::{When, words};
use chrono::{DateTime, Local};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
            "doc" | "docx" | "rtf" | "odt" | "txt" | "pdf" => Self::Document,
            "xls" | "xlsx" | "ods" | "csv" => Self::Spreadsheet,
            "ppt" | "pptx" | "odp" => Self::Presentation,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" => Self::Photo,
            "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "mts" | "mpg" | "mpeg" | "3gp" => Self::Film,
            "mp3" | "m4a" | "ogg" | "oga" | "opus" | "flac" | "wav" => Self::Music,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub kind: Kind,
    pub changed: DateTime<Local>,
    /// Held in cloud storage only. Reading it would start a download.
    pub online_only: bool,
}

const MAX_ITEMS: usize = 20_000;
const MAX_DEPTH: usize = 8;

/// Looks through the folders and returns the newest files first.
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
        if name.starts_with('.') || name.starts_with("~$") {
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
            let changed = meta.modified().map(DateTime::from).unwrap_or_default();
            items.push(Item {
                name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                folder: folder.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                kind,
                changed,
                online_only: is_online_only(&meta),
                path,
            });
        }
    }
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
            && self.when.is_none_or(|when| when.contains(item.changed.date_naive()))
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
