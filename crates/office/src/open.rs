//! Finds out what a file is, and opens it.

use crate::{
    editor::Editor,
    older,
    pack::{Pack, Trouble},
    sheet::Sheets,
    slides::Slides,
    words::Words,
};
use companion_core::office::Sort;
use std::path::Path;

pub fn open(bytes: &[u8], _: &Path) -> Result<(Box<dyn Editor>, Sort), Trouble> {
    let pack = match older::made_new(bytes) {
        Some(made) => made?,
        None => Pack::read(bytes)?,
    };
    // What is inside says what it is, whatever the file is called.
    let main = pack.linked("", "officeDocument").unwrap_or_default();
    if main.starts_with("xl/") || pack.has("xl/workbook.xml") {
        return Ok((Box::new(Sheets::from_pack(pack)?), Sort::Sheet));
    }
    if main.starts_with("ppt/") || pack.has("ppt/presentation.xml") {
        return Ok((Box::new(Slides::from_pack(pack)?), Sort::Slides));
    }
    Ok((Box::new(Words::from_pack(pack)?), Sort::Words))
}

pub fn new(sort: Sort) -> Box<dyn Editor> {
    match sort {
        Sort::Sheet => Box::new(Sheets::new()),
        Sort::Slides => Box::new(Slides::new()),
        Sort::Words => Box::new(Words::new()),
    }
}
