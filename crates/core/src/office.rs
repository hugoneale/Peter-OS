//! What the screen and the document engine say to each other. The engine is a
//! part of Companion that runs as a program of its own, so a fault in a document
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

    /// Whether this file can be written over. An older kind is opened and saved as
    /// a new one beside it, so that nothing in it is lost.
    pub fn can_keep(path: &Path) -> bool {
        path.extension().and_then(|ending| ending.to_str()).is_some_and(|ending| ["docx", "xlsx", "pptx"].contains(&ending.to_ascii_lowercase().as_str()))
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

/// Left, top, width and height, in twips.
pub type Place = [i64; 4];

/// Something that a button does to a document.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Act {
    Undo,
    Redo,
    MarkAll,
    Bold,
    Italic,
    Underline,
    /// In points.
    Size(f64),
    Font(String),
    Colour([u8; 3]),
    Side(Side),
    List(List),
    /// How far apart lines are. 1 is close.
    Apart(f64),
    Writing(Writing),
    NewPage,
    LineAcross,
    Table { across: usize, down: usize },
    TakeTable,
    /// Makes the picture that is marked larger or smaller.
    PictureSize(f64),
    // For a table in a letter as well as for a spreadsheet.
    RowAbove,
    RowBelow,
    ColumnBefore,
    ColumnAfter,
    TakeRow,
    TakeColumn,
    /// Puts in the answer from the numbers above, or those that are marked.
    Sum(Sum),
    Show(Show),
    Behind([u8; 3]),
    Sort { up: bool },
    FitColumn,
    /// Fills the marked boxes with what is in the first of them.
    CopyDown,
    Wider(bool),
    NewSheet(String),
    NameSheet(String),
    TakeSheet,
    PickRow(u32),
    PickColumn(u32),
    /// Goes to a box by its name, such as B7.
    GoTo(String),
    /// Puts this in the box that is being used.
    PutIn(String),
    NewSlide,
    Layout(Layout),
    CopySlide,
    TakeSlide,
    /// Moves the slide that is shown: -1 is one nearer to the start.
    MoveSlide(i32),
    /// A new box of words on a slide.
    NewBox,
    /// Goes to the next thing on a slide, or the one before.
    Next(bool),
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Side {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum List {
    #[default]
    None,
    Dots,
    Numbers,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Writing {
    Title,
    Heading,
    #[default]
    Ordinary,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sum {
    Total,
    Average,
    Largest,
    Smallest,
    Count,
}

/// How the numbers in a spreadsheet are shown.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Show {
    Ordinary,
    Pounds,
    Percent,
    Date,
    TwoPlaces,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// A large title, as on the first slide.
    Opening,
    Words,
    TwoLists,
    Title,
    Nothing,
}

/// Where the keyboard goes to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    PageUp,
    PageDown,
    LineStart,
    LineEnd,
    Start,
    End,
    ParaUp,
    ParaDown,
}

/// How the writing is where the cursor is.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Now {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub size: f64,
    pub font: String,
    pub side: Side,
    pub list: List,
    /// The number or the dot in front of this line.
    pub label: String,
    pub writing: Writing,
    /// How important a heading it is, or 0.
    pub heading: u8,
    /// The row and the column in a table, and how many it has of each.
    pub table: Option<(usize, usize, usize, usize)>,
    pub undo: bool,
    pub redo: bool,
}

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
    Do(Act),
    /// Goes to another sheet or slide.
    Part(i32),
    /// Finds the next place with these words.
    Find(String),
    /// Puts a word right everywhere: how it is written now, and how it should be.
    PutRight(String, String),
    /// Reads out what is marked, or else where the cursor is.
    Where,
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
    Shape { width: i64, height: i64, parts: Vec<String>, part: i32 },
    /// Which page the cursor is on, and how many there are.
    Page(usize, usize),
    /// Where typing goes, or nothing while it is hidden.
    Cursor(Option<Place>),
    Selected(Vec<Place>),
    /// The box in a spreadsheet that is being used.
    Cell { place: Option<Place>, name: String, holds: String },
    /// A picture or a frame that is selected.
    Object(Option<Place>),
    /// How it is where the cursor is.
    Now(Now),
    /// What a person who can't see the screen has to be told.
    Say(String),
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
        assert!(Sort::can_keep(Path::new("a.DOCX")) && !Sort::can_keep(Path::new("a.doc")));
        for sort in [Sort::Words, Sort::Sheet, Sort::Slides] {
            assert_eq!(Sort::of(Path::new(&format!("a.{}", sort.ending()))), Some(sort));
        }
    }
}
