//! What will come out of the printer.

use crate::{A4, Fonts, Ink, Mark, Page, Paragraph, Pdf, Style, Trouble, adjust, drawings, pages, pictures, words};
use image::{ImageReader, RgbImage, imageops};
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub enum Source {
    Words(Vec<Paragraph>),
    Pdf(PathBuf),
    Picture(PathBuf),
    /// Lines, boxes and words, such as a puzzle. One list for each page.
    Drawing(Vec<Vec<Mark>>),
    /// Pages that are drawn afresh for each choice, such as a map.
    Plan(Plan),
}

type Make = dyn Fn(Changes) -> Vec<Page> + Send + Sync;

#[derive(Clone)]
pub struct Plan {
    /// Slow, so not for the drawing thread.
    pub make: Arc<Make>,
    /// Whether there are words as well as the picture.
    pub both: bool,
}

impl fmt::Debug for Plan {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        write!(to, "Plan {{ both: {} }}", self.both)
    }
}

/// Which part of a plan to print.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Show {
    #[default]
    Both,
    Picture,
    Words,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Size {
    #[default]
    AsItIs,
    /// The empty edges are used up, so everything on the page grows a little.
    FillPage,
    /// Each page is spread over two sheets, turned sideways.
    TwoSheets,
    /// Only the words, set again at this size in points.
    LargePrint(f32),
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Changes {
    pub size: Size,
    pub ink: Ink,
    pub colours_apart: bool,
    /// Only for a plan. The paper is on its side when this is not set.
    pub upright: bool,
    pub show: Show,
}

impl Changes {
    /// How large ordinary words are, in points.
    pub fn letters(self) -> f32 {
        if let Size::LargePrint(size) = self.size { size } else { 13.0 }
    }
}

pub struct Sheets {
    title: String,
    pdf: Pdf,
    changes: Changes,
    /// Every page is on its side.
    sideways: bool,
    /// Kept only so that it is deleted afterwards.
    _made: Option<tempfile::NamedTempFile>,
}

/// Dots in an inch. Fine enough for small print, and quick to send.
const PRINT: f32 = 250.0;

impl Sheets {
    /// `scratch` is a private folder. Slow, so not for the drawing thread.
    pub fn new(title: &str, source: &Source, changes: Changes, fonts: Fonts, scratch: &Path) -> Result<Self, Trouble> {
        let style = |size| Style { fonts, size, line: 1.4 };
        let mut sideways = matches!(source, Source::Plan(_)) && !changes.upright;
        let made = match (source, changes.size) {
            (Source::Words(text), Size::LargePrint(size)) => words(title, text, &style(size)),
            (Source::Words(text), _) => words(title, text, &style(changes.letters())),
            (Source::Drawing(pages), _) => drawings(title, pages, fonts),
            (Source::Plan(plan), _) => pages(title, &(plan.make)(changes), &style(changes.letters() + 1.0), if changes.upright { A4 } else { (A4.1, A4.0) }),
            (Source::Pdf(path), Size::LargePrint(size)) => {
                let pdf = Pdf::open(path)?;
                let text: Vec<Paragraph> = (0..pdf.pages).flat_map(|page| pdf.words(page)).collect();
                if text.is_empty() {
                    return Err(Trouble::NoWords);
                }
                words(title, &text, &style(size))
            }
            (Source::Pdf(path), _) => {
                return Ok(Self { title: title.into(), pdf: Pdf::open(path)?, changes, sideways: false, _made: None });
            }
            (Source::Picture(path), _) => {
                let picture = read_picture(path).ok_or(Trouble::Broken)?;
                sideways = picture.width() > picture.height();
                pictures(title, std::iter::once(picture), 24.0).ok_or(Trouble::Broken)?
            }
        };
        let file = tempfile::Builder::new().suffix(".pdf").tempfile_in(scratch).map_err(|_| Trouble::Disk)?;
        std::fs::write(file.path(), made).map_err(|_| Trouble::Disk)?;
        Ok(Self { title: title.into(), pdf: Pdf::open(file.path())?, changes, sideways, _made: Some(file) })
    }

    /// Whether the paper is on its side.
    pub fn is_sideways(&self) -> bool {
        self.sideways
    }

    pub fn count(&self) -> usize {
        self.pdf.pages * if self.changes.size == Size::TwoSheets { 2 } else { 1 }
    }

    /// Draws one sheet. `width` is in dots, for an upright page.
    pub fn draw(&self, sheet: usize, width: u32) -> Option<RgbImage> {
        let two = self.changes.size == Size::TwoSheets;
        let (page, half) = if two { (sheet / 2, sheet % 2) } else { (sheet, 0) };
        // As many dots in an inch, whichever way round the paper is.
        let width = if self.sideways { (width as f32 * A4.1 / A4.0) as u32 } else { width };
        let mut drawn = self.pdf.draw(page, if two { width * 3 / 2 } else { width })?;
        match self.changes.ink {
            Ink::AsItIs => {}
            Ink::Stronger => adjust::stronger(&mut drawn),
            Ink::BlackOnly => adjust::black_only(&mut drawn),
        }
        if self.changes.colours_apart && self.changes.ink != Ink::BlackOnly {
            adjust::colours_apart(&mut drawn);
        }
        if two || self.changes.size == Size::FillPage {
            drawn = trim(&drawn);
        }
        if two {
            // A little of the first half is on the second too, so that a line cut
            // in the middle can still be read.
            let (tall, overlap) = (drawn.height(), drawn.height() / 40);
            let (top, height) = if half == 0 { (0, tall / 2 + overlap) } else { (tall / 2 - overlap, tall - tall / 2 + overlap) };
            drawn = imageops::crop_imm(&drawn, 0, top, drawn.width(), height).to_image();
        }
        Some(drawn)
    }

    fn is_unchanged(&self) -> bool {
        matches!(self.changes, Changes { size: Size::AsItIs | Size::LargePrint(_), ink: Ink::AsItIs, colours_apart: false, .. })
    }

    /// The file for the printer. `picked` holds the sheets wanted, from 0.
    pub fn save(&self, to: &Path, picked: &[usize]) -> Result<(), Trouble> {
        if self.is_unchanged() && picked.len() == self.count() {
            return std::fs::copy(self.pdf.path(), to).map(drop).map_err(|_| Trouble::Disk);
        }
        let margin = if matches!(self.changes.size, Size::FillPage | Size::TwoSheets) { 24.0 } else { 0.0 };
        let drawn = picked.iter().filter_map(|sheet| self.draw(*sheet, (PRINT * 8.27) as u32));
        let pdf = pictures(&self.title, drawn, margin).ok_or(Trouble::Broken)?;
        std::fs::write(to, pdf).map_err(|_| Trouble::Disk)
    }
}

/// Takes away the empty edges, and keeps a little space around what is left.
fn trim(page: &RgbImage) -> RgbImage {
    let (wide, tall) = page.dimensions();
    let (mut left, mut top, mut right, mut bottom) = (wide, tall, 0, 0);
    for (x, y, pixel) in page.enumerate_pixels() {
        if pixel.0.iter().any(|c| *c < 235) {
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x), bottom.max(y));
        }
    }
    if right <= left || bottom <= top {
        return page.clone();
    }
    let edge = wide / 60;
    let (left, top) = (left.saturating_sub(edge), top.saturating_sub(edge));
    let (right, bottom) = ((right + edge).min(wide - 1), (bottom + edge).min(tall - 1));
    imageops::crop_imm(page, left, top, right - left + 1, bottom - top + 1).to_image()
}

fn read_picture(path: &Path) -> Option<RgbImage> {
    use image::{DynamicImage, ImageDecoder};
    let mut decoder = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if picture.width().max(picture.height()) > 3500 {
        picture = picture.resize(3500, 3500, imageops::FilterType::Triangle);
    }
    picture.apply_orientation(turned);
    // Clear parts of a picture are paper, not black.
    let picture = picture.into_rgba8();
    let mut paper = image::RgbaImage::from_pixel(picture.width(), picture.height(), image::Rgba([255; 4]));
    imageops::overlay(&mut paper, &picture, 0, 0);
    Some(DynamicImage::ImageRgba8(paper).into_rgb8())
}
