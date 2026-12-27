//! Finds out what a file is, and opens it.

use crate::{editor::Editor, pack::{Pack, Trouble}, words::Words};
use companion_core::office::Sort;
use std::path::Path;

pub fn open(bytes: &[u8], path: &Path) -> Result<(Box<dyn Editor>, Sort), Trouble> {
    let _ = path;
    let pack = Pack::read(bytes)?;
    Ok((Box::new(Words::from_pack(pack)?), Sort::Words))
}

pub fn new(_: Sort) -> Box<dyn Editor> {
    Box::new(Words::new())
}
