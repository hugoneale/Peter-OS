//! Lines, arrows and words drawn on a picture.

use crate::{Spot, mend::far};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::RgbaImage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Pen,
    /// Wide and see-through.
    Marker,
    Straight,
    Arrow,
    Arrows,
    Ring,
    Box,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub mark: Mark,
    pub colour: [u8; 3],
    /// A part of the picture's shorter side.
    pub width: f32,
    /// All of them for a pen, and the first and last for the rest.
    pub spots: Vec<Spot>,
}

impl Line {
    /// What is really drawn, in the measure of the places it is given.
    fn paths(&self, spots: &[Spot], thick: f32) -> Vec<Vec<Spot>> {
        let (Some(first), Some(last)) = (spots.first().copied(), spots.last().copied()) else { return Vec::new() };
        let head = |from: Spot, to: Spot| {
            let long = (to.0 - from.0).hypot(to.1 - from.1).max(0.001);
            let size = (thick * 5.0).min(long * 0.6);
            let (dx, dy) = ((to.0 - from.0) / long * size, (to.1 - from.1) / long * size);
            vec![(to.0 - dx - dy * 0.6, to.1 - dy + dx * 0.6), to, (to.0 - dx + dy * 0.6, to.1 - dy - dx * 0.6)]
        };
        match self.mark {
            Mark::Pen | Mark::Marker => vec![spots.to_vec()],
            Mark::Straight => vec![vec![first, last]],
            Mark::Arrow => vec![vec![first, last], head(first, last)],
            Mark::Arrows => vec![vec![first, last], head(first, last), head(last, first)],
            Mark::Box => vec![vec![first, (last.0, first.1), last, (first.0, last.1), first]],
            Mark::Ring => {
                let (x, y) = ((first.0 + last.0) / 2.0, (first.1 + last.1) / 2.0);
                let (wide, high) = ((last.0 - first.0) / 2.0, (last.1 - first.1) / 2.0);
                vec![(0..=48).map(|step| (step as f32 / 48.0 * std::f32::consts::TAU).sin_cos()).map(|(sin, cos)| (x + wide * cos, y + high * sin)).collect()]
            }
        }
    }

    /// Whether a press here is on this line. `shape` is the picture's width for
    /// each part of its height.
    pub fn is_at(&self, spot: Spot, shape: f32) -> bool {
        // In parts of the shorter side.
        let (across, down) = if shape > 1.0 { (shape, 1.0) } else { (1.0, 1.0 / shape) };
        let put = |(x, y): Spot| (x * across, y * down);
        let spots: Vec<Spot> = self.spots.iter().map(|spot| put(*spot)).collect();
        let near = self.width / 2.0 + 0.025;
        self.paths(&spots, self.width).iter().any(|path| path.windows(2).any(|pair| far(put(spot), pair[0], pair[1]) <= near) || path.len() == 1 && far(put(spot), path[0], path[0]) <= near)
    }

