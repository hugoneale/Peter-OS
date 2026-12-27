//! What is behind the person or thing in a picture: blurred, taken away or made
//! one colour. The front is found from its colours and edges, and the user can
//! brush over whatever was taken for the wrong one.

use crate::{Brush, mend, rows};
use image::{RgbaImage, imageops};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum How {
    #[default]
    Leave,
    Blur,
    Away,
    Colour([u8; 3]),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Behind {
    pub how: How,
    /// How much it is blurred, from 0 to 100.
    pub much: i16,
    /// Brushed over because they belong to the front, or are behind.
    pub front: Vec<Brush>,
    pub back: Vec<Brush>,
}

impl Default for Behind {
    fn default() -> Self {
        Self { how: How::Leave, much: 50, front: Vec::new(), back: Vec::new() }
    }
}

const SEEN: u32 = 200;
const KINDS: usize = 5;
type Colour = [f32; 3];

/// One of the colours that the front or the back is made of.
#[derive(Clone, Copy, Default)]
struct Kind {
    middle: Colour,
    /// The spread turned round, for how far a colour is from this one.
    turned: [f32; 6],
    base: f32,
}

/// The colours of these points, gathered into a few kinds.
fn kinds(points: &[Colour]) -> Vec<Kind> {
    if points.is_empty() {
        return Vec::new();
    }
    let apart = |a: &Colour, b: &Colour| (0..3).map(|part| (a[part] - b[part]).powi(2)).sum::<f32>();
    // Each new middle is the point furthest from those before it.
    let mut middles = vec![points[points.len() / 2]];
    while middles.len() < KINDS {
        let next = points.iter().step_by(3).max_by(|a, b| {
            let near = |point: &Colour| middles.iter().map(|middle| apart(point, middle)).fold(f32::MAX, f32::min);
            near(a).total_cmp(&near(b))
        });
        middles.extend(next.copied().or(points.first().copied()));
    }
    let mut own = vec![0usize; points.len()];
    for _ in 0..8 {
        let mut sums = vec![([0.0f32; 3], 0.0f32); KINDS];
        for (point, own) in points.iter().zip(&mut own) {
            *own = (0..KINDS).min_by(|a, b| apart(point, &middles[*a]).total_cmp(&apart(point, &middles[*b]))).unwrap_or(0);
            (0..3).for_each(|part| sums[*own].0[part] += point[part]);
            sums[*own].1 += 1.0;
        }
        for (middle, (sum, count)) in middles.iter_mut().zip(sums) {
            if count > 0.0 {
                *middle = sum.map(|part| part / count);
            }
        }
    }
    (0..KINDS)
        .filter_map(|kind| {
            let mut spread = [0.0f64; 6];
            let mut count = 0.0f64;
            for (point, _) in points.iter().zip(&own).filter(|(_, own)| **own == kind) {
                let d = [0, 1, 2].map(|part| f64::from(point[part] - middles[kind][part]));
                for (sum, value) in spread.iter_mut().zip([d[0] * d[0], d[0] * d[1], d[0] * d[2], d[1] * d[1], d[1] * d[2], d[2] * d[2]]) {
                    *sum += value;
                }
                count += 1.0;
            }
            if count < 1.0 {
                return None;
            }
            let [a, b, c, d, e, f] = spread.map(|sum| sum / count);
            let (a, d, f) = (a + 30.0, d + 30.0, f + 30.0);
            let whole = a * (d * f - e * e) - b * (b * f - c * e) + c * (b * e - c * d);
            let turned = [d * f - e * e, c * e - b * f, b * e - c * d, a * f - c * c, b * c - a * e, a * d - b * b].map(|value| (value / whole) as f32);
            let base = (0.5 * whole.ln() - (count / points.len() as f64).ln()) as f32;
            Some(Kind { middle: middles[kind], turned, base })
        })
        .collect()
}

/// How badly a colour fits, where less is better.
fn misfit(kinds: &[Kind], point: &Colour) -> f32 {
    kinds
        .iter()
        .map(|kind| {
            let d = [0, 1, 2].map(|part| point[part] - kind.middle[part]);
            let t = kind.turned;
            kind.base + 0.5 * (d[0] * d[0] * t[0] + d[1] * d[1] * t[3] + d[2] * d[2] * t[5] + 2.0 * (d[0] * d[1] * t[1] + d[0] * d[2] * t[2] + d[1] * d[2] * t[4]))
        })
        .fold(60.0, f32::min)
}

const AROUND: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];

