//! Finds faces in a picture and turns each into 128 numbers, which are close
//! together when two faces are of the same person. It all happens on this
//! computer. The three small networks come from face-api (MIT licence, see
//! `data/NOTICE`).

use std::{collections::HashMap, sync::LazyLock};

/// Colours as red, green, blue, one row after another.
#[derive(Clone)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// Where a face is, as parts of the picture's width and height from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Face {
    pub place: Place,
    /// Each number times 256.
    pub numbers: Vec<i8>,
}

impl Face {
    /// Below about 0.5 it is likely to be the same person.
    pub fn distance(&self, other: &Self) -> f32 {
        let sum: f32 = self.numbers.iter().zip(&other.numbers).map(|(a, b)| (f32::from(*a) - f32::from(*b)).powi(2)).sum();
        sum.sqrt() / 256.0
    }
}

struct Weights {
    shape: Vec<usize>,
    values: Vec<f32>,
}

static WEIGHTS: LazyLock<HashMap<&'static str, Weights>> = LazyLock::new(|| {
    let mut bytes: &[u8] = include_bytes!("../data/faces.bin");
    let mut all = HashMap::new();
    for line in include_str!("../data/faces.txt").lines() {
        let mut parts = line.split(' ');
        let (Some(name), Some(shape), Some(scale)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let shape: Vec<usize> = shape.split('x').filter_map(|size| size.parse().ok()).collect();
        let count: usize = shape.iter().product();
        let values = if scale == "f" {
            let (these, rest) = bytes.split_at(count * 4);
            bytes = rest;
            these.as_chunks::<4>().0.iter().map(|four| f32::from_le_bytes(*four)).collect()
        } else {
            let (these, rest) = bytes.split_at(count);
            bytes = rest;
            let scale: f64 = scale.parse().unwrap_or(0.0);
            let least: f64 = parts.next().and_then(|least| least.parse().ok()).unwrap_or(0.0);
            these.iter().map(|value| (f64::from(*value) * scale + least) as f32).collect()
        };
        all.insert(name, Weights { shape, values });
    }
    all
});

fn weights(name: &str) -> &'static Weights {
    WEIGHTS.get(name).unwrap_or_else(|| panic!("no weights called {name}"))
}

/// Height, width and depth.
#[derive(Clone)]
struct Grid {
    h: usize,
    w: usize,
    d: usize,
    v: Vec<f32>,
}

impl Grid {
    fn new(h: usize, w: usize, d: usize) -> Self {
        Self { h, w, d, v: vec![0.0; h * w * d] }
    }

    fn relu(mut self) -> Self {
        self.v.iter_mut().for_each(|v| *v = v.max(0.0));
        self
    }

    fn leaky(mut self) -> Self {
        self.v.iter_mut().for_each(|v| *v = if *v < 0.0 { *v * 0.1 } else { *v });
        self
    }

    fn add_each(mut self, name: &str) -> Self {
        let bias = &weights(name).values;
        self.v.chunks_exact_mut(self.d).for_each(|cell| cell.iter_mut().zip(bias).for_each(|(v, b)| *v += b));
        self
    }

    fn times_each(mut self, name: &str) -> Self {
        let scale = &weights(name).values;
        self.v.chunks_exact_mut(self.d).for_each(|cell| cell.iter_mut().zip(scale).for_each(|(v, s)| *v *= s));
        self
    }

    fn plus(mut self, other: &Self) -> Self {
        self.v.iter_mut().zip(&other.v).for_each(|(a, b)| *a += b);
        self
    }

    /// Larger or smaller, with nothing in the new places.
    fn fitted(&self, h: usize, w: usize, d: usize, down: usize, right: usize) -> Self {
        let mut out = Self::new(h, w, d);
        for y in 0..self.h.min(h - down) {
            for x in 0..self.w.min(w - right) {
                let (from, to) = ((y * self.w + x) * self.d, ((y + down) * w + x + right) * d);
                let depth = self.d.min(d);
                out.v[to..to + depth].copy_from_slice(&self.v[from..from + depth]);
            }
        }
        out
    }
}

/// How many come out, and how much is left empty before the first.
fn span(size: usize, window: usize, step: usize, same: bool) -> (usize, usize) {
    if same {
        let out = size.div_ceil(step);
        (out, ((out - 1) * step + window).saturating_sub(size) / 2)
    } else {
        ((size - window) / step + 1, 0)
    }
}

