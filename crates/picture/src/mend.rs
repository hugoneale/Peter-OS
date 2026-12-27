//! Red eyes, and rubbing something out: the hole is filled with pieces from the
//! rest of the picture that fit around it.

use crate::{Brush, Spot, rows};
use image::{RgbaImage, imageops};

/// Only what is really red near each place is changed.
pub fn eyes(picture: &mut RgbaImage, eyes: &[Spot]) {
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
}

/// How far a place is from the line between two others.
pub(crate) fn far((x, y): Spot, (ax, ay): Spot, (bx, by): Spot) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let long = dx * dx + dy * dy;
    let along = if long > 0.0 { (((x - ax) * dx + (y - ay) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
    (x - ax - along * dx).hypot(y - ay - along * dy)
}

/// Marks where brushes went, in a picture of this size. `more` is added around.
pub(crate) fn brushed(brushes: &[Brush], w: usize, h: usize, more: f32) -> Vec<bool> {
    let mut marked = vec![false; w * h];
    let side = w.min(h) as f32;
    for brush in brushes {
        let r = (brush.width * side / 2.0 + more).max(0.75);
        let spots: Vec<Spot> = brush.spots.iter().map(|(x, y)| (x * w as f32, y * h as f32)).collect();
        for index in 0..spots.len().saturating_sub(1).max(1).min(spots.len()) {
            let (a, b) = (spots[index], *spots.get(index + 1).unwrap_or(&spots[index]));
            let (left, right) = ((a.0.min(b.0) - r).max(0.0) as usize, ((a.0.max(b.0) + r).max(0.0) as usize + 1).min(w));
            let (top, bottom) = ((a.1.min(b.1) - r).max(0.0) as usize, ((a.1.max(b.1) + r).max(0.0) as usize + 1).min(h));
            for y in top..bottom {
                for x in left..right {
                    if far((x as f32 + 0.5, y as f32 + 0.5), a, b) <= r {
                        marked[y * w + x] = true;
                    }
                }
            }
        }
    }
    marked
}

/// Half the width of the pieces that are compared.
const R: i32 = 3;
/// Worked out on a copy no larger than this.
const WORK: u32 = 640;

/// The same sum every time, so that what is saved is what was seen.
struct Dice(u32);

impl Dice {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn between(&mut self, from: i32, to: i32) -> i32 {
        from + (self.next() % (to - from + 1).max(1) as u32) as i32
    }
}

struct Level {
    w: i32,
    h: i32,
    colours: Vec<[f32; 3]>,
    hole: Vec<bool>,
    /// Pieces around these places are whole, and can be copied from.
    whole: Vec<bool>,
}

impl Level {
    fn new(picture: &RgbaImage, hole: Vec<bool>) -> Self {
        let (w, h) = (picture.width() as i32, picture.height() as i32);
        // Added up along rows and columns, so that each piece is one sum.
        let wide = w as usize + 1;
        let mut sums = vec![0u32; wide * (h as usize + 1)];
        for y in 0..h as usize {
            for x in 0..w as usize {
                sums[(y + 1) * wide + x + 1] = sums[y * wide + x + 1] + sums[(y + 1) * wide + x] - sums[y * wide + x] + u32::from(hole[y * w as usize + x]);
            }
        }
        let whole = (0..w * h)
            .map(|at| {
                let (x, y) = (at % w, at / w);
                if x < R || y < R || x >= w - R || y >= h - R {
                    return false;
                }
                let sum = |x: i32, y: i32| sums[y as usize * wide + x as usize];
                sum(x + R + 1, y + R + 1) + sum(x - R, y - R) == sum(x - R, y + R + 1) + sum(x + R + 1, y - R)
            })
            .collect();
        let colours = picture.pixels().map(|pixel| [0, 1, 2].map(|part| f32::from(pixel.0[part]))).collect();
        Self { w, h, colours, hole, whole }
    }

    fn at(&self, x: i32, y: i32) -> usize {
        (y * self.w + x) as usize
    }

    /// How unlike the piece here is to the piece there.
    fn unlike(&self, x: i32, y: i32, there: (i32, i32), best: f32) -> f32 {
        let (mut sum, mut count) = (0.0, 0.0);
        let limit = best * 49.0;
        for dy in -R..=R {
            if y + dy < 0 || y + dy >= self.h {
                continue;
            }
            for dx in -R..=R {
                if x + dx < 0 || x + dx >= self.w {
                    continue;
                }
                let (a, b) = (self.colours[self.at(x + dx, y + dy)], self.colours[self.at(there.0 + dx, there.1 + dy)]);
                sum += (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
                count += 1.0;
            }
            if sum > limit {
                return f32::MAX;
            }
        }
        sum / count
    }
}

/// Where each point of the hole is copied from.
pub struct Plan {
    w: i32,
    h: i32,
    brushes: Vec<Brush>,
    from: Vec<(i32, i32)>,
    known: Vec<bool>,
}

impl Plan {
    pub fn new(small: &RgbaImage, brushes: &[Brush]) -> Option<Self> {
        let longest = small.width().max(small.height());
        let size = |by: u32| (((small.width() * WORK.min(longest)) / longest / by).max(1), ((small.height() * WORK.min(longest)) / longest / by).max(1));
        let mut levels = Vec::new();
        for step in 0..6 {
            let (w, h) = size(1 << step);
            if w.min(h) < 24 && step > 0 {
                break;
            }
            let picture = imageops::thumbnail(small, w, h);
            let level = Level::new(&picture, brushed(brushes, w as usize, h as usize, 1.5));
            // Nothing is left to copy from when nearly all of it is rubbed out.
            if level.whole.iter().filter(|whole| **whole).count() < 40 {
                if step == 0 {
                    return None;
                }
                break;
            }
            levels.push(level);
        }
        let mut dice = Dice(0x2545_f491);
        let mut from: Vec<(i32, i32)> = Vec::new();
        let mut before = (0, 0);
        for (index, level) in levels.iter_mut().enumerate().rev() {
            let (w, h) = (level.w, level.h);
            // Every point whose piece touches the hole.
            let near: Vec<(i32, i32)> = (0..w * h)
                .map(|at| (at % w, at / w))
                .filter(|(x, y)| (-R..=R).any(|dy| (-R..=R).any(|dx| (0..w).contains(&(x + dx)) && (0..h).contains(&(y + dy)) && level.hole[level.at(x + dx, y + dy)])))
                .collect();
            let anywhere = |dice: &mut Dice, level: &Level| {
                for _ in 0..200 {
                    let spot = (dice.between(R, w - R - 1), dice.between(R, h - R - 1));
                    if level.whole[level.at(spot.0, spot.1)] {
                        return spot;
                    }
                }
                let at = level.whole.iter().position(|whole| *whole).unwrap_or(0) as i32;
                (at % w, at / w)
            };
            let mut now = vec![(-1, -1); (w * h) as usize];
            for (x, y) in &near {
                let old = (!from.is_empty()).then(|| {
                    let (ox, oy) = ((x * before.0 / w).min(before.0 - 1), (y * before.1 / h).min(before.1 - 1));
                    let (sx, sy) = from[(oy * before.0 + ox) as usize];
                    if sx < 0 { (-1, -1) } else { (x + (sx - ox) * w / before.0, y + (sy - oy) * h / before.1) }
                });
                let fits = |(sx, sy): (i32, i32)| (0..w).contains(&sx) && (0..h).contains(&sy) && level.whole[level.at(sx, sy)];
                now[level.at(*x, *y)] = old.filter(|spot| fits(*spot)).unwrap_or_else(|| anywhere(&mut dice, level));
            }
            if from.is_empty() {
                spread(level);
            } else {
                vote(level, &now, None);
            }
            let mut unlike = vec![f32::MAX; (w * h) as usize];
            for _ in 0..if index == 0 { 3 } else { 6 } {
                for (x, y) in &near {
                    let at = level.at(*x, *y);
                    unlike[at] = level.unlike(*x, *y, now[at], f32::MAX);
                }
                for round in 0..3 {
                    let step = if round % 2 == 0 { -1 } else { 1 };
                    let mut one = |x: i32, y: i32| {
                        let at = level.at(x, y);
                        let mut best = (unlike[at], now[at]);
                        let mut look = |spot: (i32, i32)| {
                            if (0..w).contains(&spot.0) && (0..h).contains(&spot.1) && spot != best.1 && level.whole[level.at(spot.0, spot.1)] {
                                let much = level.unlike(x, y, spot, best.0);
                                if much < best.0 {
                                    best = (much, spot);
                                }
                            }
                        };
                        // What fits the one beside it often fits here too.
                        for (nx, ny) in [(x + step, y), (x, y + step)] {
                            if (0..w).contains(&nx) && (0..h).contains(&ny) {
                                let there = now[level.at(nx, ny)];
                                if there.0 >= 0 {
                                    look((there.0 + x - nx, there.1 + y - ny));
                                }
                            }
                        }
                        let mut reach = w.max(h);
                        let around = now[at];
                        while reach > 1 {
                            look((dice.between(around.0 - reach, around.0 + reach), dice.between(around.1 - reach, around.1 + reach)));
                            reach /= 2;
                        }
                        (unlike[at], now[at]) = best;
                    };
                    if step < 0 {
                        near.iter().for_each(|(x, y)| one(*x, *y));
                    } else {
                        near.iter().rev().for_each(|(x, y)| one(*x, *y));
                    }
                }
                vote(level, &now, Some(&unlike));
            }
            from = now;
            before = (w, h);
        }
        let known = from.iter().map(|spot| spot.0 >= 0).collect();
        Some(Self { w: before.0, h: before.1, brushes: brushes.to_vec(), from, known })
    }

    /// Fills the hole in a picture of any size, from its own points.
    pub fn fill(&self, picture: &mut RgbaImage) {
        let first = picture.clone();
        let (w, h) = (picture.width() as usize, picture.height() as usize);
        let (across, down) = (w as f32 / self.w as f32, h as f32 / self.h as f32);
        let marked = brushed(&self.brushes, w, h, across.max(1.0));
        let soft = soften(&marked, w, h, (across.round() as usize).max(1));
        rows(picture, |y, row| {
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let much = soft[y as usize * w + x];
                if much == 0.0 {
                    continue;
                }
                let (sx, sy) = ((x as f32 + 0.5) / across - 0.5, (y as f32 + 0.5) / down - 0.5);
                let (x0, y0) = (sx.floor(), sy.floor());
                let mut sum = [0.0f32; 4];
                let mut all = 0.0;
                for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    let (qx, qy) = ((x0 + dx) as i32, (y0 + dy) as i32);
                    if !(0..self.w).contains(&qx) || !(0..self.h).contains(&qy) || !self.known[(qy * self.w + qx) as usize] {
                        continue;
                    }
                    let near = ((1.0 - (sx - x0 - dx).abs()) * (1.0 - (sy - y0 - dy).abs())).max(1e-4);
                    let from = self.from[(qy * self.w + qx) as usize];
                    let colour = crate::between(&first, x as f32 + (from.0 - qx) as f32 * across, y as f32 + (from.1 - qy) as f32 * down);
                    all += near;
                    for part in 0..4 {
                        sum[part] += colour[part] * near;
                    }
                }
                if all > 0.0 {
                    for part in 0..4 {
                        let own = f32::from(pixel[part]);
                        pixel[part] = (own + (sum[part] / all - own) * much).round() as u8;
                    }
                }
            }
        });
    }
}

/// A first guess, from the edge of the hole inwards.
fn spread(level: &mut Level) {
    let mut hole = level.hole.clone();
    while hole.iter().any(|open| *open) {
        let mut filled = Vec::new();
        for y in 0..level.h {
            for x in 0..level.w {
                if !hole[level.at(x, y)] {
                    continue;
                }
                let (mut sum, mut count) = ([0.0; 3], 0.0);
                for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                    if (0..level.w).contains(&nx) && (0..level.h).contains(&ny) && !hole[level.at(nx, ny)] {
                        let there = level.colours[level.at(nx, ny)];
                        (0..3).for_each(|part| sum[part] += there[part]);
                        count += 1.0;
                    }
                }
                if count > 0.0 {
                    filled.push((level.at(x, y), sum.map(|part| part / count)));
                }
            }
        }
        if filled.is_empty() {
            return;
        }
        for (at, colour) in filled {
            level.colours[at] = colour;
            hole[at] = false;
        }
    }
}