/// The cheapest way to cut the points into two, where cutting between two that
/// are alike costs more. `front` and `back` say what each point costs on the
/// other side. Returns which are in front.
fn cut(w: i32, h: i32, front: &[f32], back: &[f32], ties: &[[f32; 8]]) -> Vec<bool> {
    let count = (w * h) as usize;
    let to = |at: usize, way: usize| (at as i32 + AROUND[way].0 + AROUND[way].1 * w) as usize;
    let mut room: Vec<[f32; 8]> = ties.to_vec();
    // What can still come in from the front, or go out to the back.
    let mut spare: Vec<f32> = front.iter().zip(back).map(|(front, back)| front - back).collect();
    let mut depth = vec![u32::MAX; count];
    let mut line = Vec::with_capacity(count);
    const LITTLE: f32 = 1e-4;
    loop {
        depth.fill(u32::MAX);
        line.clear();
        for at in 0..count {
            if spare[at] > LITTLE {
                depth[at] = 0;
                line.push(at);
            }
        }
        let mut next = 0;
        let mut end = u32::MAX;
        while next < line.len() {
            let at = line[next];
            next += 1;
            if depth[at] >= end {
                break;
            }
            if spare[at] < -LITTLE {
                end = depth[at];
                continue;
            }
            for way in 0..8 {
                if room[at][way] > LITTLE {
                    let there = to(at, way);
                    if depth[there] == u32::MAX {
                        depth[there] = depth[at] + 1;
                        line.push(there);
                    }
                }
            }
        }
        if end == u32::MAX {
            break;
        }
        // Sends as much as it can along the shortest ways.
        let mut tried = vec![0u8; count];
        let mut path: Vec<(usize, usize)> = Vec::new();
        for index in 0..line.len() {
            let start = line[index];
            if depth[start] != 0 {
                break;
            }
            while spare[start] > LITTLE {
                path.clear();
                let mut at = start;
                let found = loop {
                    if spare[at] < -LITTLE {
                        break true;
                    }
                    let way = (usize::from(tried[at])..8).find(|way| room[at][*way] > LITTLE && depth[to(at, *way)] == depth[at] + 1);
                    match way {
                        Some(way) => {
                            tried[at] = way as u8;
                            path.push((at, way));
                            at = to(at, way);
                        }
                        None => {
                            tried[at] = 8;
                            let Some((before, _)) = path.pop() else { break false };
                            tried[before] += 1;
                            at = before;
                        }
                    }
                };
                if !found {
                    break;
                }
                let much = path.iter().map(|(at, way)| room[*at][*way]).fold(spare[start].min(-spare[at]), f32::min);
                for (at, way) in &path {
                    room[*at][*way] -= much;
                    room[to(*at, *way)][way ^ 1] += much;
                }
                spare[start] -= much;
                spare[at] += much;
            }
        }
    }
    depth.iter().map(|depth| *depth != u32::MAX).collect()
}

/// How much each point belongs to the front, from 0 to 1, with straight lines
/// between brightness and that, so that edges follow a picture of any size.
struct Front {
    w: usize,
    h: usize,
    slope: Vec<f32>,
    base: Vec<f32>,
}

