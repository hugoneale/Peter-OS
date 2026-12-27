//! Light, colour, ready-made looks and lamps.

use crate::{Changes, Spot, grey_of, rows};
use image::RgbaImage;

/// A ready-made look.
pub struct Look {
    pub name: &'static str,
    contrast: f32,
    colour: f32,
    /// Added to the dark parts and to the bright parts: red, green and blue.
    dark: [f32; 3],
    bright: [f32; 3],
    edges: f32,
}

const fn look(name: &'static str, contrast: f32, colour: f32, dark: [f32; 3], bright: [f32; 3], edges: f32) -> Look {
    Look { name, contrast, colour, dark, bright, edges }
}

pub const LOOKS: [Look; 16] = [
    look("As it is", 1.0, 1.0, [0.0; 3], [0.0; 3], 0.0),
    look("Bright day", 1.1, 1.2, [0.01, 0.01, 0.0], [0.05, 0.04, 0.0], 0.0),
    look("Vivid", 1.22, 1.45, [-0.02, -0.02, -0.02], [0.02, 0.02, 0.02], 0.0),
    look("Golden", 1.05, 1.08, [0.03, 0.0, -0.05], [0.09, 0.04, -0.09], 0.1),
    look("Evening", 1.08, 1.05, [0.05, -0.01, 0.05], [0.1, 0.01, -0.07], 0.25),
    look("Cold morning", 1.02, 0.85, [-0.03, 0.01, 0.07], [-0.06, 0.0, 0.06], 0.0),
    look("Sea air", 1.04, 1.05, [-0.02, 0.03, 0.05], [-0.03, 0.03, 0.02], 0.0),
    look("Soft", 0.84, 0.92, [0.06, 0.05, 0.05], [0.02, 0.01, 0.0], 0.0),
    look("Dream", 0.8, 1.05, [0.09, 0.05, 0.1], [0.05, 0.0, 0.03], 0.0),
    look("Rose", 0.95, 0.95, [0.05, 0.0, 0.03], [0.06, -0.02, 0.01], 0.0),
    look("Faded", 0.76, 0.66, [0.1, 0.09, 0.07], [0.01, 0.0, -0.05], 0.0),
    look("Old photograph", 0.92, 0.0, [0.09, 0.04, -0.01], [0.05, -0.02, -0.14], 0.35),
    look("Black and white", 1.05, 0.0, [0.0; 3], [0.0; 3], 0.0),
    look("Strong black and white", 1.5, 0.0, [-0.03; 3], [0.04; 3], 0.2),
    look("Silver", 0.9, 0.0, [0.04, 0.05, 0.07], [0.0, 0.01, 0.03], 0.0),
    look("Drama", 1.35, 0.72, [-0.03, -0.01, 0.0], [0.02, 0.01, -0.02], 0.45),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glow {
    White,
    Gold,
    Rose,
    Blue,
}

impl Glow {
    pub const ALL: [(Self, &'static str); 4] = [(Self::White, "White"), (Self::Gold, "Gold"), (Self::Rose, "Rose"), (Self::Blue, "Blue")];

    pub fn colour(self) -> [f32; 3] {
        match self {
            Self::White => [1.0, 1.0, 1.0],
            Self::Gold => [1.25, 0.95, 0.5],
            Self::Rose => [1.25, 0.7, 0.95],
            Self::Blue => [0.6, 0.95, 1.35],
        }
    }
}

/// Light put on one place, as if from a lamp.
#[derive(Clone, PartialEq, Debug)]
pub struct Lamp {
    pub at: Spot,
    /// Both from 0 to 100.
    pub bright: i16,
    pub wide: i16,
    pub glow: Glow,
    pub on: bool,
}

pub const MOST_LAMPS: usize = 3;

fn part(value: i16) -> f32 {
    f32::from(value) / 100.0
}

fn clear(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Changes {
    pub(crate) fn tones(&self, picture: &mut RgbaImage) {
        let look = &LOOKS[self.look.min(LOOKS.len() - 1)];
        let much = if self.look == 0 { 0.0 } else { part(self.look_much) };
        let plain = [self.better, self.exposure, self.light, self.contrast, self.bright_parts, self.dark_parts, self.colour, self.warmth, self.tint].iter().all(|value| *value == 0);
        if plain && !self.grey && much == 0.0 {
            return;
        }
        let better = part(self.better);
        let (dark, bright, lift) = if self.better > 0 { ends(picture) } else { (0.0, 1.0, 1.0) };
        let (dark, bright, lift) = (dark * better, 1.0 - (1.0 - bright) * better, 1.0 + (lift - 1.0) * better);
        let gain = 2f32.powf(part(self.exposure) * 1.5);
        let light = 2f32.powf(-part(self.light) * 1.1) * lift;
        let contrast = 1.0 + part(self.contrast) * if self.contrast > 0 { 0.9 } else { 0.6 };
        let (warm, tint) = (part(self.warmth) * 0.2, part(self.tint) * 0.14);
        // A curve never turns back on itself, so that darker stays darker.
        let shadows = part(self.dark_parts) * if self.dark_parts > 0 { 2.0 } else { 0.9 };
        let highlights = part(self.bright_parts) * if self.bright_parts > 0 { 0.9 } else { 2.0 };
        let table = |colour: f32| -> [f32; 256] {
            std::array::from_fn(|value| {
                let value = ((value as f32 / 255.0 - dark) / (bright - dark)).clamp(0.0, 1.0);
                let value = if self.exposure == 0 { value } else { (value.powf(2.2) * gain).powf(1.0 / 2.2).min(1.0) };
                let value = value.powf(light);
                let rest = 1.0 - value;
                let value = value + shadows * value * rest * rest * rest + highlights * value * value * value * rest;
                ((value - 0.5) * contrast + 0.5) * (1.0 + colour)
            })
        };
        // Tint goes from green to pink.
        let tables = [table(warm + tint / 2.0), table(-tint), table(-warm + tint / 2.0)];
        let colour = if self.grey { 0.0 } else { (1.0 + part(self.colour)) * (1.0 + 0.08 * better) };
        rows(picture, |_, row| {
            for pixel in row.chunks_exact_mut(4) {
                let [r, g, b] = [0, 1, 2].map(|part| tables[part][usize::from(pixel[part])]);
                let grey = 0.299 * r + 0.587 * g + 0.114 * b;
                let mut now = [r, g, b].map(|value| (grey + (value - grey) * colour).clamp(0.0, 1.0));
                if much > 0.0 {
                    let grey = 0.299 * now[0] + 0.587 * now[1] + 0.114 * now[2];
                    for part in 0..3 {
                        let value = ((grey + (now[part] - grey) * look.colour) - 0.5) * look.contrast + 0.5;
                        let value = value + look.dark[part] * (1.0 - grey) + look.bright[part] * grey;
                        now[part] += (value.clamp(0.0, 1.0) - now[part]) * much;
                    }
                }
                for part in 0..3 {
                    pixel[part] = clear(now[part]);
                }
            }
        });
    }

    /// Lamps, and edges that are darker or lighter than the middle.
    pub(crate) fn lights(&self, picture: &mut RgbaImage, side: f32, place: &dyn Fn(Spot) -> (f32, f32)) {
        let look = LOOKS[self.look.min(LOOKS.len() - 1)].edges * part(self.look_much);
        let edges = (part(self.edges) + look).clamp(-1.0, 1.0);
        let lamps: Vec<_> = self.lamps.iter().filter(|lamp| lamp.on).map(|lamp| (place(lamp.at), part(lamp.bright) * 1.8, side * (0.1 + part(lamp.wide) * 0.8), lamp.glow.colour())).collect();
        let dusk = if lamps.is_empty() { 0.0 } else { part(self.dusk) * 0.85 };
        if edges == 0.0 && lamps.is_empty() {
            return;
        }
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        rows(picture, |y, row| {
            let y = y as f32 + 0.5;
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let x = x as f32 + 0.5;
                let mut now = [0, 1, 2].map(|part| f32::from(pixel[part]) / 255.0);
                if !lamps.is_empty() {
                    let mut light = [0.0f32; 3];
                    let mut near = 0.0f32;
                    for ((lx, ly), bright, wide, glow) in &lamps {
                        let fall = (-((x - lx).powi(2) + (y - ly).powi(2)) / (wide * wide)).exp();
                        near += fall;
                        for part in 0..3 {
                            light[part] += fall * bright * glow[part];
                        }
                    }
                    let rest = 1.0 - dusk * (1.0 - near.min(1.0));
                    for part in 0..3 {
                        // Bright parts are lifted less, so that they keep their detail.
                        let gain = 1.0 + light[part] * (1.0 - now[part] * 0.75);
                        now[part] = now[part] * rest * gain;
                    }
                }
                if edges != 0.0 {
                    let far = ((x / w - 0.5).powi(2) + (y / h - 0.5).powi(2)) * 2.0;
                    let far = ((far - 0.12) / 0.88).clamp(0.0, 1.0);
                    let far = far * far * (3.0 - 2.0 * far) * edges.abs();
                    for value in &mut now {
                        *value = if edges > 0.0 { *value * (1.0 - far) } else { *value + (1.0 - *value) * far };
                    }
                }
                for part in 0..3 {
                    pixel[part] = clear(now[part]);
                }
            }
        });
    }
}

/// How dark and how bright the picture really is, leaving out odd points, and
/// how much the middle needs lifting.
fn ends(picture: &RgbaImage) -> (f32, f32, f32) {
    let mut counts = [0usize; 256];
    for pixel in picture.pixels().filter(|pixel| pixel.0[3] > 0) {
        counts[(grey_of(pixel) * 255.0) as usize] += 1;
    }
    let all = counts.iter().sum::<usize>().max(1);
    let few = all / 200;
    let past = |values: &[usize]| {
        let mut seen = 0;
        values.iter().position(|count| {
            seen += count;
            seen > few
        })
    };
    let dark = past(&counts).unwrap_or(0) as f32 / 255.0;
    let mut turned = counts;
    turned.reverse();
    let bright: f32 = 1.0 - past(&turned).unwrap_or(0) as f32 / 255.0;
    // A picture that is meant to be dark, or foggy, is not pulled all the way.
    let (dark, bright) = (dark.min(0.22), bright.max(0.62));
    let middle = counts.iter().enumerate().map(|(value, count)| ((value as f32 / 255.0 - dark) / (bright - dark)).clamp(0.0, 1.0) * *count as f32).sum::<f32>() / all as f32;
    let lift = (0.46f32.ln() / middle.clamp(0.05, 0.95).ln()).clamp(0.72, 1.2);
    (dark, bright, lift)
}

/// Finds edges by taking away a slightly blurred copy, and makes them stronger.
/// Larger pictures have wider edges.
pub(crate) fn sharpen(picture: &mut RgbaImage, much: f32) {
    let (w, h) = picture.dimensions();
    let r = (w.min(h) / 900).max(1) as i64;
    let first = picture.clone();
    let wide = w as usize * 4;
    let bytes: &[u8] = &first;
    let share = 1.0 / (2 * r + 1) as f32;
    rows(picture, |y, row| {
        // The rows around this one added up, then along it.
        let mut sums = vec![[0i32; 3]; w as usize];
        for dy in -r..=r {
            let line = (i64::from(y) + dy).clamp(0, i64::from(h) - 1) as usize * wide;
            for (sum, pixel) in sums.iter_mut().zip(bytes[line..line + wide].chunks_exact(4)) {
                for part in 0..3 {
                    sum[part] += i32::from(pixel[part]);
                }
            }
        }
        let at = |x: i64| sums[x.clamp(0, i64::from(w) - 1) as usize];
        let mut running = [0i32; 3];
        for x in -r..=r {
            let sum = at(x);
            for part in 0..3 {
                running[part] += sum[part];
            }
        }
        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            for part in 0..3 {
                let own = f32::from(pixel[part]);
                let around = running[part] as f32 * share * share;
                pixel[part] = (own + (own - around) * much).round().clamp(0.0, 255.0) as u8;
            }
            let (new, old) = (at(x as i64 + r + 1), at(x as i64 - r));
            for part in 0..3 {
                running[part] += new[part] - old[part];
            }
        }
    });
}
