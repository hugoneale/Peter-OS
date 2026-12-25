//! Setting words out on A4 paper, and putting pictures onto pages.

use crate::{A4, Paragraph};
use image::{ExtendedColorType, RgbImage, codecs::jpeg::JpegEncoder};
use krilla::{
    Document,
    color::{luma, rgb},
    geom::{Path, PathBuilder, Point, Rect, Size, Transform},
    image::Image,
    metadata::Metadata,
    page::PageSettings,
    paint::{Fill, FillRule, LineCap, LineJoin, Stroke, StrokeDash},
    surface::Surface,
    text::{Font, TextDirection},
};
use skrifa::{FontRef, MetadataProvider, instance::{LocationRef, Size as FontSize}};
use std::sync::Arc;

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

struct Faces {
    regular: Face,
    bold: Face,
    spare: Face,
}

impl Faces {
    fn new(fonts: Fonts) -> Self {
        Self { regular: Face::new(fonts.regular), bold: Face::new(fonts.bold), spare: Face::new(fonts.spare) }
    }

    fn of(&self, text: &str, strong: bool) -> &Face {
        if !self.regular.has(text) {
            &self.spare
        } else if strong {
            &self.bold
        } else {
            &self.regular
        }
    }
}

/// Finds out how wide words will be on paper, to plan a page.
pub struct Ruler(Faces);

impl Ruler {
    pub fn new(fonts: Fonts) -> Self {
        Self(Faces::new(fonts))
    }

    pub fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        self.0.of(text, bold).width(text, size)
    }
}

/// Puts words on paper. Nothing is ever cut off: long words are broken.
pub fn words(title: &str, paragraphs: &[Paragraph], style: &Style) -> Vec<u8> {
    let faces = Faces::new(style.fonts);
    let margin = MARGIN;
    // A wide table turns the paper round. One that is still too wide, as in very
    // large print, is written as a list instead.
    let widest = tables(paragraphs).iter().map(|table| natural(table, &faces.bold, style.size).iter().sum::<f32>()).fold(0.0, f32::max);
    let paper = if widest > A4.0 - 2.0 * margin && widest <= A4.1 - 2.0 * margin + 60.0 { (A4.1, A4.0) } else { A4 };
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(title.to_owned()));
    set_out(&mut document, paragraphs, style, &faces, paper, 0.0);
    document.finish().unwrap_or_default()
}

/// The empty edge around words.
const MARGIN: f32 = 56.0;

/// Adds as many pages as the words need. `apart` is the space above each paragraph.
fn set_out(document: &mut Document, paragraphs: &[Paragraph], style: &Style, faces: &Faces, paper: (f32, f32), apart: f32) {
    let Faces { regular, bold, spare } = faces;
    let margin = MARGIN;
    let widest = tables(paragraphs).iter().map(|table| natural(table, bold, style.size).iter().sum::<f32>()).fold(0.0, f32::max);
    let room = paper.0 - 2.0 * margin;
    let listed: Vec<Paragraph>;
    let paragraphs = if widest > room + 60.0 {
        listed = as_list(paragraphs);
        &listed
    } else {
        paragraphs
    };
    let columns = columns(paragraphs, bold, style.size, room);
    // Every line, with its face and size, before any of it is drawn.
    let mut lines: Vec<Line> = Vec::new();
    for (at, paragraph) in paragraphs.iter().enumerate() {
        if !paragraph.cells.is_empty() {
            let face = if paragraph.cells.iter().any(|cell| !regular.has(cell)) { spare } else if paragraph.heading { bold } else { regular };
            for (index, parts) in row(&paragraph.cells, &columns[at], |text| face.width(text, style.size)).into_iter().enumerate() {
                lines.push(Line { parts, face, size: style.size, above: if index == 0 { style.size * 0.45 } else { 0.0 }, heading: paragraph.heading });
            }
            continue;
        }
        let size = if paragraph.heading { style.size * 1.3 } else { style.size };
        let face = match (paragraph.heading, regular.has(&paragraph.text)) {
            (_, false) => spare,
            (true, _) => bold,
            _ => regular,
        };
        let above = if paragraph.heading && !lines.is_empty() { size * 0.8 } else { apart };
        let mut first = true;
        for line in wrap(&paragraph.text, room, |text| face.width(text, size)) {
            lines.push(Line { parts: vec![(0.0, line)], face, size, above: if first { above } else { 0.0 }, heading: paragraph.heading });
            first = false;
        }
    }
    let mut at = 0;
    loop {
        let mut page = document.start_page_with(PageSettings::from_wh(paper.0, paper.1).expect("A4 is a size"));
        let mut surface = page.surface();
        let mut y = margin;
        while let Some(line) = lines.get(at) {
            // A heading stays with the first line of what it is about.
            let with = 1 + lines[at..].iter().take_while(|line| line.heading).count();
            let needed: f32 = lines[at..].iter().take(with).map(|line| line.above + line.size * style.line).sum();
            if y > margin && y + needed > paper.1 - margin {
                break;
            }
            y += if y == margin { 0.0 } else { line.above };
            let base = y + line.size;
            y += line.size * style.line;
            for (x, text) in line.parts.iter().filter(|(_, text)| !text.is_empty()) {
                surface.draw_text(Point::from_xy(margin + x, base), line.face.font.clone(), line.size, text, false, TextDirection::Auto);
            }
            at += 1;
        }
        surface.finish();
        page.finish();
        if at >= lines.len() {
            break;
        }
    }
}