fn conv(x: &Grid, name: &str, step: usize, same: bool) -> Grid {
    let filter = weights(name);
    let [kh, kw, _, depth] = filter.shape[..] else { panic!("{name} is not a filter") };
    let ((h, top), (w, left)) = (span(x.h, kh, step, same), span(x.w, kw, step, same));
    let mut out = Grid::new(h, w, depth);
    for (at, cell) in out.v.chunks_exact_mut(depth).enumerate() {
        let (oy, ox) = (at / w * step, at % w * step);
        for ky in 0..kh {
            let Some(y) = (oy + ky).checked_sub(top).filter(|y| *y < x.h) else { continue };
            for kx in 0..kw {
                let Some(col) = (ox + kx).checked_sub(left).filter(|col| *col < x.w) else { continue };
                let from = (y * x.w + col) * x.d;
                let rows = &filter.values[(ky * kw + kx) * x.d * depth..];
                for (value, row) in x.v[from..from + x.d].iter().zip(rows.chunks_exact(depth)) {
                    cell.iter_mut().zip(row).for_each(|(out, weight)| *out += value * weight);
                }
            }
        }
    }
    out
}

fn depthwise(x: &Grid, name: &str, step: usize, same: bool) -> Grid {
    let filter = weights(name);
    let (kh, kw) = (filter.shape[0], filter.shape[1]);
    let ((h, top), (w, left)) = (span(x.h, kh, step, same), span(x.w, kw, step, same));
    let mut out = Grid::new(h, w, x.d);
    for (at, cell) in out.v.chunks_exact_mut(x.d).enumerate() {
        let (oy, ox) = (at / w * step, at % w * step);
        for ky in 0..kh {
            let Some(y) = (oy + ky).checked_sub(top).filter(|y| *y < x.h) else { continue };
            for kx in 0..kw {
                let Some(col) = (ox + kx).checked_sub(left).filter(|col| *col < x.w) else { continue };
                let values = &x.v[(y * x.w + col) * x.d..][..x.d];
                let row = &filter.values[(ky * kw + kx) * x.d..][..x.d];
                cell.iter_mut().zip(values).zip(row).for_each(|((out, value), weight)| *out += value * weight);
            }
        }
    }
    out
}

fn separable(x: &Grid, name: &str, step: usize, same: bool) -> Grid {
    let deep = depthwise(x, &format!("{name}/depthwise_filter"), step, same);
    conv(&deep, &format!("{name}/pointwise_filter"), 1, false).add_each(&format!("{name}/bias"))
}

fn pool(x: &Grid, window: usize, step: usize, same: bool, largest: bool) -> Grid {
    let ((h, top), (w, left)) = (span(x.h, window, step, same), span(x.w, window, step, same));
    let mut out = Grid::new(h, w, x.d);
    for (at, cell) in out.v.chunks_exact_mut(x.d).enumerate() {
        let (oy, ox) = (at / w * step, at % w * step);
        if largest {
            cell.fill(f32::MIN);
        }
        for y in (oy + window).saturating_sub(top).saturating_sub(window)..(oy + window - top).min(x.h) {
            for col in (ox + window).saturating_sub(left).saturating_sub(window)..(ox + window - left).min(x.w) {
                let values = &x.v[(y * x.w + col) * x.d..][..x.d];
                if largest {
                    cell.iter_mut().zip(values).for_each(|(out, value)| *out = out.max(*value));
                } else {
                    cell.iter_mut().zip(values).for_each(|(out, value)| *out += value / (window * window) as f32);
                }
            }
        }
    }
    out
}

/// A part of the picture, made to fit a square. What is left over is black.
struct Fitted {
    grid: Grid,
    scale: (f32, f32),
    edge: (f32, f32),
}

