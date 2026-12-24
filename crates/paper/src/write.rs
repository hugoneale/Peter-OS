//! Setting words out on A4 paper, and putting pictures onto pages.

use crate::{A4, Paragraph};
use image::{ExtendedColorType, RgbImage, codecs::jpeg::JpegEncoder};
use krilla::{
    Document,
    color::luma,
    geom::{PathBuilder, Point, Rect, Size, Transform},
    image::Image,
    metadata::Metadata,
    page::PageSettings,
    paint::{Fill, LineCap, Stroke},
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
    // A wide table turns the paper round. One that is still too wide, as in very
    // large print, is written as a list instead.
    let widest = tables(paragraphs).iter().map(|table| natural(table, &bold, style.size).iter().sum::<f32>()).fold(0.0, f32::max);
    let paper = if widest > A4.0 - 2.0 * margin && widest <= A4.1 - 2.0 * margin + 60.0 { (A4.1, A4.0) } else { A4 };
    let room = paper.0 - 2.0 * margin;
    let listed: Vec<Paragraph>;
    let paragraphs = if widest > room + 60.0 {
        listed = as_list(paragraphs);
        &listed
    } else {
        paragraphs
    };
    let columns = columns(paragraphs, &bold, style.size, room);
    // Every line, with its face and size, before any of it is drawn.
    let mut lines: Vec<(Vec<(f32, String)>, &Face, f32, f32)> = Vec::new();
    for (at, paragraph) in paragraphs.iter().enumerate() {
        if !paragraph.cells.is_empty() {
            let face = if paragraph.cells.iter().any(|cell| !regular.has(cell)) { &spare } else if paragraph.heading { &bold } else { &regular };
            for (index, line) in row(&paragraph.cells, &columns[at], |text| face.width(text, style.size)).into_iter().enumerate() {
                lines.push((line, face, style.size, if index == 0 { style.size * 0.45 } else { 0.0 }));
            }
            continue;
        }
        let size = if paragraph.heading { style.size * 1.3 } else { style.size };
        let face = match (paragraph.heading, regular.has(&paragraph.text)) {
            (_, false) => &spare,
            (true, _) => &bold,
            _ => &regular,
        };
        let above = if paragraph.heading && !lines.is_empty() { size * 0.8 } else { 0.0 };
        let mut first = true;
        for line in wrap(&paragraph.text, room, |text| face.width(text, size)) {
            lines.push((vec![(0.0, line)], face, size, if first { above } else { 0.0 }));
            first = false;
        }
    }
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(title.to_owned()));
    let mut lines = lines.into_iter().peekable();
    loop {
        let mut page = document.start_page_with(PageSettings::from_wh(paper.0, paper.1).expect("A4 is a size"));
        let mut surface = page.surface();
        let mut y = margin;
        while let Some((parts, face, size, above)) = lines.next_if(|(_, _, size, above)| y == margin || y + above + size * style.line <= paper.1 - margin) {
            y += if y == margin { 0.0 } else { above };
            let base = y + size;
            y += size * style.line;
            for (x, text) in parts.iter().filter(|(_, text)| !text.is_empty()) {
                surface.draw_text(Point::from_xy(margin + x, base), face.font.clone(), size, text, false, TextDirection::Auto);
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

/// Something drawn on a page. Places are in points from the top left.
#[derive(Clone, Debug)]
pub enum Mark {
    Line { from: (f32, f32), to: (f32, f32), thick: f32 },
    /// A filled box. 0 is black and 255 is white.
    Box { at: (f32, f32), size: (f32, f32), grey: u8 },
    /// One line of words with its middle here.
    Words { middle: (f32, f32), size: f32, bold: bool, text: String },
    /// Paragraphs in a space this wide and tall, made smaller only if they have to be.
    Column { at: (f32, f32), room: (f32, f32), size: f32, text: Vec<(String, bool)> },
}

/// Puts drawings on A4 pages.
pub fn drawings(title: &str, pages: &[Vec<Mark>], fonts: Fonts) -> Vec<u8> {
    let (regular, bold, spare) = (Face::new(fonts.regular), Face::new(fonts.bold), Face::new(fonts.spare));
    let face = |text: &str, strong: bool| if !regular.has(text) { &spare } else if strong { &bold } else { &regular };
    let grey = |grey: u8| Fill { paint: luma::Color::new(grey).into(), ..Fill::default() };
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(title.to_owned()));
    for marks in pages {
        let mut page = document.start_page_with(PageSettings::from_wh(A4.0, A4.1).expect("A4 is a size"));
        let mut surface = page.surface();
        for mark in marks {
            surface.set_fill(Some(grey(0)));
            surface.set_stroke(None);
            match mark {
                Mark::Line { from, to, thick } => {
                    let mut path = PathBuilder::new();
                    path.move_to(from.0, from.1);
                    path.line_to(to.0, to.1);
                    surface.set_fill(None);
                    surface.set_stroke(Some(Stroke { paint: luma::Color::new(0).into(), width: *thick, line_cap: LineCap::Square, ..Stroke::default() }));
                    if let Some(path) = path.finish() {
                        surface.draw_path(&path);
                    }
                }
                Mark::Box { at, size, grey: shade } => {
                    let mut path = PathBuilder::new();
                    if let Some(rect) = Rect::from_xywh(at.0, at.1, size.0, size.1) {
                        path.push_rect(rect);
                    }
                    surface.set_fill(Some(grey(*shade)));
                    if let Some(path) = path.finish() {
                        surface.draw_path(&path);
                    }
                }
                Mark::Words { middle, size, bold, text } => {
                    let face = face(text, *bold);
                    // Capital letters are about seven tenths as tall as their size.
                    let at = Point::from_xy(middle.0 - face.width(text, *size) / 2.0, middle.1 + size * 0.35);
                    surface.draw_text(at, face.font.clone(), *size, text, false, TextDirection::Auto);
                }
                Mark::Column { at, room, size, text } => {
                    let set = |size: f32| -> Vec<(String, bool, f32)> {
                        text.iter()
                            .flat_map(|(text, strong)| {
                                let lines = wrap(text, room.0, |text| face(text, *strong).width(text, size));
                                lines.into_iter().enumerate().map(|(index, line)| (line, *strong, if index == 0 { size * if *strong { 0.7 } else { 0.35 } } else { 0.0 }))
                            })
                            .collect()
                    };
                    let mut size = *size;
                    while size > 7.0 && set(size).iter().map(|(.., above)| above + size * 1.3).sum::<f32>() > room.1 {
                        size -= 0.5;
                    }
                    let mut y = at.1;
                    for (line, strong, above) in set(size) {
                        y += above + size * 1.3;
                        if !line.is_empty() {
                            surface.draw_text(Point::from_xy(at.0, y - size * 0.3), face(&line, strong).font.clone(), size, &line, false, TextDirection::Auto);
                        }
                    }
                }
            }
        }
        surface.finish();
        page.finish();
    }
    document.finish().unwrap_or_default()
}

/// Rows that follow one another, each with its place among the paragraphs.
fn tables(paragraphs: &[Paragraph]) -> Vec<&[Paragraph]> {
    paragraphs.chunk_by(|a, b| a.cells.is_empty() == b.cells.is_empty() && a.cells.len() == b.cells.len()).filter(|rows| !rows[0].cells.is_empty()).collect()
}

/// How wide each column would like to be. A long note is happy to wrap.
fn natural(table: &[Paragraph], face: &Face, size: f32) -> Vec<f32> {
    let gap = size;
    (0..table[0].cells.len()).map(|column| table.iter().map(|row| face.width(&row.cells[column], size).min(size * 12.0)).fold(0.0, f32::max) + gap).collect()
}

/// Where the columns of each row are: how far along, and how wide.
fn columns(paragraphs: &[Paragraph], face: &Face, size: f32, room: f32) -> Vec<Vec<(f32, f32)>> {
    let mut all = vec![Vec::new(); paragraphs.len()];
    let mut at = 0;
    for rows in paragraphs.chunk_by(|a, b| a.cells.is_empty() == b.cells.is_empty() && a.cells.len() == b.cells.len()) {
        if !rows[0].cells.is_empty() {
            let wide = natural(rows, face, size);
            let part = room / wide.iter().sum::<f32>();
            let mut x = 0.0;
            let places: Vec<(f32, f32)> = wide.iter().map(|wide| { let place = (x, wide * part - size * 0.6); x += wide * part; place }).collect();
            all[at..at + rows.len()].fill(places);
        }
        at += rows.len();
    }
    all
}

/// One row, over as many lines as its longest cell needs.
fn row(cells: &[String], places: &[(f32, f32)], width: impl Fn(&str) -> f32) -> Vec<Vec<(f32, String)>> {
    let wrapped: Vec<Vec<String>> = cells.iter().zip(places).map(|(cell, (_, room))| wrap(cell, *room, &width)).collect();
    let tall = wrapped.iter().map(Vec::len).max().unwrap_or(0);
    (0..tall).map(|line| wrapped.iter().zip(places).filter_map(|(cell, (x, _))| Some((*x, cell.get(line)?.clone()))).collect()).collect()
}

/// "Rainfall: 3 mm" under each other, for print too large for columns.
fn as_list(paragraphs: &[Paragraph]) -> Vec<Paragraph> {
    let mut names: Vec<String> = Vec::new();
    let mut all = Vec::new();
    for paragraph in paragraphs {
        if paragraph.cells.is_empty() {
            all.push(paragraph.clone());
        } else if paragraph.heading {
            names.clone_from(&paragraph.cells);
        } else {
            all.push(Paragraph { text: paragraph.cells[0].clone(), heading: true, cells: Vec::new() });
            for (index, cell) in paragraph.cells.iter().enumerate().skip(1).filter(|(_, cell)| !cell.is_empty() && *cell != "–") {
                let text = names.get(index).map_or_else(|| cell.clone(), |name| format!("{name}: {cell}"));
                all.push(Paragraph { text, heading: false, cells: Vec::new() });
            }
        }
    }
    all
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