struct Line<'a> {
    /// How far along each part is, and its words.
    parts: Vec<(f32, String)>,
    face: &'a Face,
    size: f32,
    above: f32,
    heading: bool,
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
    /// Seen only inside this box, which has a thin edge.
    Inside { at: (f32, f32), size: (f32, f32), marks: Vec<Mark> },
    Picture { at: (f32, f32), size: (f32, f32), picture: Arc<RgbImage> },
    /// One bending line with a pale edge, which shows on anything.
    Way { points: Vec<(f32, f32)>, thick: f32, colour: [u8; 3], dashed: bool },
    /// A round spot with a word or a letter in it.
    Spot { middle: (f32, f32), across: f32, colour: [u8; 3], text: String },
    /// Words with a white edge, turned by this angle around their middle.
    Label { middle: (f32, f32), size: f32, bold: bool, text: String, angle: f32 },
}

/// A page of a plan.
#[derive(Clone, Debug)]
pub enum Page {
    Drawing(Vec<Mark>),
    /// As many sheets as they need.
    Words(Vec<Paragraph>),
}

/// Drawings and words together, all on paper of this size.
pub fn pages(title: &str, pages: &[Page], style: &Style, paper: (f32, f32)) -> Vec<u8> {
    let faces = Faces::new(style.fonts);
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(title.to_owned()));
    for page in pages {
        match page {
            Page::Drawing(marks) => draw(&mut document, marks, &faces, paper),
            Page::Words(text) => set_out(&mut document, text, style, &faces, paper, style.size * 0.5),
        }
    }
    document.finish().unwrap_or_default()
}

/// Puts drawings on A4 pages.
pub fn drawings(title: &str, all: &[Vec<Mark>], fonts: Fonts) -> Vec<u8> {
    let faces = Faces::new(fonts);
    let mut document = Document::new();
    document.set_metadata(Metadata::new().title(title.to_owned()));
    for marks in all {
        draw(&mut document, marks, &faces, A4);
    }
    document.finish().unwrap_or_default()
}

fn draw(document: &mut Document, marks: &[Mark], faces: &Faces, paper: (f32, f32)) {
    let mut page = document.start_page_with(PageSettings::from_wh(paper.0, paper.1).expect("A4 is a size"));
    let mut surface = page.surface();
    put(&mut surface, marks, faces);
    surface.finish();
    page.finish();
}

fn boxed(at: (f32, f32), size: (f32, f32)) -> Option<Path> {
    let mut path = PathBuilder::new();
    path.push_rect(Rect::from_xywh(at.0, at.1, size.0, size.1)?);
    path.finish()
}

fn round(middle: (f32, f32), across: f32) -> Option<Path> {
    let corner = |step: u32| {
        let (sin, cos) = (step as f32 * std::f32::consts::TAU / 40.0).sin_cos();
        (middle.0 + cos * across / 2.0, middle.1 + sin * across / 2.0)
    };
    let mut path = PathBuilder::new();
    path.move_to(corner(0).0, corner(0).1);
    (1..40).for_each(|step| path.line_to(corner(step).0, corner(step).1));
    path.close();
    path.finish()
}