fn fitted(picture: &Picture, part: [usize; 4], size: usize, centred: bool, mean: [f32; 3]) -> Fitted {
    let [left, top, width, height] = part;
    let ratio = size as f32 / width.max(height) as f32;
    let (w, h) = (((width as f32 * ratio).round() as usize).clamp(1, size), ((height as f32 * ratio).round() as usize).clamp(1, size));
    let (right, down) = if centred { ((size - w) / 2, (size - h) / 2) } else { (0, 0) };
    let mut grid = Grid::new(size, size, 3);
    grid.v.chunks_exact_mut(3).for_each(|cell| cell.iter_mut().zip(mean).for_each(|(v, m)| *v = -m / 255.0));
    let pixel = |x: usize, y: usize, colour: usize| f32::from(picture.rgb[((top + y) * picture.width + left + x) * 3 + colour]);
    for y in 0..h {
        let fy = y as f32 * height as f32 / h as f32;
        let (y0, part_y) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(height - 1);
        for x in 0..w {
            let fx = x as f32 * width as f32 / w as f32;
            let (x0, part_x) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(width - 1);
            for colour in 0..3 {
                let upper = pixel(x0, y0, colour) * (1.0 - part_x) + pixel(x1, y0, colour) * part_x;
                let lower = pixel(x0, y1, colour) * (1.0 - part_x) + pixel(x1, y1, colour) * part_x;
                grid.v[((y + down) * size + x + right) * 3 + colour] = (upper * (1.0 - part_y) + lower * part_y - mean[colour]) / 255.0;
            }
        }
    }
    Fitted { grid, scale: (width as f32 / w as f32, height as f32 / h as f32), edge: (right as f32, down as f32) }
}

/// Left, top, width and height in dots, and how sure it is.
type Found = ([f32; 4], f32);

const INPUT: usize = 512;
const SHAPES: [(f32, f32); 5] = [(1.603_231, 2.094_468), (6.041_143, 7.080_126), (2.882_459, 3.518_061), (4.266_906, 5.178_857), (9.041_765, 10.663_08)];

fn find(picture: &Picture) -> Vec<Found> {
    let input = fitted(picture, [0, 0, picture.width, picture.height], INPUT, false, [117.001, 114.697, 97.404]);
    let edged = |x: &Grid| x.fitted(x.h + 2, x.w + 2, x.d, 1, 1);
    let mut x = conv(&edged(&input.grid), "find/conv0/filters", 1, false).add_each("find/conv0/bias").leaky();
    for layer in 1..=5 {
        x = pool(&x, 2, 2, true, true);
        x = separable(&edged(&x), &format!("find/conv{layer}"), 1, false).leaky();
    }
    x = pool(&x, 2, 1, true, true);
    x = conv(&x, "find/conv8/filters", 1, false).add_each("find/conv8/bias");
    let sigmoid = |v: f32| 1.0 / (1.0 + (-v).exp());
    let cell = INPUT as f32 / x.w as f32;
    let mut found: Vec<Found> = Vec::new();
    for (at, cells) in x.v.chunks_exact(x.d).enumerate() {
        for (five, shape) in cells.chunks_exact(5).zip(SHAPES) {
            let sure = sigmoid(five[4]);
            if sure < 0.5 {
                continue;
            }
            let (w, h) = (five[2].exp() * shape.0 * cell * input.scale.0, five[3].exp() * shape.1 * cell * input.scale.1);
            let (cx, cy) = (((at % x.w) as f32 + sigmoid(five[0])) * cell * input.scale.0, ((at / x.w) as f32 + sigmoid(five[1])) * cell * input.scale.1);
            found.push(([cx - w / 2.0, cy - h / 2.0, w, h], sure));
        }
    }
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<Found> = Vec::new();
    for one in found {
        if kept.iter().all(|other| shared(&one.0, &other.0) < 0.4) {
            kept.push(one);
        }
    }
    kept
}

/// How much two boxes cover the same place, from 0 to 1.
fn shared(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let along = |at: usize| ((a[at] + a[at + 2]).min(b[at] + b[at + 2]) - a[at].max(b[at])).max(0.0);
    let both = along(0) * along(1);
    both / (a[2] * a[3] + b[2] * b[3] - both)
}

/// Whole dots inside the picture. None if nothing is left.
fn inside(picture: &Picture, place: [f32; 4]) -> Option<[usize; 4]> {
    let (left, top) = (place[0].floor().max(0.0) as usize, place[1].floor().max(0.0) as usize);
    let right = ((place[0].floor() + place[2].floor()).max(0.0) as usize).min(picture.width);
    let bottom = ((place[1].floor() + place[3].floor()).max(0.0) as usize).min(picture.height);
    (right > left + 8 && bottom > top + 8).then(|| [left, top, right - left, bottom - top])
}

const MEAN: [f32; 3] = [122.782, 117.001, 104.298];

