//! Changes to one picture. The picture itself is never touched: every change is
//! kept as a list of wishes, and the result is saved as a new picture.

use crate::theme;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq, Debug)]
pub struct Changes {
    /// Quarter turns to the right.
    pub turns: u8,
    pub mirror: bool,
    /// Degrees, to make a sloping picture level.
    pub tilt: i8,
    /// The part that is kept: left, top, right and bottom, from 0 to 1.
    pub keep: [f32; 4],
    /// From -6 to 6, and nothing at 0.
    pub light: i8,
    pub contrast: i8,
    pub colour: i8,
    pub warmth: i8,
    pub better: bool,
    pub sharper: bool,
    pub grey: bool,
    /// Places in the picture as it was taken, from 0 to 1.
    pub eyes: Vec<(f32, f32)>,
    pub words: String,
    pub words_at_top: bool,
}

impl Default for Changes {
    fn default() -> Self {
        Self {
            turns: 0,
            mirror: false,
            tilt: 0,
            keep: WHOLE,
            light: 0,
            contrast: 0,
            colour: 0,
            warmth: 0,
            better: false,
            sharper: false,
            grey: false,
            eyes: Vec::new(),
            words: String::new(),
            words_at_top: false,
        }
    }
}

pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// Never cut down to less than this much of the picture.
pub const LEAST: f32 = 0.1;

impl Changes {
    /// Width and height once it is turned.
    fn turned(&self, w: f32, h: f32) -> (f32, f32) {
        if self.turns % 2 == 1 { (h, w) } else { (w, h) }
    }

    /// Where a point of the turned picture came from in the picture as it was
    /// taken. Both are in pixels, for a picture of this size.
    fn back(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
        let (tw, th) = self.turned(w, h);
        let (mut x, mut y) = (x, y);
        if self.tilt != 0 {
            let angle = f32::from(self.tilt).to_radians();
            // Made a little larger, so that there are no empty corners.
            let grow = angle.cos() + tw.max(th) / tw.min(th) * angle.sin().abs();
            let (dx, dy) = ((x - tw / 2.0) / grow, (y - th / 2.0) / grow);
            (x, y) = (tw / 2.0 + dx * angle.cos() + dy * angle.sin(), th / 2.0 - dx * angle.sin() + dy * angle.cos());
        }
        if self.mirror {
            x = tw - x;
        }
        match self.turns % 4 {
            0 => (x, y),
            1 => (y, h - x),
            2 => (w - x, h - y),
            _ => (w - y, x),
        }
    }

    /// Where somebody pressed, from 0 to 1 across what they see, in the picture
    /// as it was taken.
    pub fn pressed(&self, x: f32, y: f32, picture: &RgbaImage) -> (f32, f32) {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let (tw, th) = self.turned(w, h);
        let [left, top, right, bottom] = self.keep;
        let (x, y) = self.back((left + x * (right - left)) * tw, (top + y * (bottom - top)) * th, w, h);
        ((x / w).clamp(0.0, 1.0), (y / h).clamp(0.0, 1.0))
    }

    pub fn apply(&self, picture: &RgbaImage) -> RgbaImage {
        let mended;
        let picture = if self.eyes.is_empty() {
            picture
        } else {
            mended = mend_eyes(picture, &self.eyes);
            &mended
        };
        let mut done = self.shape(picture);
        self.tones(&mut done);
        if self.sharper {
            done = sharpen(&done);
        }
        if !self.words.trim().is_empty() {
            write(&mut done, self.words.trim(), self.words_at_top);
        }
        done
    }

    fn shape(&self, picture: &RgbaImage) -> RgbaImage {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let (tw, th) = self.turned(w, h);
        let [left, top, right, bottom] = self.keep;
        let (left, top) = ((left * tw).round(), (top * th).round());
        let size = (((right * tw).round() - left).max(1.0) as u32, ((bottom * th).round() - top).max(1.0) as u32);
        let last = (picture.width() - 1, picture.height() - 1);
        RgbaImage::from_fn(size.0, size.1, |x, y| {
            let (x, y) = self.back(left + x as f32 + 0.5, top + y as f32 + 0.5, w, h);
            if self.tilt == 0 {
                return *picture.get_pixel((x as u32).min(last.0), (y as u32).min(last.1));
            }
            // Between four points, so that slopes stay smooth.
            let (x, y) = ((x - 0.5).clamp(0.0, last.0 as f32), (y - 0.5).clamp(0.0, last.1 as f32));
            let (x0, y0) = (x as u32, y as u32);
            let (fx, fy) = (x.fract(), y.fract());
            let at = |x: u32, y: u32| picture.get_pixel(x.min(last.0), y.min(last.1)).0;
            let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
            Rgba(std::array::from_fn(|part| {
                let row = |a: [u8; 4], b: [u8; 4]| f32::from(a[part]) * (1.0 - fx) + f32::from(b[part]) * fx;
                (row(a, b) * (1.0 - fy) + row(c, d) * fy).round() as u8
            }))
        })
    }

