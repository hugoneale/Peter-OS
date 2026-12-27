//! Changes to one picture, without any other program. The picture itself is
//! never touched: every change is kept as a list of wishes, in the measures of
//! the picture as it was taken, and the result is saved as a new picture.

mod behind;
mod ink;
mod keep;
mod know;
mod mend;
mod tones;

pub use behind::{Behind, How};
pub use ink::{Line, Mark};
pub use keep::{Facts, facts, new_name, read, read_bytes, save};
pub use know::{Advice, advice, level};
pub use tones::{Glow, LOOKS, Lamp, MOST_LAMPS};

use image::{Rgba, RgbaImage};

/// A place in the picture as it was taken, from 0 to 1 across and down.
pub type Spot = (f32, f32);

/// Where a brush went, and how wide it was as a part of the shorter side.
#[derive(Clone, PartialEq, Debug)]
pub struct Brush {
    pub spots: Vec<Spot>,
    pub width: f32,
}

/// The slow part, which is worked out once and kept while the rest changes.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Deep {
    pub eyes: Vec<Spot>,
    /// Things that are rubbed out.
    pub gone: Vec<Brush>,
    pub behind: Behind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Size {
    #[default]
    AsItIs,
    Email,
    Half,
    Twice,
    FourTimes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    /// The same as the first one.
    #[default]
    Same,
    Jpg,
    Png,
}

/// Everything with a middle goes from -100 to 100, and is nothing at 0.
#[derive(Clone, PartialEq, Debug)]
pub struct Changes {
    pub deep: Deep,
    /// Quarter turns to the right.
    pub turns: u8,
    pub mirror: bool,
    /// Tenths of a degree, to make a sloping picture level.
    pub tilt: i16,
    /// The part that is kept: left, top, right and bottom, from 0 to 1.
    pub keep: [f32; 4],
    /// Light, colours and contrast put right by themselves, from 0 to 100.
    pub better: i16,
    pub exposure: i16,
    pub light: i16,
    pub contrast: i16,
    pub bright_parts: i16,
    pub dark_parts: i16,
    pub edges: i16,
    pub colour: i16,
    pub warmth: i16,
    pub tint: i16,
    /// From 0 to 100.
    pub sharp: i16,
    pub grey: bool,
    /// One of `LOOKS`, and how much of it from 0 to 100.
    pub look: usize,
    pub look_much: i16,
    pub lamps: Vec<Lamp>,
    /// How dark it is away from the lamps, from 0 to 100.
    pub dusk: i16,
    pub lines: Vec<Line>,
    pub words: String,
    pub words_at_top: bool,
    /// 0, 1 or 2.
    pub words_size: u8,
    /// Without the dark band.
    pub words_plain: bool,
    pub size: Size,
    pub sort: Sort,
    /// A smaller file, a little less exact.
    pub light_file: bool,
}

impl Default for Changes {
    fn default() -> Self {
        Self {
            deep: Deep::default(),
            turns: 0,
            mirror: false,
            tilt: 0,
            keep: WHOLE,
            better: 0,
            exposure: 0,
            light: 0,
            contrast: 0,
            bright_parts: 0,
            dark_parts: 0,
            edges: 0,
            colour: 0,
            warmth: 0,
            tint: 0,
            sharp: 0,
            grey: false,
            look: 0,
            look_much: 100,
            lamps: Vec::new(),
            dusk: 0,
            lines: Vec::new(),
            words: String::new(),
            words_at_top: false,
            words_size: 1,
            words_plain: false,
            size: Size::AsItIs,
            sort: Sort::Same,
            light_file: false,
        }
    }
}

pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// Never cut down to less than this much of the picture.
pub const LEAST: f32 = 0.1;
/// The most points in a picture that is made larger.
const MOST_POINTS: f32 = 50_000_000.0;
pub const MOST_TILT: i16 = 450;

impl Changes {
    /// Width and height once it is turned.
    pub fn turned(&self, w: f32, h: f32) -> (f32, f32) {
        if self.turns % 2 == 1 { (h, w) } else { (w, h) }
    }