/// 68 points around the eyes, nose, mouth and chin.
fn marks(picture: &Picture, part: [usize; 4]) -> Vec<(f32, f32)> {
    let input = fitted(picture, part, 112, true, MEAN);
    let mut x = input.grid;
    for block in 0..3 {
        let name = |layer: usize| format!("marks/dense{block}/conv{layer}");
        let first = if block == 0 { conv(&x, "marks/dense0/conv0/filters", 2, true).add_each("marks/dense0/conv0/bias") } else { separable(&x, &name(0), 2, true) }.relu();
        let second = separable(&first, &name(1), 1, true);
        let both = first.plus(&second);
        let third = separable(&both.clone().relu(), &name(2), 1, true);
        x = both.plus(&third).relu();
    }
    let x = pool(&x, 14, 2, false, false);
    let points = full(&x.v, "marks/fc/weights", "marks/fc/bias");
    points
        .chunks_exact(2)
        .map(|point| (part[0] as f32 + (point[0] * 112.0 - input.edge.0) * input.scale.0, part[1] as f32 + (point[1] * 112.0 - input.edge.1) * input.scale.1))
        .collect()
}

fn full(x: &[f32], name: &str, bias: &str) -> Vec<f32> {
    let table = weights(name);
    let width = table.shape[1];
    let mut out = WEIGHTS.get(bias).map_or_else(|| vec![0.0; width], |bias| bias.values.clone());
    for (value, row) in x.iter().zip(table.values.chunks_exact(width)) {
        out.iter_mut().zip(row).for_each(|(out, weight)| *out += value * weight);
    }
    out
}

/// A square around the eyes and mouth, the way the last network was taught.
fn square(points: &[(f32, f32)]) -> [f32; 4] {
    let middle = |points: &[(f32, f32)]| {
        let sum = points.iter().fold((0.0, 0.0), |sum, point| (sum.0 + point.0, sum.1 + point.1));
        (sum.0 / points.len() as f32, sum.1 / points.len() as f32)
    };
    let centres = [middle(&points[36..42]), middle(&points[42..48]), middle(&points[48..68])];
    let far = |eye: (f32, f32)| (centres[2].0 - eye.0).hypot(centres[2].1 - eye.1);
    let size = (f32::midpoint(far(centres[0]), far(centres[1])) / 0.45).floor();
    let around = middle(&centres);
    [(around.0 - 0.5 * size).floor().max(0.0), (around.1 - 0.43 * size).floor().max(0.0), size, size]
}

fn know(picture: &Picture, part: [usize; 4]) -> Vec<i8> {
    let layer = |x: &Grid, name: &str, step: usize, same: bool| {
        conv(x, &format!("know/{name}/conv/filters"), step, same)
            .add_each(&format!("know/{name}/conv/bias"))
            .times_each(&format!("know/{name}/scale/weights"))
            .add_each(&format!("know/{name}/scale/biases"))
    };
    let x = fitted(picture, part, 150, true, MEAN).grid;
    let mut x = pool(&layer(&x, "conv32_down", 2, false).relu(), 3, 2, false, true);
    for name in ["32_1", "32_2", "32_3", "64_down", "64_1", "64_2", "64_3", "128_down", "128_1", "128_2", "256_down", "256_1", "256_2", "256_down_out"] {
        let down = name.contains("down");
        let first = layer(&x, &format!("conv{name}/conv1"), if down { 2 } else { 1 }, !down).relu();
        let second = layer(&first, &format!("conv{name}/conv2"), 1, true);
        let before = if down { pool(&x, 2, 2, false, false) } else { x };
        let (h, w) = (before.h.max(second.h), before.w.max(second.w));
        x = second.fitted(h, w, second.d, 0, 0).plus(&before.fitted(h, w, second.d, 0, 0)).relu();
    }
    let mut middle = vec![0.0; x.d];
    let cells = (x.h * x.w) as f32;
    x.v.chunks_exact(x.d).for_each(|cell| middle.iter_mut().zip(cell).for_each(|(sum, v)| *sum += v / cells));
    full(&middle, "know/fc", "").iter().map(|number| (number * 256.0).round().clamp(-127.0, 127.0) as i8).collect()
}

/// Every face in the picture, the clearest first.
pub fn faces(picture: &Picture) -> Vec<Face> {
    if picture.width < 40 || picture.height < 40 || picture.rgb.len() != picture.width * picture.height * 3 {
        return Vec::new();
    }
    let (width, height) = (picture.width as f32, picture.height as f32);
    find(picture)
        .into_iter()
        .filter_map(|(place, _)| {
            let points = marks(picture, inside(picture, place)?);
            let numbers = know(picture, inside(picture, square(&points))?);
            let place = inside(picture, place)?.map(|at| at as f32);
            Some(Face { place: Place { left: place[0] / width, top: place[1] / height, width: place[2] / width, height: place[3] / height }, numbers })
        })
        .collect()
}