/// Every piece that covers a point says which colour it should be.
fn vote(level: &mut Level, from: &[(i32, i32)], unlike: Option<&[f32]>) {
    let mut now = Vec::new();
    for y in 0..level.h {
        for x in 0..level.w {
            if !level.hole[level.at(x, y)] {
                continue;
            }
            let (mut sum, mut all) = ([0.0f32; 3], 0.0f32);
            for dy in -R..=R {
                for dx in -R..=R {
                    let (qx, qy) = (x + dx, y + dy);
                    if !(0..level.w).contains(&qx) || !(0..level.h).contains(&qy) {
                        continue;
                    }
                    let q = level.at(qx, qy);
                    let (sx, sy) = from[q];
                    if sx < 0 {
                        continue;
                    }
                    let trust = unlike.map_or(1.0, |unlike| 1.0 / (30.0 + unlike[q]).powi(2)) / (1.0 + (dx * dx + dy * dy) as f32);
                    let colour = level.colours[level.at(sx - dx, sy - dy)];
                    (0..3).for_each(|part| sum[part] += colour[part] * trust);
                    all += trust;
                }
            }
            if all > 0.0 {
                now.push((level.at(x, y), sum.map(|part| part / all)));
            }
        }
    }
    for (at, colour) in now {
        level.colours[at] = colour;
    }
}

/// A soft edge, so that no line shows where the hole was.
fn soften(marked: &[bool], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut soft: Vec<f32> = marked.iter().map(|on| f32::from(u8::from(*on))).collect();
    blur(&mut soft, w, h, r);
    soft
}

/// Each value becomes the middle of those around it, along rows and then columns.
pub(crate) fn blur(values: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 {
        return;
    }
    let mut line = vec![0.0; w.max(h)];
    let mut along = |start: usize, step: usize, count: usize| {
        for (index, value) in line[..count].iter_mut().enumerate() {
            *value = values[start + index * step];
        }
        let at = |index: isize| line[index.clamp(0, count as isize - 1) as usize];
        let r = r as isize;
        let mut sum: f64 = (-r..=r).map(|index| f64::from(at(index))).sum();
        for index in 0..count {
            values[start + index * step] = (sum / (2 * r + 1) as f64) as f32;
            sum += f64::from(at(index as isize + r + 1)) - f64::from(at(index as isize - r));
        }
    };
    (0..h).for_each(|y| along(y * w, 1, w));
    (0..w).for_each(|x| along(x, w, h));
}
