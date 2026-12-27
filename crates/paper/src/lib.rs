//! Pages: reading PDFs, setting words out on paper, and changing a page so that
//! it is easier to read. The viewer and the print window both draw from here, so
//! what is shown is what is printed.

mod adjust;
#[cfg(any(windows, test))]
mod group;
mod inside;
#[cfg(windows)]
mod part;
mod pdf;
mod sheets;
mod write;

pub use adjust::{Ink, colours_apart, dark, stronger};
pub use image::RgbImage;
pub use inside::inside;
#[cfg(windows)]
pub use part::part;
pub use pdf::{Pdf, Trouble};
pub use sheets::{Changes, Plan, Sheets, Show, Size, Source};
pub use write::{Fonts, Mark, Page, Ruler, Style, drawings, pages, pictures, words};

/// A run of words that belongs together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub text: String,
    pub heading: bool,
    /// One row of a table. A heading here is the row of names at the top.
    pub cells: Vec<String>,
}

impl Paragraph {
    /// Plain text, one paragraph for each line, with a heading if there is one.
    pub fn from_text(title: Option<&str>, text: &str) -> Vec<Self> {
        let title = title.map(|title| Self { text: title.to_owned(), heading: true, cells: Vec::new() });
        title.into_iter().chain(text.lines().map(|line| Self { text: line.trim_end().to_owned(), heading: false, cells: Vec::new() })).collect()
    }

    pub fn row(cells: Vec<String>, heading: bool) -> Self {
        Self { text: String::new(), heading, cells }
    }
}

/// A4, in points.
pub const A4: (f32, f32) = (595.276, 841.89);
