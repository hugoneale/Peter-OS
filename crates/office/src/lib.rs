//! Letters, spreadsheets and slides, all of it Companion's own: nothing else has
//! to be on the computer. The main screen draws the buttons, and tells this
//! program what to do through a pipe.

mod book;
mod calc;
mod canvas;
mod chart;
mod colours;
mod deck;
mod docx;
mod editor;
mod engine;
mod flow;
mod formula;
mod fonts;
mod numbers;
mod older;
mod open;
mod pack;
mod rules;
mod shapes;
mod sheet;
mod slides;
mod story;
mod sums;
mod text;
#[cfg(test)]
mod tests;
mod walk;
mod words;
mod xml;

use std::path::PathBuf;

/// With one argument, works on documents for the screen. With "pages", a document
/// and a place, makes a PDF of it.
pub fn run(arguments: Vec<PathBuf>) {
    match arguments.as_slice() {
        [what, from, to] if what.as_os_str() == "pages" => std::process::exit(i32::from(!pages(from, to))),
        arguments => engine::run(arguments),
    }
}

fn pages(from: &std::path::Path, to: &std::path::Path) -> bool {
    let opened = std::fs::read(from).ok().and_then(|bytes| open::open(&bytes, from).ok());
    opened.and_then(|(editor, _)| editor.print()).is_some_and(|bytes| pack::swap_in(to, &bytes))
}
