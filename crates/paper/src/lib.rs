//! Pages: reading PDFs, setting words out on paper, and changing a page so that
//! it is easier to read. The viewer and the print window both draw from here, so
//! what is shown is what is printed.

mod adjust;
mod pdf;
mod sheets;
mod write;

pub use adjust::{Ink, colours_apart, dark, stronger};
pub use image::RgbImage;
pub use pdf::{Pdf, Trouble};
pub use sheets::{Changes, Sheets, Size, Source};
pub use write::{Fonts, Style, pictures, words};

/// A run of words that belongs together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub text: String,
    pub heading: bool,
}

impl Paragraph {
    /// Plain text, one paragraph for each line, with a heading if there is one.
    pub fn from_text(title: Option<&str>, text: &str) -> Vec<Self> {
        let title = title.map(|title| Self { text: title.to_owned(), heading: true });
        title.into_iter().chain(text.lines().map(|line| Self { text: line.trim_end().to_owned(), heading: false })).collect()
    }
}

/// A4, in points.
pub const A4: (f32, f32) = (595.276, 841.89);
