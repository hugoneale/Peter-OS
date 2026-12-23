//! The assistant's sphere: points on a globe, joined to their neighbours, with
//! orbit rings. It is decoration only. Its state is always written in words too.

use crate::theme::Look;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mood {
    Ready,
    Listening,
    Working,
    Speaking,
}

impl Mood {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Listening => "Listening",
            Self::Working => "Working",
            Self::Speaking => "Speaking",
        }
    }
}

pub struct Sphere {
    points: Vec<[f32; 3]>,
    links: Vec<(u16, u16)>,
}

const POINTS: usize = 1100;

impl Default for Sphere {
    fn default() -> Self {
        // A Fibonacci spiral spreads points evenly. A little jitter in the
        // radius gives the surface depth.
        let golden = PI * (3.0 - 5f32.sqrt());
        let points: Vec<[f32; 3]> = (0..POINTS)
            .map(|i| {
                let y = 1.0 - 2.0 * (i as f32 + 0.5) / POINTS as f32;
                let ring = (1.0 - y * y).sqrt();
                let angle = golden * i as f32;
                let r = 1.0 - 0.07 * ((i as f32 * 12.9898).sin() * 43758.547).fract().abs();
                [r * ring * angle.cos(), r * y, r * ring * angle.sin()]
            })
            .collect();
        let near = (4.0 * PI / POINTS as f32).sqrt() * 1.22;
        let mut links = Vec::new();
        for a in 0..POINTS {
            for b in a + 1..POINTS {
                let [x, y, z] = std::array::from_fn(|i| points[a][i] - points[b][i]);
                if x * x + y * y + z * z < near * near {
                    links.push((a as u16, b as u16));
                }
            }
        }
        Self { points, links }
    }
}

impl Sphere {
    /// `time` is in seconds. Pass 0 for the still version.
    pub fn paint(&self, painter: &Painter, area: Rect, look: &Look, mood: Mood, time: f32) {
        let centre = area.center();
        let pulse = if mood == Mood::Speaking { 1.0 + 0.025 * (time * 5.0).sin() } else { 1.0 };
        let radius = area.width().min(area.height()) * 0.36 * pulse;
        let turn = 0.5 + time * if mood == Mood::Working { 0.35 } else { 0.06 };
        let (sin, cos) = turn.sin_cos();
        let (tilt_sin, tilt_cos) = 0.38f32.sin_cos();

        // Turned, tilted, then given a slight perspective. `depth` runs 0 to 1.
        let place = |[x, y, z]: [f32; 3]| -> (Pos2, f32) {
            let (x, z) = (x * cos + z * sin, z * cos - x * sin);
            let (y, z) = (y * tilt_cos - z * tilt_sin, y * tilt_sin + z * tilt_cos);
            let near = 1.0 / (1.0 - z * 0.18);
            (centre + vec2(x, y) * radius * near, (z + 1.0) / 2.0)
        };
        let mix = |a: Color32, b: Color32, t: f32| a.lerp_to_gamma(b, t.clamp(0.0, 1.0));
        let placed: Vec<_> = self.points.iter().map(|p| place(*p)).collect();
        let mut shapes = Vec::with_capacity(self.links.len() + 200);

        for i in 0..4u8 {
            let t = (time * 0.35 + f32::from(i) / 4.0).fract();
            if mood == Mood::Listening {
                let colour = look.accent.gamma_multiply(0.7 * (1.0 - t));
                shapes.push(Shape::circle_stroke(centre, radius * (1.05 + 0.35 * t), Stroke::new(2.5, colour)));
            }
        }
        for (a, b) in &self.links {
            let ((from, d1), (to, d2)) = (placed[*a as usize], placed[*b as usize]);
            let depth = (d1 + d2) / 2.0;
            let mut glow = 0.0;
            if mood == Mood::Working {
                // A band of light travels over the surface.
                let y = self.points[*a as usize][1];
                glow = (1.0 - ((y * 1.5 + time * 1.4).rem_euclid(3.0) - 1.5).abs() * 2.5).max(0.0);
            }
            let colour = mix(look.accent_soft, look.accent, depth * 0.9 + glow);
            let strength = 0.08 + 0.5 * depth * depth + 0.5 * glow;
            shapes.push(Shape::line_segment(
                [from, to],
                Stroke::new(0.7 + 0.5 * depth + glow, colour.gamma_multiply(strength.min(1.0))),
            ));
        }
        let mut dots = Mesh::default();
        for (at, depth) in &placed {
            let size = 0.6 + 1.5 * depth * depth;
            let colour = mix(look.accent_soft, Color32::WHITE, *depth).gamma_multiply(0.2 + 0.8 * depth);
            dots.add_colored_rect(Rect::from_center_size(*at, vec2(size, size) * 1.4), colour);
        }
        shapes.push(Shape::mesh(dots));

        for (i, (slope, size)) in [(0.35f32, 1.2f32), (-0.6, 1.28), (1.25, 1.15)].into_iter().enumerate() {
            let ring: Vec<Pos2> = (0..=72)
                .map(|step| {
                    let a = step as f32 / 72.0 * TAU;
                    let flat = vec2(a.cos() * size, a.sin() * size * 0.28);
                    let (s, c) = slope.sin_cos();
                    centre + vec2(flat.x * c - flat.y * s, flat.x * s + flat.y * c) * radius
                })
                .collect();
            let traveller = ring[((time * (3.0 + i as f32)) as usize + i * 25) % 72];
            shapes.push(Shape::line(ring, Stroke::new(1.0, look.accent.gamma_multiply(0.35))));
            shapes.push(Shape::circle_filled(pos2(traveller.x, traveller.y), 3.5, look.accent));
        }
        painter.extend(shapes);
    }
}