    pub(crate) fn draw(&self, picture: &mut RgbaImage, side: f32, place: &dyn Fn(Spot) -> Spot) {
        let thick = (self.width * side).max(1.0);
        let spots: Vec<Spot> = self.spots.iter().map(|spot| place(*spot)).collect();
        let r = thick / 2.0;
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let mut inks = std::collections::HashMap::<(u32, u32), f32>::new();
        for path in self.paths(&spots, thick) {
            for index in 0..path.len().saturating_sub(1).max(1).min(path.len()) {
                let (a, b) = (path[index], *path.get(index + 1).unwrap_or(&path[index]));
                let (top, bottom) = ((a.1.min(b.1) - r - 1.0).clamp(0.0, h) as u32, (a.1.max(b.1) + r + 2.0).clamp(0.0, h) as u32);
                for y in top..bottom {
                    // Only the part of the row that is near the line.
                    let part = |edge: f32| if (b.1 - a.1).abs() < 0.01 { None } else { Some(a.0 + (b.0 - a.0) * ((edge - a.1) / (b.1 - a.1)).clamp(0.0, 1.0)) };
                    let (from, to) = match (part(y as f32 - r - 1.0), part(y as f32 + r + 2.0)) {
                        (Some(one), Some(two)) => (one.min(two), one.max(two)),
                        _ => (a.0.min(b.0), a.0.max(b.0)),
                    };
                    for x in (from - r - 1.0).clamp(0.0, w) as u32..(to + r + 2.0).clamp(0.0, w) as u32 {
                        let ink = (r + 0.5 - far((x as f32 + 0.5, y as f32 + 0.5), a, b)).clamp(0.0, 1.0);
                        if ink > 0.0 {
                            let now = inks.entry((x, y)).or_default();
                            *now = now.max(ink);
                        }
                    }
                }
            }
        }
        for ((x, y), ink) in inks {
            let pixel = picture.get_pixel_mut(x, y);
            for part in 0..3 {
                let (own, colour) = (f32::from(pixel.0[part]), f32::from(self.colour[part]));
                // A marker darkens like real ink, so that words under it stay.
                let to = if self.mark == Mark::Marker { own * (0.35 + 0.65 * colour / 255.0) } else { colour };
                pixel.0[part] = (own + (to - own) * ink).round() as u8;
            }
            if self.mark != Mark::Marker {
                pixel.0[3] = pixel.0[3].max((ink * 255.0) as u8);
            }
        }
    }
}

/// White words on a dark band, or with a dark edge, so that they can be read on
/// any picture.
pub fn write(picture: &mut RgbaImage, words: &str, top: bool, size: u8, plain: bool) {
    let Ok(font) = FontRef::try_from_slice(include_bytes!("../../../assets/AtkinsonHyperlegible-Bold.ttf")) else { return };
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let wide = |size: f32| {
        let font = font.as_scaled(PxScale::from(size));
        words.chars().map(|letter| font.h_advance(font.scaled_glyph(letter).id)).sum::<f32>()
    };
    let size = w.min(h) * [0.055, 0.085, 0.14][usize::from(size.min(2))];
    let size = size * (w * 0.92 / wide(size)).min(1.0);
    let band = size * 1.5;
    let start = if top { 0.0 } else { h - band };
    if !plain {
        for y in start.max(0.0) as u32..((start + band) as u32).min(picture.height()) {
            for x in 0..picture.width() {
                let pixel = picture.get_pixel_mut(x, y);
                for part in &mut pixel.0[..3] {
                    *part = (f32::from(*part) * 0.3) as u8;
                }
                pixel.0[3] = pixel.0[3].max(178);
            }
        }
    }
    let scaled = font.as_scaled(PxScale::from(size));
    let base = start + (band + scaled.ascent() + scaled.descent()) / 2.0;
    let mut letters = |by: Spot, colour: f32| {
        let mut x = (w - wide(size)) / 2.0;
        for letter in words.chars() {
            let mut glyph = scaled.scaled_glyph(letter);
            glyph.position = ab_glyph::point(x + by.0, base + by.1);
            x += scaled.h_advance(glyph.id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let place = outline.px_bounds();
            outline.draw(|dx, dy, ink| {
                let (x, y) = (place.min.x + dx as f32, place.min.y + dy as f32);
                if x >= 0.0 && y >= 0.0 && x < w && y < h {
                    let pixel = picture.get_pixel_mut(x as u32, y as u32);
                    let ink = ink.min(1.0);
                    for part in &mut pixel.0[..3] {
                        *part = (f32::from(*part) * (1.0 - ink) + colour * ink).round() as u8;
                    }
                    pixel.0[3] = pixel.0[3].max((ink * 255.0) as u8);
                }
            });
        }
    };
    if plain {
        let edge = (size * 0.05).max(1.0);
        for step in 0..12 {
            let (sin, cos) = (step as f32 / 12.0 * std::f32::consts::TAU).sin_cos();
            letters((cos * edge, sin * edge), 0.0);
        }
    }
    letters((0.0, 0.0), 255.0);
}
