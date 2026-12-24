//! Setting words out on A4 paper, and putting pictures onto pages.

use crate::{A4, Paragraph};
use image::{ExtendedColorType, RgbImage, codecs::jpeg::JpegEncoder};
use krilla::{
    Document,
    geom::{Point, Size, Transform},
    image::Image,
    metadata::Metadata,
    page::PageSettings,
    text::{Font, TextDirection},
};
use skrifa::{FontRef, MetadataProvider, instance::{LocationRef, Size as FontSize}};

#[derive(Clone, Copy)]
pub struct Fonts {
    pub regular: &'static [u8],
    pub bold: &'static [u8],
    /// Has more of the world's letters than the others.
    pub spare: &'static [u8],
}

#[derive(Clone, Copy)]
pub struct Style {
    pub fonts: Fonts,
    /// In points. Most letters are typed at 12.
    pub size: f32,
    /// The height of a line, compared with the size of the letters.
    pub line: f32,
}

struct Face {
    font: Font,
    own: FontRef<'static>,
}

impl Face {
    fn new(bytes: &'static [u8]) -> Self {
        let own = FontRef::new(bytes).expect("the letters are part of the program");
        Self { font: Font::new(bytes.to_vec().into(), 0).expect("the letters are part of the program"), own }
    }

    fn has(&self, text: &str) -> bool {
        text.chars().all(|c| c.is_whitespace() || self.own.charmap().map(c).is_some())
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let (map, wide) = (self.own.charmap(), self.own.glyph_metrics(FontSize::new(size), LocationRef::default()));
        text.chars().map(|c| map.map(c).and_then(|glyph| wide.advance_width(glyph)).unwrap_or(size * 0.5)).sum()
    }
}

/// Puts words on paper. Nothing is ever cut off: long words are broken.
pub fn words(title: &str, paragraphs: &[Paragraph], style: &Style) -> Vec<u8> {
    let (regular, bold, spare) = (Face::new(style.fonts.regular), Face::new(style.fonts.bold), Face::new(style.fonts.spare));
    let margin = 56.0;
    let room = A4.0 - 2.0 * margin;
    // Every line, with its face and size, before any of it is drawn.
    let mut lines: Vec<(String, &Face, f32, f32)> = Vec::new();
    for paragraph in paragraphs {
        let size = if paragraph.heading { style.size * 1.3 } else { style.size };
        let face = match (paragraph.heading, regular.has(&paragraph.text)) {
            (_, false) => &spare,
            (true, _) => &bold,
            _ => &regular,
        };
        let above = if paragraph.heading && !lines.is_empty() { size * 0.8 } else { 0.0 };
        let mut first = true;
        for line in wrap(&paragraph.text, room, |text| face.width(text, size)) {
            lines.push((line, face, size, if first { above } else { 0.0 }));
            first = false;
        }
    }
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(title.to_owned()));
    let mut lines = lines.into_iter().peekable();
    loop {
        let mut page = document.start_page_with(PageSettings::from_wh(A4.0, A4.1).expect("A4 is a size"));
        let mut surface = page.surface();
        let mut y = margin;
        while let Some((text, face, size, above)) = lines.next_if(|(_, _, size, above)| y == margin || y + above + size * style.line <= A4.1 - margin) {
            y += if y == margin { 0.0 } else { above };
            let base = y + size;
            y += size * style.line;
            if !text.is_empty() {
                surface.draw_text(Point::from_xy(margin, base), face.font.clone(), size, &text, false, TextDirection::Auto);
            }
        }
        surface.finish();
        page.finish();
        if lines.peek().is_none() {
            break;
        }
    }
    document.finish().unwrap_or_default()
}

fn wrap(text: &str, room: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    // Spaces at the start are kept, because they were put there on purpose.
    let indent: String = text.chars().take_while(|c| *c == ' ').take(20).collect();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() { format!("{indent}{word}") } else { format!("{line} {word}") };
        if width(&longer) <= room {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for c in word.chars() {
            if width(&format!("{line}{c}")) > room {
                lines.push(std::mem::take(&mut line));
            }
            line.push(c);
        }
    }
    lines.push(line);
    lines
}

/// One picture on each page, as large as fits. Wide pictures turn the page round.
pub fn pictures(title: &str, pages: impl Iterator<Item = RgbImage>, margin: f32) -> Option<Vec<u8>> {
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(title.to_owned()));
    for picture in pages {
        let (wide, tall) = (picture.width() as f32, picture.height() as f32);
        let paper = if wide > tall { (A4.1, A4.0) } else { A4 };
        let scale = ((paper.0 - 2.0 * margin) / wide).min((paper.1 - 2.0 * margin) / tall);
        let size = (wide * scale, tall * scale);
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 90).encode(&picture, picture.width(), picture.height(), ExtendedColorType::Rgb8).ok()?;
        let image = Image::from_jpeg(jpeg.into(), true).ok()?;
        let mut page = document.start_page_with(PageSettings::from_wh(paper.0, paper.1)?);
        let mut surface = page.surface();
        surface.push_transform(&Transform::from_translate((paper.0 - size.0) / 2.0, (paper.1 - size.1) / 2.0));
        surface.draw_image(image, Size::from_wh(size.0, size.1)?);
        surface.pop();
        surface.finish();
        page.finish();
    }
    document.finish().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_and_long_words_are_broken_and_nothing_is_lost() {
        let width = |text: &str| text.chars().count() as f32;
        assert_eq!(wrap("one two three", 7.0, width), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij", 4.0, width), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 4.0, width), [""]);
        assert_eq!(wrap("  a b", 9.0, width), ["  a b"]);
    }
}