impl Front {
    fn find(small: &RgbaImage, behind: &Behind) -> Self {
        let longest = small.width().max(small.height());
        let by = SEEN as f32 / longest.max(SEEN) as f32;
        let (w, h) = (((small.width() as f32 * by) as u32).max(8), ((small.height() as f32 * by) as u32).max(8));
        let seen = imageops::thumbnail(small, w, h);
        let (w, h) = (w as i32, h as i32);
        let count = (w * h) as usize;
        let colours: Vec<Colour> = seen.pixels().map(|pixel| [0, 1, 2].map(|part| f32::from(pixel.0[part]))).collect();
        let forced = (mend::brushed(&behind.front, w as usize, h as usize, 0.0), mend::brushed(&behind.back, w as usize, h as usize, 0.0));
        let spot = |at: usize| ((at as i32 % w) as f32 / w as f32, (at as i32 / w) as f32 / h as f32);
        // People and things are mostly in the middle, and often reach the bottom.
        let sure_back = |at: usize| {
            let (x, y) = spot(at);
            !(0.04..0.96).contains(&x) && y < 0.75 || y < 0.04
        };
        let middle = |at: usize| {
            let (x, y) = spot(at);
            let y = if y > 0.55 { 0.55 } else { y };
            ((x - 0.5) / 0.3).powi(2) + ((y - 0.55) / 0.42).powi(2)
        };
        let mut front: Vec<bool> = (0..count).map(|at| middle(at) < 1.0).collect();
        // How different points beside each other usually are.
        let apart = |a: usize, b: usize| (0..3).map(|part| (colours[a][part] - colours[b][part]).powi(2)).sum::<f32>();
        let (mut sum, mut pairs) = (0.0f64, 0.0f64);
        for at in 0..count - 1 {
            if (at as i32 + 1) % w != 0 {
                sum += f64::from(apart(at, at + 1));
                pairs += 1.0;
            }
        }
        let usual = ((sum / pairs.max(1.0)) as f32).max(4.0);
        let ties: Vec<[f32; 8]> = (0..count)
            .map(|at| {
                let (x, y) = (at as i32 % w, at as i32 / w);
                std::array::from_fn(|way| {
                    let (nx, ny) = (x + AROUND[way].0, y + AROUND[way].1);
                    if !(0..w).contains(&nx) || !(0..h).contains(&ny) {
                        return 0.0;
                    }
                    let long = if way < 4 { 1.0 } else { std::f32::consts::FRAC_1_SQRT_2 };
                    (2.0 + 48.0 * (-apart(at, (ny * w + nx) as usize) / (2.0 * usual)).exp()) * long
                })
            })
            .collect();
        for _ in 0..4 {
            for at in 0..count {
                front[at] = (front[at] || forced.0[at]) && !forced.1[at];
            }
            let pick = |wanted: bool| -> Vec<Colour> { (0..count).filter(|at| front[*at] == wanted).map(|at| colours[at]).collect() };
            let (ours, theirs) = (kinds(&pick(true)), kinds(&pick(false)));
            if ours.is_empty() || theirs.is_empty() {
                break;
            }
            // `keep` is what it costs to call a point the back, and `drop` the front.
            let (mut keep, mut drop) = (vec![0.0; count], vec![0.0; count]);
            for at in 0..count {
                if forced.0[at] {
                    keep[at] = 1e5;
                } else if forced.1[at] || sure_back(at) {
                    drop[at] = 1e5;
                } else {
                    keep[at] = misfit(&theirs, &colours[at]).max(0.0) + 1.5;
                    drop[at] = misfit(&ours, &colours[at]).max(0.0) + (middle(at) * 1.5).min(6.0);
                }
            }
            let next = cut(w, h, &keep, &drop, &ties);
            let share = next.iter().filter(|front| **front).count() as f32 / count as f32;
            // Everything or nothing is no answer, so the guess before it stays.
            if !(0.01..0.97).contains(&share) || next == front {
                break;
            }
            front = next;
        }
        for at in 0..count {
            front[at] = (front[at] || forced.0[at]) && !forced.1[at];
        }
        tidy(&mut front, w, h, &forced.0);
        // Lines up with the picture's own edges.
        let (w, h) = (w as usize, h as usize);
        let light: Vec<f32> = seen.pixels().map(crate::grey_of).collect();
        let value: Vec<f32> = front.iter().map(|front| f32::from(u8::from(*front))).collect();
        let smooth = |mut values: Vec<f32>| {
            mend::blur(&mut values, w, h, 2);
            values
        };
        let (light_mean, value_mean) = (smooth(light.clone()), smooth(value.clone()));
        let both = smooth(light.iter().zip(&value).map(|(a, b)| a * b).collect());
        let square = smooth(light.iter().map(|a| a * a).collect());
        let slope: Vec<f32> = (0..count).map(|at| (both[at] - light_mean[at] * value_mean[at]) / (square[at] - light_mean[at].powi(2) + 0.002)).collect();
        let base = (0..count).map(|at| value_mean[at] - slope[at] * light_mean[at]).collect();
        Self { w, h, slope: smooth(slope), base: smooth(base) }
    }