    /// Made a little larger when it is tilted, so that there are no empty corners.
    fn grown(&self, w: f32, h: f32) -> f32 {
        let angle = (f32::from(self.tilt) / 10.0).to_radians();
        angle.cos() + w.max(h) / w.min(h) * angle.sin().abs()
    }

    /// Where a point of the turned picture came from in the picture as it was
    /// taken. Both are in pixels, for a picture of this size.
    fn back(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
        let (tw, th) = self.turned(w, h);
        let (mut x, mut y) = (x, y);
        if self.tilt != 0 {
            let (sin, cos) = (f32::from(self.tilt) / 10.0).to_radians().sin_cos();
            let grow = self.grown(w, h);
            let (dx, dy) = ((x - tw / 2.0) / grow, (y - th / 2.0) / grow);
            (x, y) = (tw / 2.0 + dx * cos + dy * sin, th / 2.0 - dx * sin + dy * cos);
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

    /// The other way: where a point of the picture as it was taken goes.
    fn forth(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
        let (tw, th) = self.turned(w, h);
        let (mut x, mut y) = match self.turns % 4 {
            0 => (x, y),
            1 => (h - y, x),
            2 => (w - x, h - y),
            _ => (y, w - x),
        };
        if self.mirror {
            x = tw - x;
        }
        if self.tilt != 0 {
            let (sin, cos) = (f32::from(self.tilt) / 10.0).to_radians().sin_cos();
            let grow = self.grown(w, h);
            let (dx, dy) = (x - tw / 2.0, y - th / 2.0);
            (x, y) = (tw / 2.0 + (dx * cos - dy * sin) * grow, th / 2.0 + (dx * sin + dy * cos) * grow);
        }
        (x, y)
    }

    /// Where somebody pressed, from 0 to 1 across what they see, in the picture
    /// as it was taken.
    pub fn pressed(&self, x: f32, y: f32, picture: &RgbaImage) -> Spot {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let (tw, th) = self.turned(w, h);
        let [left, top, right, bottom] = self.keep;
        let (x, y) = self.back((left + x * (right - left)) * tw, (top + y * (bottom - top)) * th, w, h);
        ((x / w).clamp(0.0, 1.0), (y / h).clamp(0.0, 1.0))
    }

    /// The other way: where a place in the picture is seen, from 0 to 1.
    pub fn seen(&self, (x, y): Spot, picture: &RgbaImage) -> Spot {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let (tw, th) = self.turned(w, h);
        let [left, top, right, bottom] = self.keep;
        let (x, y) = self.forth(x * w, y * h, w, h);
        ((x / tw - left) / (right - left), (y / th - top) / (bottom - top))
    }

    pub fn turn(&mut self, quarters: u8) {
        for _ in 0..quarters % 4 {
            self.turns = (self.turns + 1) % 4;
            let [left, top, right, bottom] = self.keep;
            self.keep = [1.0 - bottom, left, 1.0 - top, right];
        }
        // The turn is done before the mirror, which would send it the other way.
        if self.mirror && quarters % 2 == 1 {
            self.turns = (self.turns + 2) % 4;
        }
    }

    pub fn flip_across(&mut self) {
        self.mirror ^= true;
        self.tilt = -self.tilt;
        self.keep = [1.0 - self.keep[2], self.keep[1], 1.0 - self.keep[0], self.keep[3]];
    }

    pub fn flip_over(&mut self) {
        self.mirror ^= true;
        self.turns = (self.turns + 2) % 4;
        self.tilt = -self.tilt;
        self.keep = [self.keep[0], 1.0 - self.keep[3], self.keep[2], 1.0 - self.keep[1]];
    }

    /// Everything, on a picture of any size. `small` is the copy that is shown
    /// while choosing, so that what is saved is what was seen.
    pub fn apply(&self, picture: &RgbaImage, small: &RgbaImage) -> RgbaImage {
        let base = self.deep.apply(picture, small);
        let done = self.finish(base.as_ref().unwrap_or(picture));
        let (w, h) = self.saved_size(done.width(), done.height());
        if (w, h) == done.dimensions() {
            return done;
        }
        if w < done.width() {
            return image::imageops::thumbnail(&done, w, h);
        }
        let mut large = image::imageops::resize(&done, w, h, image::imageops::FilterType::CatmullRom);
        tones::sharpen(&mut large, 0.5);
        large
    }

    /// How large a picture of this size is once it is saved.
    pub fn saved_size(&self, w: u32, h: u32) -> (u32, u32) {
        let (fw, fh) = (w as f32, h as f32);
        let by = match self.size {
            Size::AsItIs => 1.0,
            Size::Email => (1600.0 / fw.max(fh)).min(1.0),
            Size::Half => 0.5,
            Size::Twice => 2.0,
            Size::FourTimes => 4.0,
        };
        let by = if by > 1.0 { by.min((MOST_POINTS / (fw * fh)).sqrt()).max(1.0) } else { by };
        (((fw * by).round() as u32).max(1), ((fh * by).round() as u32).max(1))
    }

    /// How large what is kept of a picture is, before it is made another size.
    pub fn kept_size(&self, w: u32, h: u32) -> (u32, u32) {
        let (tw, th) = self.turned(w as f32, h as f32);
        let [left, top, right, bottom] = self.keep;
        (((right * tw).round() - (left * tw).round()).max(1.0) as u32, ((bottom * th).round() - (top * th).round()).max(1.0) as u32)
    }

    /// All but the slow part.
    pub fn finish(&self, base: &RgbaImage) -> RgbaImage {
        let mut done = self.shape(base);
        self.tones(&mut done);
        if self.sharp > 0 {
            tones::sharpen(&mut done, f32::from(self.sharp) / 100.0 * 1.6);
        }
        let (w, h) = (base.width() as f32, base.height() as f32);
        let (tw, th) = self.turned(w, h);
        let corner = ((self.keep[0] * tw).round(), (self.keep[1] * th).round());
        let place = |(x, y): Spot| {
            let (x, y) = self.forth(x * w, y * h, w, h);
            (x - corner.0, y - corner.1)
        };
        // How long the shorter side is, as it is drawn.
        let side = w.min(h) * if self.tilt == 0 { 1.0 } else { self.grown(w, h) };
        self.lights(&mut done, side, &place);
        for line in &self.lines {
            line.draw(&mut done, side, &place);
        }
        if !self.words.trim().is_empty() {
            ink::write(&mut done, self.words.trim(), self.words_at_top, self.words_size, self.words_plain);
        }
        done
    }

    fn shape(&self, picture: &RgbaImage) -> RgbaImage {
        if self.turns % 4 == 0 && !self.mirror && self.tilt == 0 && self.keep == WHOLE {
            return picture.clone();
        }
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let (tw, th) = self.turned(w, h);
        let (left, top) = ((self.keep[0] * tw).round(), (self.keep[1] * th).round());
        let size = self.kept_size(picture.width(), picture.height());
        let last = (picture.width() - 1, picture.height() - 1);
        let mut done = RgbaImage::new(size.0, size.1);
        rows(&mut done, |y, row| {
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let (x, y) = self.back(left + x as f32 + 0.5, top + y as f32 + 0.5, w, h);
                if self.tilt == 0 {
                    pixel.copy_from_slice(&picture.get_pixel((x as u32).min(last.0), (y as u32).min(last.1)).0);
                } else {
                    // Between four points, so that slopes stay smooth.
                    pixel.copy_from_slice(&between(picture, x - 0.5, y - 0.5).map(|part| part.round() as u8));
                }
            }
        });
        done
    }
}

impl Deep {
    /// Nothing when there is nothing to do.
    pub fn apply(&self, picture: &RgbaImage, small: &RgbaImage) -> Option<RgbaImage> {
        if *self == Self::default() || self.eyes.is_empty() && self.gone.is_empty() && self.behind.how == How::Leave {
            return None;
        }
        let mut done = picture.clone();
        mend::eyes(&mut done, &self.eyes);
        let mut small = small.clone();
        mend::eyes(&mut small, &self.eyes);
        if !self.gone.is_empty()
            && let Some(plan) = mend::Plan::new(&small, &self.gone)
        {
            plan.fill(&mut done);
            plan.fill(&mut small);
        }
        self.behind.apply(&mut done, &small);
        Some(done)
    }
}

/// The colour between four points. The place is held inside the picture.
fn between(picture: &RgbaImage, x: f32, y: f32) -> [f32; 4] {
    let last = (picture.width() - 1, picture.height() - 1);
    let (x, y) = (x.clamp(0.0, last.0 as f32), y.clamp(0.0, last.1 as f32));
    let (x0, y0) = (x as u32, y as u32);
    let (fx, fy) = (x.fract(), y.fract());
    let at = |x: u32, y: u32| picture.get_pixel(x.min(last.0), y.min(last.1)).0;
    let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
    std::array::from_fn(|part| {
        let row = |a: [u8; 4], b: [u8; 4]| f32::from(a[part]) * (1.0 - fx) + f32::from(b[part]) * fx;
        row(a, b) * (1.0 - fy) + row(c, d) * fy
    })
}

/// Works on every row, with as many threads as the computer has.
fn rows(picture: &mut RgbaImage, work: impl Fn(u32, &mut [u8]) + Sync) {
    let wide = picture.width() as usize * 4;
    let high = picture.height() as usize;
    if wide == 0 || high == 0 {
        return;
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8);
    let share = high.div_ceil(threads);
    std::thread::scope(|scope| {
        for (part, piece) in picture.chunks_mut(wide * share).enumerate() {
            let work = &work;
            scope.spawn(move || {
                for (y, row) in piece.chunks_exact_mut(wide).enumerate() {
                    work((part * share + y) as u32, row);
                }
            });
        }
    });
}

/// Moves one side of the frame, always leaving some of the picture.
pub fn move_side(frame: &mut [f32; 4], side: usize, to: f32) {
    frame[side] = if side < 2 { to.clamp(0.0, frame[side + 2] - LEAST) } else { to.clamp(frame[side - 2] + LEAST, 1.0) };
}

/// The largest frame of this shape around the same middle. `shape` is the width
/// for each part of the height, where both are parts of the picture.
pub fn shaped(frame: [f32; 4], shape: f32) -> [f32; 4] {
    let middle = ((frame[0] + frame[2]) / 2.0, (frame[1] + frame[3]) / 2.0);
    let (wide, high) = if shape > 1.0 { (1.0, 1.0 / shape) } else { (shape, 1.0) };
    let left = (middle.0 - wide / 2.0).clamp(0.0, 1.0 - wide);
    let top = (middle.1 - high / 2.0).clamp(0.0, 1.0 - high);
    [left, top, left + wide, top + high]
}

/// Moves one corner. With a shape, the corner across from it stays, and the
/// frame keeps its shape inside the picture.
pub fn move_corner(frame: &mut [f32; 4], across: usize, down: usize, (x, y): Spot, shape: Option<f32>) {
    let Some(shape) = shape else {
        move_side(frame, across, x);
        return move_side(frame, down, y);
    };
    let (still_x, still_y) = (frame[2 - across], frame[4 - down]);
    let room = (if across == 0 { still_x } else { 1.0 - still_x }, if down == 1 { still_y } else { 1.0 - still_y });
    let most = room.0.min(room.1 * shape);
    let wide = (x - still_x).abs().max((y - still_y).abs() * shape).max(LEAST.max(LEAST * shape)).min(most);
    let high = wide / shape;
    frame[across] = if across == 0 { still_x - wide } else { still_x + wide };
    frame[down] = if down == 1 { still_y - high } else { still_y + high };
}

/// Moves the whole frame, and stops at the edges.
pub fn move_frame(frame: &mut [f32; 4], by: Spot) {
    let x = by.0.clamp(-frame[0], 1.0 - frame[2]);
    let y = by.1.clamp(-frame[1], 1.0 - frame[3]);
    *frame = [frame[0] + x, frame[1] + y, frame[2] + x, frame[3] + y];
}

fn grey_of(pixel: &Rgba<u8>) -> f32 {
    (0.299 * f32::from(pixel.0[0]) + 0.587 * f32::from(pixel.0[1]) + 0.114 * f32::from(pixel.0[2])) / 255.0
}

#[cfg(test)]
mod tests;