fn put(surface: &mut Surface, marks: &[Mark], faces: &Faces) {
    let grey = |grey: u8| Fill { paint: luma::Color::new(grey).into(), ..Fill::default() };
    let filled = |[r, g, b]: [u8; 3]| Fill { paint: rgb::Color::new(r, g, b).into(), ..Fill::default() };
    let pen = |[r, g, b]: [u8; 3], width: f32| Stroke { paint: rgb::Color::new(r, g, b).into(), width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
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
                let face = faces.of(text, *bold);
                // Capital letters are about seven tenths as tall as their size.
                let at = Point::from_xy(middle.0 - face.width(text, *size) / 2.0, middle.1 + size * 0.35);
                surface.draw_text(at, face.font.clone(), *size, text, false, TextDirection::Auto);
            }
            Mark::Column { at, room, size, text } => {
                let set = |size: f32| -> Vec<(String, bool, f32)> {
                    text.iter()
                        .flat_map(|(text, strong)| {
                            let lines = wrap(text, room.0, |text| faces.of(text, *strong).width(text, size));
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
                        surface.draw_text(Point::from_xy(at.0, y - size * 0.3), faces.of(&line, strong).font.clone(), size, &line, false, TextDirection::Auto);
                    }
                }
            }
            Mark::Inside { at, size, marks } => {
                let Some(edge) = boxed(*at, *size) else { continue };
                surface.push_clip_path(&edge, &FillRule::NonZero);
                put(surface, marks, faces);
                surface.pop();
                surface.set_fill(None);
                surface.set_stroke(Some(pen([60; 3], 1.0)));
                surface.draw_path(&edge);
            }
            Mark::Picture { at, size, picture } => {
                let mut jpeg = Vec::new();
                let made = JpegEncoder::new_with_quality(&mut jpeg, 92).encode(picture, picture.width(), picture.height(), ExtendedColorType::Rgb8);
                if let (Ok(()), Ok(image), Some(size)) = (made, Image::from_jpeg(jpeg.into(), true), Size::from_wh(size.0, size.1)) {
                    surface.push_transform(&Transform::from_translate(at.0, at.1));
                    surface.draw_image(image, size);
                    surface.pop();
                }
            }
            Mark::Way { points, thick, colour, dashed } => {
                let [first, rest @ ..] = &points[..] else { continue };
                let mut path = PathBuilder::new();
                path.move_to(first.0, first.1);
                rest.iter().for_each(|point| path.line_to(point.0, point.1));
                let Some(path) = path.finish() else { continue };
                let dash = dashed.then(|| StrokeDash { array: vec![thick * 1.5, thick * 2.5], offset: 0.0 });
                surface.set_fill(None);
                for (colour, width) in [([255; 3], thick * 1.7), (*colour, *thick)] {
                    surface.set_stroke(Some(Stroke { dash: dash.clone(), ..pen(colour, width) }));
                    surface.draw_path(&path);
                }
            }
            Mark::Spot { middle, across, colour, text } => {
                let Some(path) = round(*middle, *across) else { continue };
                surface.set_fill(Some(filled(*colour)));
                surface.set_stroke(Some(pen([255; 3], across * 0.1)));
                surface.draw_path(&path);
                let (face, size) = (faces.of(text, true), across * 0.68);
                surface.set_fill(Some(grey(255)));
                surface.set_stroke(None);
                let at = Point::from_xy(middle.0 - face.width(text, size) / 2.0, middle.1 + size * 0.35);
                surface.draw_text(at, face.font.clone(), size, text, false, TextDirection::Auto);
            }
            Mark::Label { middle, size, bold, text, angle } => {
                let face = faces.of(text, *bold);
                let at = Point::from_xy(middle.0 - face.width(text, *size) / 2.0, middle.1 + size * 0.35);
                surface.push_transform(&Transform::from_rotate_at(angle.to_degrees(), middle.0, middle.1));
                surface.set_fill(Some(grey(255)));
                surface.set_stroke(Some(pen([255; 3], size * 0.28)));
                surface.draw_text(at, face.font.clone(), *size, text, false, TextDirection::Auto);
                surface.set_fill(Some(grey(0)));
                surface.set_stroke(None);
                surface.draw_text(at, face.font.clone(), *size, text, false, TextDirection::Auto);
                surface.pop();
            }
        }
    }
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
