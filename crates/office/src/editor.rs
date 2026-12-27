//! What a letter, a spreadsheet and slides can all do.

use crate::canvas::{Area, Screen};
use companion_core::office::{Act, Move, Now};

/// What the screen has to know about where the cursor is.
#[derive(Clone, PartialEq, Default)]
pub struct Told {
    pub cursor: Option<Area>,
    pub marked: Vec<Area>,
    /// A picture or a box that is chosen.
    pub object: Option<Area>,
    /// The paragraph with the cursor, and how many letters are before it.
    pub line: String,
    pub at: usize,
    pub parts: Vec<String>,
    pub part: usize,
    /// Which page this is, and how many there are.
    pub page: (usize, usize),
    pub now: Now,
    /// The box of a spreadsheet: where, its name, and what was typed in it.
    pub cell: Option<(Area, String, String)>,
    /// How wide columns are and how tall rows are: a size, and the last one of it.
    pub columns: Vec<(f64, u32)>,
    pub rows: Vec<(f64, u32)>,
    /// What there is here, for somebody who can't see it. Empty when the line says it all.
    pub spoken: String,
}

pub trait Editor {
    /// How large all of it is, in points.
    fn size(&self) -> (f64, f64);
    fn pages(&self) -> Vec<Area>;
    /// Draws the part that shows.
    fn paint(&self, screen: &mut Screen, area: Area);

    fn press(&mut self, x: f64, y: f64, count: i32, shift: bool);
    fn drag(&mut self, x: f64, y: f64);
    /// Returns whether something was moved.
    fn release(&mut self, x: f64, y: f64) -> bool;
    fn link_at(&self, x: f64, y: f64) -> Option<String>;

    fn go(&mut self, to: Move, marking: bool);
    fn type_in(&mut self, text: &str);
    fn paste(&mut self, text: &str);
    fn picture(&mut self, bytes: &[u8]) -> bool;
    /// `line` is for a new line that is not a new paragraph.
    fn enter(&mut self, line: bool);
    fn erase(&mut self, before: bool, word: bool);
    fn tab(&mut self, back: bool) -> bool;
    fn escape(&mut self);
    fn copied(&self) -> String;
    fn act(&mut self, act: &Act);
    fn show_part(&mut self, _: usize) {}
    fn find(&mut self, words: &str) -> bool;
    fn put_right(&mut self, wrong: &str, right: &str);

    fn told(&self) -> Told;
    /// Where this is, in words, when there is more to say than the line with the cursor.
    fn whereabouts(&self) -> String {
        String::new()
    }
    /// What is marked, in words.
    fn marked_words(&self) -> String;
    /// All that it says.
    fn words(&self) -> String;
    /// The file, ready to be written.
    fn bytes(&mut self) -> Option<Vec<u8>>;
    /// The pages, as a PDF.
    fn print(&self) -> Option<Vec<u8>>;
}
