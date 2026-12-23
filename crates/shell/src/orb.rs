//! The assistant's orb: a ball of slowly blending colour. It is decoration only.
//! Its state is always written in words too.

use crate::theme::Look;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, vec2};
use std::f32::consts::TAU;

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
            Self::Working => "Thinking",
            Self::Speaking => "Speaking",
        }
    }
}

const RINGS: usize = 28;
const SPOKES: usize = 96;

type Rgb = [f32; 3];
const TURQUOISE: Rgb = [0.30, 0.86, 0.80];
const BLUE: Rgb = [0.20, 0.42, 0.93];
const VIOLET: Rgb = [0.52, 0.34, 0.90];
const PEACH: Rgb = [1.00, 0.62, 0.62];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// The colour at a point in the ball, where the edge is one away from the middle.
fn colour(x: f32, y: f32, time: f32) -> Color32 {
    let r2 = x * x + y * y;
    // Pushing the pattern outwards near the edge makes a flat disc look round.
    let bulge = 1.0 + 0.45 * r2;
    let (px, py) = (x * bulge, y * bulge);
    let wave = |a: f32, b: f32, speed: f32, start: f32| 0.5 + 0.5 * (px * a + py * b + time * speed + start).sin();
    let mut c = mix(BLUE, TURQUOISE, wave(1.7, -1.9, 0.9, 1.4));
    c = mix(c, VIOLET, 0.85 * wave(-1.6, 1.8, 0.7, 0.4) * wave(0.9, 1.4, -0.5, 0.2));
    c = mix(c, PEACH, 0.75 * (wave(1.3, 1.6, 0.6, -0.6) - 0.35).max(0.0) * 1.4);
    // Light from the upper left, and shade towards the lower right edge.
    let light = (1.0 - ((x + 0.36).powi(2) + (y + 0.42).powi(2)).sqrt() / 0.75).max(0.0);
    c = mix(c, [1.0; 3], 0.55 * light * light);
    let shade = (r2.powi(2) * (0.35 + 0.35 * (x + y))).clamp(0.0, 0.6);
    c = mix(c, [0.05, 0.10, 0.30], shade);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgb(byte(c[0]), byte(c[1]), byte(c[2]))
}

/// `time` is in seconds. Pass 0 for the still version. `level` is how loud the
/// voice is, from 0 to 1.
pub fn paint(painter: &Painter, area: Rect, look: &Look, mood: Mood, time: f32, level: f32) {
    let centre = area.center();
    let breathe = match mood {
        Mood::Speaking => 1.0 + 0.02 * (time * 4.0).sin() + 0.09 * level,
        Mood::Listening => 1.0 + 0.06 * level,
        _ => 1.0 + 0.012 * (time * 1.1).sin(),
    };
    let radius = area.width().min(area.height()) * 0.35 * breathe;
    let flow = time * if mood == Mood::Working { 2.6 } else { 0.55 };

    if mood == Mood::Listening {
        for i in 0..3u8 {
            let t = (time * 0.4 + f32::from(i) / 3.0).fract();
            let ring = look.accent.gamma_multiply(0.8 * (1.0 - t));
            painter.circle_stroke(centre, radius * (1.06 + 0.32 * t), Stroke::new(3.0, ring));
        }
    }

    let mut mesh = Mesh::default();
    let spoke = |s: usize| {
        let angle = s as f32 / SPOKES as f32 * TAU;
        vec2(angle.cos(), angle.sin())
    };
    let at = |out: f32, s: usize| -> Pos2 { centre + spoke(s) * radius * out };
    // A soft glow outside, fading to nothing.
    let glow_from = 0;
    for (out, strength) in [(0.97, 0.42), (1.08, 0.20), (1.22, 0.07), (1.4, 0.0)] {
        for s in 0..=SPOKES {
            let edge = spoke(s) * 0.98;
            mesh.colored_vertex(at(out, s), colour(edge.x, edge.y, flow).gamma_multiply(strength));
        }
    }
    let ball_from = mesh.vertices.len();
    for ring in 0..=RINGS {
        let out = ring as f32 / RINGS as f32;
        for s in 0..=SPOKES {
            let p = spoke(s) * out;
            mesh.colored_vertex(at(out, s), colour(p.x, p.y, flow));
        }
    }
    // One more ring, just outside and see-through, gives the ball a smooth edge.
    for s in 0..=SPOKES {
        let p = spoke(s);
        let clear = colour(p.x, p.y, flow).gamma_multiply(0.0);
        mesh.colored_vertex(centre + p * (radius + 1.2), clear);
    }
    let mut join = |from: usize, rings: usize| {
        for ring in 0..rings {
            for s in 0..SPOKES {
                let a = (from + ring * (SPOKES + 1) + s) as u32;
                let b = a + SPOKES as u32 + 1;
                mesh.add_triangle(a, b, a + 1);
                mesh.add_triangle(a + 1, b, b + 1);
            }
        }
    };
    join(glow_from, 3);
    join(ball_from, RINGS + 1);
    painter.add(Shape::mesh(mesh));
}