    fn tones(&self, picture: &mut RgbaImage) {
        let (dark, bright) = if self.better { ends(picture) } else { (0.0, 1.0) };
        let light = 2f32.powf(-f32::from(self.light) * 0.16);
        let contrast = 1.0 + f32::from(self.contrast) * 0.09;
        let warm = f32::from(self.warmth) * 0.022;
        let table = |warm: f32| -> [f32; 256] {
            std::array::from_fn(|value| {
                let value = ((value as f32 / 255.0 - dark) / (bright - dark)).clamp(0.0, 1.0);
                ((value.powf(light) - 0.5) * contrast + 0.5) * (1.0 + warm)
            })
        };
        let tables = [table(warm), table(0.0), table(-warm)];
        let colour = if self.grey { 0.0 } else { (1.0 + f32::from(self.colour) * 0.15) * if self.better { 1.08 } else { 1.0 } };
        for pixel in picture.pixels_mut() {
            let [r, g, b] = [0, 1, 2].map(|part| tables[part][usize::from(pixel.0[part])]);
            let grey = 0.299 * r + 0.587 * g + 0.114 * b;
            for (part, value) in [r, g, b].into_iter().enumerate() {
                pixel.0[part] = ((grey + (value - grey) * colour).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
}

/// How dark and how bright the picture really is, leaving out odd points.
fn ends(picture: &RgbaImage) -> (f32, f32) {
    let mut counts = [0usize; 256];
    for pixel in picture.pixels() {
        let [r, g, b, _] = pixel.0.map(usize::from);
        counts[(r * 299 + g * 587 + b * 114) / 1000] += 1;
    }
    let few = counts.iter().sum::<usize>() / 200;
    let past = |values: &[usize]| {
        let mut seen = 0;
        values.iter().position(|count| {
            seen += count;
            seen > few
        })
    };
    let dark = past(&counts).unwrap_or(0) as f32 / 255.0;
    counts.reverse();
    let bright = 1.0 - past(&counts).unwrap_or(0) as f32 / 255.0;
    // A picture that is meant to be dark, or foggy, is not pulled all the way.
    let (dark, bright) = (dark.min(0.22), bright.max(0.62));
    (dark, bright)
}

fn sharpen(picture: &RgbaImage) -> RgbaImage {
    let (w, h) = picture.dimensions();
    let at = |x: u32, y: u32, part: usize| f32::from(picture.get_pixel(x.min(w - 1), y.min(h - 1)).0[part]);
    RgbaImage::from_fn(w, h, |x, y| {
        let middle = picture.get_pixel(x, y).0;
        Rgba(std::array::from_fn(|part| {
            if part == 3 {
                return middle[3];
            }
            let around = at(x.saturating_sub(1), y, part) + at(x + 1, y, part) + at(x, y.saturating_sub(1), part) + at(x, y + 1, part);
            let own = f32::from(middle[part]);
            (own + (own - around / 4.0) * 0.9).clamp(0.0, 255.0) as u8
        }))
    })
}

/// Only what is really red near each place is changed.
fn mend_eyes(picture: &RgbaImage, eyes: &[(f32, f32)]) -> RgbaImage {
    let mut picture = picture.clone();
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let r = (w.min(h) * 0.03).max(3.0);
    for (x, y) in eyes {
        let (x, y) = (x * w, y * h);
        for py in (y - r).max(0.0) as u32..((y + r) as u32).min(picture.height()) {
            for px in (x - r).max(0.0) as u32..((x + r) as u32).min(picture.width()) {
                let pixel = picture.get_pixel_mut(px, py);
                let [red, green, blue, _] = pixel.0.map(f32::from);
                let rest = (green + blue) / 2.0;
                if (px as f32 - x).hypot(py as f32 - y) <= r && red > 60.0 && red > rest * 1.6 {
                    pixel.0[..3].copy_from_slice(&[(rest * 0.8) as u8, (rest * 0.8) as u8, (rest * 0.85) as u8]);
                }
            }
        }
    }
    picture
}

/// White words on a dark band, so that they can be read on any picture.
fn write(picture: &mut RgbaImage, words: &str, top: bool) {
    let Ok(font) = FontRef::try_from_slice(theme::letters(companion_core::settings::Lettering::Clear).1) else { return };
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let wide = |size: f32| {
        let font = font.as_scaled(PxScale::from(size));
        words.chars().map(|letter| font.h_advance(font.scaled_glyph(letter).id)).sum::<f32>()
    };
    let size = w.min(h) * 0.085;
    let size = size * (w * 0.92 / wide(size)).min(1.0);
    let band = size * 1.5;
    let start = if top { 0.0 } else { h - band };
    for y in start.max(0.0) as u32..((start + band) as u32).min(picture.height()) {
        for x in 0..picture.width() {
            let pixel = picture.get_pixel_mut(x, y);
            for part in &mut pixel.0[..3] {
                *part = (f32::from(*part) * 0.3) as u8;
            }
        }
    }
    let scaled = font.as_scaled(PxScale::from(size));
    let mut x = (w - wide(size)) / 2.0;
    let base = start + (band + scaled.ascent() + scaled.descent()) / 2.0;
    for letter in words.chars() {
        let mut glyph = scaled.scaled_glyph(letter);
        glyph.position = ab_glyph::point(x, base);
        x += scaled.h_advance(glyph.id);
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let place = outline.px_bounds();
        outline.draw(|dx, dy, ink| {
            let (x, y) = (place.min.x + dx as f32, place.min.y + dy as f32);
            if x >= 0.0 && y >= 0.0 && x < w && y < h {
                let pixel = picture.get_pixel_mut(x as u32, y as u32);
                for part in &mut pixel.0[..3] {
                    *part = (f32::from(*part) * (1.0 - ink) + 255.0 * ink).round().min(255.0) as u8;
                }
            }
        });
    }
}

/// "Garden.jpg" is saved as "Garden (changed).jpg", or "(changed 2)" after that.
pub fn new_name(path: &Path) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = name.split(" (changed").next().unwrap_or(&name).to_owned();
    // Pictures with see-through parts and drawings stay exact.
    let ending = if path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("png")) { "png" } else { "jpg" };
    let folder = path.parent().unwrap_or(Path::new("."));
    (1..).map(|count| folder.join(if count == 1 { format!("{name} (changed).{ending}") } else { format!("{name} (changed {count}).{ending}") })).find(|path| !path.exists()).unwrap_or_default()
}

pub fn save(from: &Path, changes: &Changes) -> Option<PathBuf> {
    let picture = crate::pages::photos::read_whole(from, u32::MAX)?;
    let done = changes.apply(&picture);
    let path = new_name(from);
    let kept = if path.extension().is_some_and(|ending| ending == "png") {
        done.save(&path)
    } else {
        std::fs::File::create_new(&path).map_err(image::ImageError::IoError).and_then(|file| {
            let mut file = std::io::BufWriter::new(file);
            image::DynamicImage::ImageRgba8(done).into_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 93))?;
            std::io::Write::flush(&mut file).map_err(image::ImageError::IoError)
        })
    };
    if kept.is_err() {
        // Half a picture is worse than none.
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red at the top left, green at the top right, blue at the bottom left.
    fn picture() -> RgbaImage {
        RgbaImage::from_fn(40, 20, |x, y| match (x < 20, y < 10) {
            (true, true) => Rgba([200, 30, 30, 255]),
            (false, true) => Rgba([30, 200, 30, 255]),
            (true, false) => Rgba([30, 30, 200, 255]),
            _ => Rgba([120, 120, 120, 255]),
        })
    }

    #[test]
    fn turning_mirroring_and_cutting_put_things_where_they_belong() {
        let red = |changes: &Changes, x: u32, y: u32| changes.apply(&picture()).get_pixel(x, y).0[0] == 200;
        let right = Changes { turns: 1, ..Changes::default() };
        assert_eq!(right.apply(&picture()).dimensions(), (20, 40));
        assert!(red(&right, 18, 2) && !red(&right, 2, 2), "the top left goes to the top right");
        assert!(red(&Changes { turns: 2, ..Changes::default() }, 38, 18) && red(&Changes { turns: 3, ..Changes::default() }, 2, 38));
        assert!(red(&Changes { mirror: true, ..Changes::default() }, 38, 2));
        let cut = Changes { keep: [0.5, 0.0, 1.0, 0.5], ..Changes::default() };
        let done = cut.apply(&picture());
        assert!(done.dimensions() == (20, 10) && done.pixels().all(|pixel| pixel.0[1] == 200));
        // A press on what is shown finds the same place in the original.
        let both = Changes { turns: 1, mirror: true, ..Changes::default() };
        let (x, y) = both.pressed(0.05, 0.05, &picture());
        assert!(red(&both, 1, 2) && x < 0.1 && y < 0.1, "{x} {y}");
    }

    #[test]
    fn tilting_leaves_no_empty_corners() {
        let plain = RgbaImage::from_pixel(60, 40, Rgba([90, 120, 150, 255]));
        for tilt in [-12, 3, 12] {
            let done = Changes { tilt, ..Changes::default() }.apply(&plain);
            assert!(done.dimensions() == (60, 40) && done.pixels().all(|pixel| *pixel == Rgba([90, 120, 150, 255])));
            // The corners come from inside the picture.
            for (x, y) in [(0.0, 0.0), (60.0, 0.0), (0.0, 40.0), (60.0, 40.0)] {
                let (x, y) = Changes { tilt, ..Changes::default() }.back(x, y, 60.0, 40.0);
                assert!((-0.6..=60.6).contains(&x) && (-0.6..=40.6).contains(&y), "{tilt}: {x} {y}");
            }
        }
    }

    #[test]
    fn light_and_colour_change_the_right_way() {
        assert_eq!(Changes::default().apply(&picture()), picture(), "nothing asked for, nothing changed");
        let dull = RgbaImage::from_fn(100, 10, |x, _| Rgba([(80 + x / 2) as u8, (70 + x / 2) as u8, (60 + x / 2) as u8, 255]));
        let average = |picture: &RgbaImage| picture.pixels().map(|pixel| u32::from(pixel.0[1])).sum::<u32>() / 1000;
        let with = |changes: Changes| changes.apply(&dull);
        assert!(average(&with(Changes { light: 2, ..Changes::default() })) > average(&dull) + 10);
        assert!(average(&with(Changes { light: -2, ..Changes::default() })) + 10 < average(&dull));
        assert!(with(Changes { grey: true, ..Changes::default() }).pixels().all(|pixel| pixel.0[0] == pixel.0[2]));
        let better = with(Changes { better: true, ..Changes::default() });
        let range = |picture: &RgbaImage| picture.get_pixel(99, 0).0[1] - picture.get_pixel(0, 0).0[1];
        assert!(range(&better) > range(&dull) + 20);
        let warm = with(Changes { warmth: 4, ..Changes::default() }).get_pixel(50, 5).0;
        assert!(warm[0] > dull.get_pixel(50, 5).0[0] && warm[2] < dull.get_pixel(50, 5).0[2]);
    }

    #[test]
    fn red_eyes_are_mended_and_words_are_written() {
        let mut face = RgbaImage::from_pixel(200, 200, Rgba([210, 170, 150, 255]));
        for y in 98..103 {
            for x in 98..103 {
                face.put_pixel(x, y, Rgba([200, 40, 40, 255]));
            }
        }
        let done = Changes { eyes: vec![(0.5, 0.5)], ..Changes::default() }.apply(&face);
        assert!(done.get_pixel(100, 100).0[0] < 60 && *done.get_pixel(95, 100) == Rgba([210, 170, 150, 255]));
        let done = Changes { words: "Summer 1974".into(), ..Changes::default() }.apply(&face);
        assert!(done.enumerate_pixels().any(|(_, y, pixel)| y > 170 && pixel.0[..3] == [255, 255, 255]) && done.get_pixel(100, 50) == face.get_pixel(100, 50));
    }

    #[test]
    fn the_original_is_never_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Garden.jpg");
        image::DynamicImage::ImageRgba8(picture()).into_rgb8().save(&path).unwrap();
        let before = std::fs::read(&path).unwrap();
        let first = save(&path, &Changes { turns: 1, ..Changes::default() }).unwrap();
        let second = save(&first, &Changes { grey: true, ..Changes::default() }).unwrap();
        assert_eq!((first.file_name().unwrap(), second.file_name().unwrap()), ("Garden (changed).jpg".as_ref(), "Garden (changed 2).jpg".as_ref()));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(image::open(&second).unwrap().into_rgb8().dimensions(), (20, 40));
    }
}