    /// `x` and `y` are from 0 to 1, and `light` is how bright it is there.
    fn at(&self, x: f32, y: f32, light: f32) -> f32 {
        let (x, y) = ((x * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (y * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x.fract(), y.fract());
        let mix = |values: &[f32]| (values[y0 * self.w + x0] * (1.0 - fx) + values[y0 * self.w + x1] * fx) * (1.0 - fy) + (values[y1 * self.w + x0] * (1.0 - fx) + values[y1 * self.w + x1] * fx) * fy;
        let much = mix(&self.slope) * light + mix(&self.base);
        let much = ((much - 0.2) / 0.6).clamp(0.0, 1.0);
        much * much * (3.0 - 2.0 * much)
    }
}

/// Small islands join what is around them.
fn tidy(front: &mut [bool], w: i32, h: i32, wanted: &[bool]) {
    for kind in [true, false] {
        let mut seen = vec![false; front.len()];
        let mut islands: Vec<Vec<usize>> = Vec::new();
        for start in 0..front.len() {
            if seen[start] || front[start] != kind {
                continue;
            }
            seen[start] = true;
            let mut island = vec![start];
            let mut next = 0;
            while next < island.len() {
                let (x, y) = (island[next] as i32 % w, island[next] as i32 / w);
                next += 1;
                for (dx, dy) in &AROUND[..4] {
                    let (nx, ny) = (x + dx, y + dy);
                    let there = (ny * w + nx) as usize;
                    if (0..w).contains(&nx) && (0..h).contains(&ny) && !seen[there] && front[there] == kind {
                        seen[there] = true;
                        island.push(there);
                    }
                }
            }
            islands.push(island);
        }
        let largest = islands.iter().map(Vec::len).max().unwrap_or(0);
        for island in islands {
            let small = if kind { island.len() * 12 < largest } else { island.len() * 400 < front.len() };
            if small && !island.iter().any(|at| wanted[*at]) {
                island.iter().for_each(|at| front[*at] = !kind);
            }
        }
    }
}

impl Behind {
    pub(crate) fn apply(&self, picture: &mut RgbaImage, small: &RgbaImage) {
        if self.how == How::Leave {
            return;
        }
        let front = Front::find(small, self);
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let blurred = (self.how == How::Blur).then(|| Blurred::new(small, &front, self.much));
        let how = self.how;
        rows(picture, |y, row| {
            let y = (y as f32 + 0.5) / h;
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let x = (x as f32 + 0.5) / w;
                let light = (0.299 * f32::from(pixel[0]) + 0.587 * f32::from(pixel[1]) + 0.114 * f32::from(pixel[2])) / 255.0;
                let much = front.at(x, y, light);
                let back = match (how, &blurred) {
                    (How::Away, _) => {
                        pixel[3] = (f32::from(pixel[3]) * much).round() as u8;
                        continue;
                    }
                    (How::Colour(colour), _) => colour.map(f32::from),
                    (_, Some(blurred)) => blurred.at(x, y),
                    _ => continue,
                };
                for part in 0..3 {
                    pixel[part] = (back[part] + (f32::from(pixel[part]) - back[part]) * much).round() as u8;
                }
            }
        });
    }
}

/// The back alone, blurred, so that the front does not shine into it.
struct Blurred {
    w: usize,
    h: usize,
    colours: Vec<Colour>,
}

impl Blurred {
    fn new(small: &RgbaImage, front: &Front, much: i16) -> Self {
        let longest = small.width().max(small.height());
        let by = 700.0 / longest.max(700) as f32;
        let (w, h) = (((small.width() as f32 * by) as u32).max(1), ((small.height() as f32 * by) as u32).max(1));
        let seen = imageops::thumbnail(small, w, h);
        let (w, h) = (w as usize, h as usize);
        let r = ((f32::from(much) / 100.0 * w.min(h) as f32 * 0.05).round() as usize).max(1);
        let mut parts: [Vec<f32>; 4] = std::array::from_fn(|_| Vec::with_capacity(w * h));
        for (index, pixel) in seen.pixels().enumerate() {
            let (x, y) = ((index % w) as f32 + 0.5, (index / w) as f32 + 0.5);
            let back = 1.0 - front.at(x / w as f32, y / h as f32, crate::grey_of(pixel)) + 0.001;
            (0..3).for_each(|part| parts[part].push(f32::from(pixel.0[part]) * back));
            parts[3].push(back);
        }
        for part in &mut parts {
            (0..3).for_each(|_| mend::blur(part, w, h, r));
        }
        let colours = (0..w * h).map(|at| [0, 1, 2].map(|part| parts[part][at] / parts[3][at].max(1e-5))).collect();
        Self { w, h, colours }
    }

    fn at(&self, x: f32, y: f32) -> Colour {
        let (x, y) = ((x * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (y * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x.fract(), y.fract());
        let get = |x: usize, y: usize| self.colours[y * self.w + x];
        let (a, b, c, d) = (get(x0, y0), get(x1, y0), get(x0, y1), get(x1, y1));
        std::array::from_fn(|part| (a[part] * (1.0 - fx) + b[part] * fx) * (1.0 - fy) + (c[part] * (1.0 - fx) + d[part] * fx) * fy)
    }
}
