//! What a picture seems to need, for anybody who can't see that well.

use crate::grey_of;
use image::{RgbaImage, imageops};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Advice {
    Dark,
    Bright,
    Flat,
    Fine,
}

pub fn advice(picture: &RgbaImage) -> Advice {
    let mut values: Vec<f32> = picture.pixels().step_by(7).filter(|pixel| pixel.0[3] > 0).map(grey_of).collect();
    if values.is_empty() {
        return Advice::Fine;
    }
    values.sort_by(f32::total_cmp);
    let at = |part: f32| values[((values.len() - 1) as f32 * part) as usize];
    let middle = values.iter().sum::<f32>() / values.len() as f32;
    if middle < 0.27 {
        Advice::Dark
    } else if middle > 0.76 && at(0.1) > 0.4 {
        Advice::Bright
    } else if at(0.98) - at(0.02) < 0.5 {
        Advice::Flat
    } else {
        Advice::Fine
    }
}

/// How far to tilt a sloping picture, in tenths of a degree, going by its long
/// lines: the horizon, walls and doors. Nothing when there are none to go by.
pub fn level(picture: &RgbaImage) -> Option<i16> {
    let longest = picture.width().max(picture.height()).max(1);
    let by = (420.0 / longest as f32).min(1.0);
    let (w, h) = (((picture.width() as f32 * by) as u32).max(8), ((picture.height() as f32 * by) as u32).max(8));
    let small = imageops::thumbnail(picture, w, h);
    let light: Vec<f32> = small.pixels().map(grey_of).collect();
    let (w, h) = (w as usize, h as usize);
    // Strong edges that are nearly level, and those that are nearly upright.
    let (mut flat, mut upright) = (Vec::new(), Vec::new());
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let at = |dx: isize, dy: isize| light[(y as isize + dy) as usize * w + (x as isize + dx) as usize];
            let across = at(1, -1) + 2.0 * at(1, 0) + at(1, 1) - at(-1, -1) - 2.0 * at(-1, 0) - at(-1, 1);
            let down = at(-1, 1) + 2.0 * at(0, 1) + at(1, 1) - at(-1, -1) - 2.0 * at(0, -1) - at(1, -1);
            let strong = across.hypot(down);
            if strong < 0.25 {
                continue;
            }
            let spot = (x as f32 - w as f32 / 2.0, y as f32 - h as f32 / 2.0, strong.min(1.0));
            if across.abs() < down.abs() * 0.4 {
                flat.push(spot);
            } else if down.abs() < across.abs() * 0.4 {
                upright.push(spot);
            }
        }
    }
    if flat.len() + upright.len() < w.min(h) {
        return None;
    }
    // Seen along the right slope, the points of a line fall on one place.
    let reach = (w as f32).hypot(h as f32) as usize + 4;
    let score = |tenths: i16| {
        let (sin, cos) = (f32::from(tenths) / 10.0).to_radians().sin_cos();
        let mut sum = 0.0;
        for (points, level) in [(&flat, true), (&upright, false)] {
            let mut places = vec![0.0f32; reach + 1];
            for (x, y, strong) in points {
                let at = if level { y * cos + x * sin } else { x * cos - y * sin } + reach as f32 / 2.0;
                let (low, part) = (at as usize, at.fract());
                places[low] += strong * (1.0 - part);
                places[low + 1] += strong * part;
            }
            sum += places.iter().map(|value| value * value).sum::<f32>();
        }
        sum
    };
    let coarse: Vec<(i16, f32)> = (-24..=24).map(|step| (step * 5, score(step * 5))).collect();
    let best = coarse.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let usual = coarse.iter().map(|(_, score)| score).sum::<f32>() / coarse.len() as f32;
    if best.1 < usual * 1.35 {
        return None;
    }
    let fine = (best.0 - 4..=best.0 + 4).map(|tenths| (tenths, score(tenths))).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(fine.0)
}
