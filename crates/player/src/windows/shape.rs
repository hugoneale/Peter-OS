//! Makes voices clearer and a quiet film louder, one stretch of sound at a time.
//! Low rumbling goes down and the range of voices goes up. What is then still
//! loud is held back, so all of it can be louder. It sounds as it does on Linux.

use std::f64::consts::PI;

/// Where each band is, and by how many decibels it changes.
const BANDS: [(f64, f64); 9] = [(29.0, -18.0), (59.0, -12.0), (119.0, -8.0), (237.0, -4.0), (947.0, 3.0), (1889.0, 6.0), (3770.0, 6.0), (7523.0, 3.0), (15011.0, 0.0)];
/// Sound above this is held back to about a third.
const LOUD: f32 = 0.2;
const HELD: f32 = 0.35;
const CLEAR: f32 = 1.35;

/// One band for one loudspeaker.
struct Band {
    with: [f32; 5],
    before: [f32; 4],
}

impl Band {
    fn new(at: f64, decibels: f64, rate: f64) -> Self {
        let (turn, much) = (2.0 * PI * at / rate, 10f64.powf(decibels / 40.0));
        let width = turn.sin() / (2.0 * 1.2);
        let all = 1.0 + width / much;
        let with = [1.0 + width * much, -2.0 * turn.cos(), 1.0 - width * much, -2.0 * turn.cos(), 1.0 - width / much].map(|part| (part / all) as f32);
        Self { with, before: [0.0; 4] }
    }

    fn pass(&mut self, sound: f32) -> f32 {
        let ([a, b, c, d, e], [x1, x2, y1, y2]) = (self.with, self.before);
        let out = a * sound + b * x1 + c * x2 - d * y1 - e * y2;
        self.before = [sound, x1, out, y1];
        out
    }
}

pub struct Shape {
    bands: Vec<Vec<Band>>,
    gain: f32,
}

impl Shape {
    pub fn new(channels: usize, rate: u32) -> Self {
        let rate = f64::from(rate);
        let one = || BANDS.iter().filter(|(at, more)| *more != 0.0 && *at < rate * 0.45).map(|(at, more)| Band::new(*at, *more, rate)).collect();
        Self { bands: (0..channels.max(1)).map(|_| one()).collect(), gain: 1.0 }
    }

    /// Changes the sound where it is. A new loudness comes in gently, so that it does not click.
    pub fn pass(&mut self, sound: &mut [f32], clear: bool, louder: f32) {
        let channels = self.bands.len();
        let gain = louder * if clear { CLEAR } else { 1.0 };
        let step = (gain - self.gain) / (sound.len() / channels).max(1) as f32;
        for frame in sound.chunks_mut(channels) {
            self.gain += step;
            for (part, bands) in frame.iter_mut().zip(&mut self.bands) {
                if clear {
                    *part = held(bands.iter_mut().fold(*part, |part, band| band.pass(part)));
                }
                *part = (*part * self.gain).clamp(-1.0, 1.0);
            }
        }
        self.gain = gain;
    }
}

/// Bends smoothly from as it was, below what is loud, to a third at the loudest.
fn held(part: f32) -> f32 {
    let size = part.abs();
    if size <= LOUD {
        return part;
    }
    let a = (1.0 - HELD) / (2.0 * (LOUD - 1.0));
    let b = (HELD * LOUD - 1.0) / (LOUD - 1.0);
    let c = LOUD * (1.0 - b - a * LOUD);
    let bent = if size > 1.0 { a + b + c + (size - 1.0) * HELD } else { a * size * size + b * size + c };
    bent.copysign(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How loud a plain tone comes out, against how it went in.
    fn heard(at: f32, size: f32, clear: bool, louder: f32) -> f32 {
        let mut shape = Shape::new(2, 48_000);
        let mut sound: Vec<f32> = (0..96_000).map(|n| (((n / 2) as f32 * at / 48_000.0) * std::f32::consts::TAU).sin() * size).collect();
        for part in sound.chunks_mut(960) {
            shape.pass(part, clear, louder);
        }
        sound[48_000..].iter().fold(0f32, |most, part| most.max(part.abs())) / size
    }

    #[test]
    fn voices_come_forward_and_rumbling_goes_back() {
        assert!((heard(1000.0, 0.1, false, 1.0) - 1.0).abs() < 0.01);
        assert!((heard(1000.0, 0.1, false, 3.0) - 3.0).abs() < 0.05);
        let (rumble, voice, bang) = (heard(40.0, 0.1, true, 1.0), heard(2500.0, 0.05, true, 1.0), heard(1000.0, 0.9, true, 1.0));
        assert!(rumble < 0.35 && voice > 1.8 && bang < 1.2, "{rumble} {voice} {bang}");
        assert!(heard(1000.0, 0.9, false, 3.0) <= 1.0 / 0.9 + 0.001, "never more than there is room for");
    }

    #[test]
    fn holding_back_has_no_steps() {
        let mut last = 0.0;
        for step in 0..=200 {
            let now = held(step as f32 / 100.0);
            assert!(now >= last && now - last < 0.0101, "{step}");
            last = now;
        }
        assert_eq!(held(-0.1), -0.1);
    }
}
