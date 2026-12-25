//! What the screen and the document engine say to each other. The engine is a
//! separate program that runs LibreOffice out of sight, so a fault in a document
//! can never take the desktop down. Each message is one line of JSON over a
//! private pipe. Places in a document are in twips: 1440 to an inch.

use crate::browse::{Key, Mouse};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Sort {
    Words,
    Sheet,
    Slides,
}

impl Sort {
    /// The kind of document this file is, if it can be changed and saved.
    pub fn of(path: &Path) -> Option<Self> {
        let ending = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ending.as_str() {
            "docx" | "doc" | "odt" | "rtf" => Self::Words,
            "xlsx" | "xls" | "ods" => Self::Sheet,
            "pptx" | "ppt" | "odp" => Self::Slides,
            _ => return None,
        })
    }

    /// New ones are saved so that everybody's computer can open them.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Words => "docx",
            Self::Sheet => "xlsx",
            Self::Slides => "pptx",
        }
    }
}

/// LibreOffice's own folder, if it has the part that other programs can use.
#[cfg(not(windows))]
pub fn installed() -> Option<PathBuf> {
    let places = ["/usr/lib64/libreoffice/program", "/usr/lib/libreoffice/program", "/opt/libreoffice/program"];
    places.into_iter().map(PathBuf::from).find(|folder| library(folder).is_some())
}

/// The one that belongs to the whole computer, or else Companion's own copy.
#[cfg(windows)]
pub fn installed() -> Option<PathBuf> {
    let whole = std::env::var_os("ProgramFiles").map(|folder| Path::new(&folder).join("LibreOffice"));
    whole.into_iter().chain(own_folder()).map(|folder| folder.join("program")).find(|folder| library(folder).is_some())
}

/// Where Companion keeps a copy of LibreOffice that nobody had to install.
#[cfg(windows)]
pub fn own_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|folder| Path::new(&folder).join("CompanionDesktop").join("office"))
}

pub fn library(folder: &Path) -> Option<PathBuf> {
    let names = if cfg!(windows) { ["mergedlo.dll", "sofficeapp.dll"] } else { ["libmergedlo.so", "libsofficeapp.so"] };
    names.iter().map(|name| folder.join(name)).find(|path| path.is_file())
}

/// Left, top, width and height, in twips.
pub type Place = [i64; 4];

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Command {
    Open(PathBuf),
    New(Sort),
    /// Draws this part of the document, at this size in real pixels, into the
    /// shared file. `scale` is how many twips go into one pixel.
    Show { width: u32, height: u32, left: i64, top: i64, scale: f64 },
    /// The last picture has been taken, so the next may be drawn.
    Taken,
    Mouse { x: i64, y: i64, what: Mouse, count: i32, shift: bool },
    Key(Key),
    Type(String),
    Paste(String),
    /// Puts in a PNG or a JPEG picture.
    Picture(PathBuf),
    /// Tells the screen what is selected, to be copied.
    Copy,
    /// One of the engine's own commands, with what it needs as JSON.
    Do(String, String),
    /// Goes to another sheet or slide.
    Part(i32),
    /// Puts the slide that is shown at another place.
    MovePart(i32),
    /// Finds the next place with these words.
    Find(String),
    Save(PathBuf),
    SavePdf(PathBuf),
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Event {
    /// The engine has started.
    Ready,
    Opened { sort: Sort },
    /// Why it could not be opened, in words for the user.
    Failed(String),
    /// These rows of the picture have changed in the shared file.
    Frame { top: u32, bottom: u32, width: u32, height: u32, left: i64, up: i64, scale: f64, whole: bool },
    /// How large it all is, and its sheets or slides.
    Shape { width: i64, height: i64, parts: Vec<String>, part: i32, pages: Vec<Place> },
    /// Where typing goes, or nothing while it is hidden.
    Cursor(Option<Place>),
    Selected(Vec<Place>),
    /// The box in a spreadsheet that is being used.
    Cell { place: Option<Place>, name: String, holds: String },
    /// A picture or a frame that is selected.
    Object(Option<Place>),
    /// Whether something is on now, such as "Bold", or what it is.
    Now { name: String, value: String },
    /// The paragraph being typed in, and how many letters are before the cursor.
    Line { text: String, at: usize },
    /// The start of all that it says, after it has been saved.
    Words(String),
    /// How wide columns are and how tall rows are: a size, and the last one of it.
    Heads { columns: Vec<(i64, i64)>, rows: Vec<(i64, i64)> },
    NoPicture,
    Copied(String),
    Link(String),
    NotFound,
    Saved { path: PathBuf, ok: bool },
    PdfSaved { path: PathBuf, ok: bool },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_that_can_be_saved_again_are_opened_here() {
        assert_eq!(Sort::of(Path::new("/a/Letter.DOCX")), Some(Sort::Words));
        assert_eq!(Sort::of(Path::new("/a/Budget.xls")), Some(Sort::Sheet));
        assert!(["a.pdf", "a.csv", "a.docm", "a"].iter().all(|name| Sort::of(Path::new(name)).is_none()));
        for sort in [Sort::Words, Sort::Sheet, Sort::Slides] {
            assert_eq!(Sort::of(Path::new(&format!("a.{}", sort.ending()))), Some(sort));
        }
    }
}
