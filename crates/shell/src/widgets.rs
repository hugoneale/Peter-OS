//! Large, plainly labelled controls. Each reports its name and role to screen
//! readers, works from the keyboard and shows a strong outline when focused.

use crate::{
    app::Mood,
    theme::Look,
    typing::{self, Hint, Line},
};
use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, Painter, Rect, Response, RichText, Role, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Home,
    Globe,
    Money,
    Document,
    Grid,
    Slides,
    Photo,
    Folder,
    Help,
    Settings,
    Power,
    /// The normal desktop: the Windows sign there, a screen elsewhere.
    Desktop,
    Mail,
    Lock,
    Assistant,
    Eye,
    Speaker,
    Palette,
    Stick,
    Drive,
    Card,
    Camera,
    Phone,
    Disc,
    Headphones,
    Keyboard,
    Mouse,
    /// Bluetooth.
    Wireless,
    Wifi,
    Film,
    Television,
    Music,
    Backup,
    Tick,
    Weather,
    News,
    Calendar,
    Cake,
    Medicine,
    People,
    /// Plants, and hobbies of every kind.
    Leaf,
    /// Cooking.
    Pot,
    /// Games.
    Dice,
    Microphone,
    /// Being careful.
    Shield,
    Add,
    Back,
    /// Something that can be a favourite, and one that is.
    Star,
    Starred,
    /// A folded map.
    Map,
    /// A place that is marked.
    Pin,
}

impl Icon {
    pub fn paint(self, painter: &Painter, area: Rect, colour: Color32) {
        let size = area.width();
        let at = |x: f32, y: f32| area.min + vec2(x, y) * size;
        let pen = Stroke::new((size * 0.085).max(1.5), colour);
        let line = |points: &[(f32, f32)]| {
            painter.add(Shape::line(points.iter().map(|(x, y)| at(*x, *y)).collect(), pen));
        };
        let frame = |x: f32, y: f32, w: f32, h: f32| {
            let rect = Rect::from_min_size(at(x, y), vec2(w, h) * size);
            painter.rect_stroke(rect, size * 0.07, pen, StrokeKind::Middle);
        };
        let circle = |x: f32, y: f32, r: f32| {
            painter.circle_stroke(at(x, y), r * size, pen);
        };
        let dot = |x: f32, y: f32, r: f32| {
            painter.circle_filled(at(x, y), r * size, colour);
        };
        match self {
            Self::Stick => {
                frame(0.3, 0.36, 0.4, 0.56);
                line(&[(0.38, 0.36), (0.38, 0.08), (0.62, 0.08), (0.62, 0.36)]);
                dot(0.5, 0.64, 0.06);
            }
            Self::Drive => {
                frame(0.1, 0.24, 0.8, 0.52);
                dot(0.74, 0.6, 0.06);
                line(&[(0.22, 0.6), (0.5, 0.6)]);
            }
            Self::Card => {
                line(&[(0.2, 0.92), (0.2, 0.3), (0.42, 0.08), (0.8, 0.08), (0.8, 0.92), (0.2, 0.92)]);
                for x in [0.46, 0.57, 0.68] {
                    line(&[(x, 0.18), (x, 0.34)]);
                }
            }
            Self::Camera => {
                line(&[(0.06, 0.84), (0.06, 0.28), (0.3, 0.28), (0.38, 0.16), (0.62, 0.16), (0.7, 0.28), (0.94, 0.28), (0.94, 0.84), (0.06, 0.84)]);
                circle(0.5, 0.55, 0.17);
            }
            Self::Phone => {
                frame(0.26, 0.06, 0.48, 0.88);
                line(&[(0.44, 0.82), (0.56, 0.82)]);
            }
            Self::Disc => {
                circle(0.5, 0.5, 0.42);
                circle(0.5, 0.5, 0.11);
            }
            Self::Headphones => {
                let points: Vec<_> = (0..=14).map(|i| (i as f32 / 14.0 * std::f32::consts::PI).sin_cos()).map(|(y, x)| (0.5 - 0.38 * x, 0.56 - 0.44 * y)).collect();
                line(&points);
                frame(0.08, 0.56, 0.16, 0.32);
                frame(0.76, 0.56, 0.16, 0.32);
            }
            Self::Keyboard => {
                frame(0.04, 0.26, 0.92, 0.48);
                for x in [0.2, 0.35, 0.5, 0.65, 0.8] {
                    dot(x, 0.42, 0.045);
                }
                line(&[(0.3, 0.6), (0.7, 0.6)]);
            }
            Self::Mouse => {
                let body = Rect::from_min_size(at(0.26, 0.08), vec2(0.48, 0.84) * size);
                painter.rect_stroke(body, size * 0.24, pen, StrokeKind::Middle);
                line(&[(0.5, 0.2), (0.5, 0.4)]);
            }
            Self::Wireless => line(&[(0.26, 0.3), (0.74, 0.7), (0.5, 0.92), (0.5, 0.08), (0.74, 0.3), (0.26, 0.7)]),
            Self::Wifi => {
                dot(0.5, 0.82, 0.08);
                for reach in [0.24_f32, 0.42, 0.6] {
                    let arc: Vec<(f32, f32)> = (0..=8).map(|step| (-0.78 + step as f32 * 0.195).sin_cos()).map(|(x, y)| (0.5 + x * reach, 0.82 - y * reach)).collect();
                    line(&arc);
                }
            }
            Self::Film => {
                frame(0.06, 0.18, 0.88, 0.64);
                painter.add(Shape::convex_polygon(vec![at(0.4, 0.34), at(0.4, 0.66), at(0.66, 0.5)], colour, Stroke::NONE));
            }
            Self::Television => {
                frame(0.04, 0.26, 0.92, 0.6);
                line(&[(0.3, 0.06), (0.5, 0.25), (0.7, 0.06)]);
                line(&[(0.3, 0.95), (0.7, 0.95)]);
            }
            Self::Music => {
                dot(0.28, 0.78, 0.13);
                dot(0.74, 0.68, 0.13);
                line(&[(0.38, 0.78), (0.38, 0.2), (0.84, 0.1), (0.84, 0.68)]);
            }
            Self::Backup => {
                line(&[(0.5, 0.06), (0.5, 0.56)]);
                line(&[(0.3, 0.38), (0.5, 0.58), (0.7, 0.38)]);
                line(&[(0.1, 0.6), (0.1, 0.9), (0.9, 0.9), (0.9, 0.6)]);
            }
            Self::Star | Self::Starred => {
                let point = |index: usize| {
                    let (turn, far) = (index as f32 * std::f32::consts::PI / 5.0, if index % 2 == 0 { 0.46 } else { 0.2 });
                    (0.5 + far * turn.sin(), 0.53 - far * turn.cos())
                };
                if matches!(self, Self::Starred) {
                    // From the middle outwards, because only simple shapes can be filled whole.
                    let mut inside = egui::Mesh::default();
                    inside.colored_vertex(at(0.5, 0.53), colour);
                    for index in 0..10 {
                        let (x, y) = point(index);
                        inside.colored_vertex(at(x, y), colour);
                        inside.add_triangle(0, index as u32 + 1, (index as u32 + 1) % 10 + 1);
                    }
                    painter.add(Shape::mesh(inside));
                }
                line(&(0..=10).map(|index| point(index % 10)).collect::<Vec<_>>());
            }
            Self::Tick => line(&[(0.12, 0.54), (0.4, 0.82), (0.9, 0.2)]),
            Self::Home => {
                line(&[(0.06, 0.5), (0.5, 0.1), (0.94, 0.5)]);
                line(&[(0.18, 0.42), (0.18, 0.9), (0.82, 0.9), (0.82, 0.42)]);
                line(&[(0.42, 0.9), (0.42, 0.62), (0.58, 0.62), (0.58, 0.9)]);
            }
            Self::Globe => {
                circle(0.5, 0.5, 0.42);
                line(&[(0.08, 0.5), (0.92, 0.5)]);
                let curve = |side: f32| {
                    let points: Vec<_> = (0..=12)
                        .map(|i| {
                            let a = i as f32 / 12.0 * std::f32::consts::PI;
                            (0.5 + side * 0.2 * a.sin(), 0.5 - 0.42 * a.cos())
                        })
                        .collect();
                    line(&points);
                };
                curve(1.0);
                curve(-1.0);
            }
            Self::Money => {
                circle(0.5, 0.5, 0.42);
                let pound = egui::FontId::new(size * 0.62, egui::FontFamily::Name("bold".into()));
                painter.text(at(0.5, 0.5), egui::Align2::CENTER_CENTER, "£", pound, colour);
            }
            Self::Document => {
                frame(0.18, 0.08, 0.64, 0.84);
                line(&[(0.32, 0.32), (0.68, 0.32)]);
                line(&[(0.32, 0.5), (0.68, 0.5)]);
                line(&[(0.32, 0.68), (0.54, 0.68)]);
            }
            Self::Grid => {
                frame(0.1, 0.14, 0.8, 0.72);
                line(&[(0.1, 0.38), (0.9, 0.38)]);
                line(&[(0.1, 0.62), (0.9, 0.62)]);
                line(&[(0.4, 0.14), (0.4, 0.86)]);
            }
            Self::Slides => {
                frame(0.08, 0.14, 0.84, 0.54);
                line(&[(0.5, 0.68), (0.5, 0.9)]);
                line(&[(0.3, 0.9), (0.7, 0.9)]);
                line(&[(0.28, 0.54), (0.42, 0.4), (0.55, 0.48), (0.72, 0.28)]);
            }
            Self::Photo => {
                frame(0.08, 0.16, 0.84, 0.68);
                dot(0.32, 0.38, 0.08);
                line(&[(0.12, 0.78), (0.4, 0.54), (0.55, 0.68), (0.7, 0.5), (0.88, 0.7)]);
            }
            Self::Folder => {
                line(&[(0.08, 0.82), (0.08, 0.2), (0.4, 0.2), (0.5, 0.32), (0.92, 0.32), (0.92, 0.82), (0.08, 0.82)]);
            }
            Self::Help => {
                circle(0.5, 0.5, 0.42);
                let mark = egui::FontId::new(size * 0.66, egui::FontFamily::Name("bold".into()));
                painter.text(at(0.5, 0.5), egui::Align2::CENTER_CENTER, "?", mark, colour);
            }
            Self::Settings => {
                for (y, knob) in [(0.24, 0.68), (0.5, 0.32), (0.76, 0.6)] {
                    line(&[(0.08, y), (0.92, y)]);
                    dot(knob, y, 0.11);
                }
            }
            Self::Power => {
                let points: Vec<_> = (0..=20)
                    .map(|i| {
                        let a = (-60.0 + 300.0 * i as f32 / 20.0).to_radians();
                        (0.5 + 0.38 * a.cos(), 0.54 + 0.38 * a.sin())
                    })
                    .collect();
                line(&points);
                line(&[(0.5, 0.08), (0.5, 0.48)]);
            }
            Self::Desktop if cfg!(windows) => {
                for (x, y) in [(0.1, 0.1), (0.54, 0.1), (0.1, 0.54), (0.54, 0.54)] {
                    painter.rect_filled(Rect::from_min_size(at(x, y), Vec2::splat(0.36 * size)), 1.0, colour);
                }
            }
            Self::Desktop => {
                frame(0.08, 0.12, 0.84, 0.58);
                line(&[(0.5, 0.7), (0.5, 0.9)]);
                line(&[(0.28, 0.9), (0.72, 0.9)]);
            }
            Self::Mail => {
                frame(0.06, 0.18, 0.88, 0.64);
                line(&[(0.08, 0.22), (0.5, 0.56), (0.92, 0.22)]);
            }
            Self::Lock => {
                let body = Rect::from_min_size(at(0.18, 0.46), vec2(0.64, 0.46) * size);
                painter.rect_filled(body, 0.08 * size, colour);
                line(&[(0.3, 0.48), (0.3, 0.3), (0.38, 0.14), (0.5, 0.1), (0.62, 0.14), (0.7, 0.3), (0.7, 0.48)]);
            }
            Self::Assistant => {
                circle(0.5, 0.5, 0.4);
                dot(0.38, 0.36, 0.1);
                line(&[(0.36, 0.7), (0.5, 0.76), (0.64, 0.7)]);
            }
            Self::Eye => {
                line(&[(0.04, 0.5), (0.24, 0.28), (0.5, 0.2), (0.76, 0.28), (0.96, 0.5), (0.76, 0.72), (0.5, 0.8), (0.24, 0.72), (0.04, 0.5)]);
                dot(0.5, 0.5, 0.15);
            }
            Self::Speaker => {
                line(&[(0.08, 0.36), (0.26, 0.36), (0.5, 0.14), (0.5, 0.86), (0.26, 0.64), (0.08, 0.64), (0.08, 0.36)]);
                line(&[(0.64, 0.34), (0.71, 0.5), (0.64, 0.66)]);
                line(&[(0.78, 0.2), (0.9, 0.5), (0.78, 0.8)]);
            }
            Self::Weather => {
                dot(0.68, 0.28, 0.13);
                line(&[(0.68, 0.02), (0.68, 0.08)]);
                line(&[(0.88, 0.1), (0.84, 0.14)]);
                line(&[(0.96, 0.28), (0.89, 0.28)]);
                line(&[(0.48, 0.1), (0.52, 0.14)]);
                line(&[(0.2, 0.84), (0.1, 0.76), (0.08, 0.64), (0.16, 0.54), (0.28, 0.52), (0.34, 0.42), (0.48, 0.38), (0.6, 0.44), (0.66, 0.54), (0.8, 0.56), (0.88, 0.66), (0.86, 0.78), (0.76, 0.84), (0.2, 0.84)]);
            }
            Self::News => {
                frame(0.08, 0.14, 0.84, 0.72);
                line(&[(0.2, 0.3), (0.8, 0.3)]);
                line(&[(0.2, 0.46), (0.46, 0.46)]);
                line(&[(0.2, 0.58), (0.46, 0.58)]);
                line(&[(0.2, 0.7), (0.46, 0.7)]);
                frame(0.58, 0.46, 0.22, 0.24);
            }
            Self::Calendar => {
                frame(0.1, 0.18, 0.8, 0.7);
                line(&[(0.1, 0.4), (0.9, 0.4)]);
                line(&[(0.3, 0.08), (0.3, 0.26)]);
                line(&[(0.7, 0.08), (0.7, 0.26)]);
                dot(0.34, 0.56, 0.06);
                dot(0.6, 0.56, 0.06);
                dot(0.34, 0.74, 0.06);
            }
            Self::Cake => {
                frame(0.12, 0.5, 0.76, 0.4);
                line(&[(0.12, 0.66), (0.31, 0.74), (0.5, 0.66), (0.69, 0.74), (0.88, 0.66)]);
                for x in [0.3, 0.5, 0.7] {
                    line(&[(x, 0.3), (x, 0.5)]);
                    dot(x, 0.2, 0.05);
                }
            }
            Self::Medicine => {
                frame(0.2, 0.08, 0.6, 0.18);
                frame(0.26, 0.26, 0.48, 0.66);
                line(&[(0.5, 0.44), (0.5, 0.74)]);
                line(&[(0.35, 0.59), (0.65, 0.59)]);
            }
            Self::People => {
                circle(0.35, 0.3, 0.15);
                line(&[(0.08, 0.84), (0.1, 0.66), (0.22, 0.56), (0.48, 0.56), (0.6, 0.66), (0.62, 0.84), (0.08, 0.84)]);
                circle(0.7, 0.36, 0.12);
                line(&[(0.7, 0.58), (0.82, 0.6), (0.92, 0.7), (0.93, 0.84), (0.74, 0.84)]);
            }
            Self::Leaf => {
                line(&[(0.16, 0.9), (0.4, 0.58), (0.68, 0.3)]);
                line(&[(0.3, 0.7), (0.24, 0.44), (0.42, 0.2), (0.88, 0.1), (0.82, 0.52), (0.6, 0.72), (0.3, 0.7)]);
            }
            Self::Pot => {
                line(&[(0.16, 0.42), (0.84, 0.42), (0.8, 0.86), (0.2, 0.86), (0.16, 0.42)]);
                line(&[(0.04, 0.52), (0.17, 0.52)]);
                line(&[(0.83, 0.52), (0.96, 0.52)]);
                line(&[(0.2, 0.3), (0.8, 0.3)]);
                line(&[(0.44, 0.18), (0.56, 0.18)]);
            }
            Self::Dice => {
                frame(0.12, 0.12, 0.76, 0.76);
                for (x, y) in [(0.32, 0.32), (0.68, 0.32), (0.5, 0.5), (0.32, 0.68), (0.68, 0.68)] {
                    dot(x, y, 0.075);
                }
            }
            Self::Microphone => {
                let body = Rect::from_min_size(at(0.36, 0.06), vec2(0.28, 0.5) * size);
                painter.rect_stroke(body, size * 0.14, pen, StrokeKind::Middle);
                line(&[(0.18, 0.46), (0.24, 0.64), (0.38, 0.74), (0.5, 0.76), (0.62, 0.74), (0.76, 0.64), (0.82, 0.46)]);
                line(&[(0.5, 0.76), (0.5, 0.94)]);
            }
            Self::Shield => {
                line(&[(0.5, 0.06), (0.86, 0.2), (0.82, 0.56), (0.7, 0.76), (0.5, 0.94), (0.3, 0.76), (0.18, 0.56), (0.14, 0.2), (0.5, 0.06)]);
                line(&[(0.5, 0.3), (0.5, 0.54)]);
                dot(0.5, 0.7, 0.06);
            }
            Self::Add => {
                line(&[(0.5, 0.14), (0.5, 0.86)]);
                line(&[(0.14, 0.5), (0.86, 0.5)]);
            }
            Self::Map => {
                line(&[(0.08, 0.22), (0.36, 0.1), (0.64, 0.22), (0.92, 0.1), (0.92, 0.78), (0.64, 0.9), (0.36, 0.78), (0.08, 0.9), (0.08, 0.22)]);
                line(&[(0.36, 0.1), (0.36, 0.78)]);
                line(&[(0.64, 0.22), (0.64, 0.9)]);
            }
            Self::Pin => {
                line(&[(0.5, 0.95), (0.24, 0.56), (0.2, 0.36), (0.3, 0.15), (0.5, 0.06), (0.7, 0.15), (0.8, 0.36), (0.76, 0.56), (0.5, 0.95)]);
                dot(0.5, 0.36, 0.11);
            }
            Self::Back => line(&[(0.64, 0.14), (0.3, 0.5), (0.64, 0.86)]),
            Self::Palette => {
                circle(0.5, 0.5, 0.42);
                dot(0.34, 0.36, 0.08);
                dot(0.62, 0.32, 0.08);
                dot(0.7, 0.58, 0.08);
                dot(0.36, 0.64, 0.08);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// The main thing to do on this screen.
    Main,
    Plain,
    /// For use on the dark background.
    Outline,
    Danger,
    /// The first choice on a coloured warning.
    Bold,
}

fn colours(look: &Look, style: Style) -> (Color32, Color32) {
    match style {
        Style::Main => (look.accent, look.on_accent),
        Style::Plain | Style::Outline => (look.surface, look.ink),
        Style::Danger => (look.danger, Color32::WHITE),
        Style::Bold => (Color32::BLACK, Color32::WHITE),
    }
}

/// The edge that shows where a box for writing is, and that it is being written in.
pub fn box_edge(ui: &Ui, look: &Look, response: &Response) {
    let edge = if response.has_focus() { Stroke::new(4.0, look.warning) } else { Stroke::new(2.0, look.accent_soft) };
    ui.painter().rect_stroke(response.rect, 6.0, edge, StrokeKind::Outside);
}

pub fn focus_ring(ui: &Ui, look: &Look, response: &Response, radius: f32) {
    if response.has_focus() {
        let painter = ui.painter();
        // Two rings, so that one of them shows on any colour.
        painter.rect_stroke(response.rect, radius, Stroke::new(3.0, look.background), StrokeKind::Outside);
        painter.rect_stroke(response.rect.expand(3.0), radius + 3.0, Stroke::new(4.0, look.warning), StrokeKind::Outside);
        response.scroll_to_me(None);
    }
}

pub fn shade(fill: Color32, response: &Response) -> Color32 {
    let [_, hovered, pressed] = Look::shades(fill);
    if response.is_pointer_button_down_on() {
        pressed
    } else if response.hovered() {
        hovered
    } else {
        fill
    }
}

/// The assistant's face. Each thing it does has a shape of its own as well as a
/// word beside it, so it never rests on colour or movement: rings while it
/// listens, dots while it thinks, and waves and an open mouth while it speaks.
pub fn face(painter: &Painter, area: Rect, fill: Color32, ink: Color32, mood: Mood, time: f32) {
    // Drawn on a square of 144 with the face in the middle, 80 across.
    let part = area.width() / 144.0;
    let middle = area.center();
    let at = |x: f32, y: f32| middle + vec2(x - 50.0, y - 50.0) * part;
    painter.circle_filled(middle, 40.0 * part, fill);
    let pen = Stroke::new((5.5 * part).max(1.5), ink);
    let ring = Stroke::new((5.0 * part).max(1.5), fill);
    let curve = |points: [(f32, f32); 3], stroke: Stroke| {
        let line = (0..=10).map(|step| {
            let t = step as f32 / 10.0;
            let mix = |a: f32, b: f32, c: f32| (1.0 - t).powi(2) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
            at(mix(points[0].0, points[1].0, points[2].0), mix(points[0].1, points[1].1, points[2].1))
        });
        painter.add(Shape::line(line.collect(), stroke));
    };
    if mood != Mood::Working {
        for x in [39.0, 61.0] {
            painter.circle_filled(at(x, 42.0), 4.6 * part, ink);
        }
    }
    match mood {
        Mood::Ready => curve([(36.0, 58.0), (50.0, 71.0), (64.0, 58.0)], pen),
        Mood::Asking => curve([(41.0, 61.0), (50.0, 66.0), (59.0, 61.0)], pen),
        Mood::Listening => {
            curve([(41.0, 61.0), (50.0, 67.0), (59.0, 61.0)], pen);
            painter.circle_stroke(middle, 50.0 * part, ring);
            let far = (0..=60).map(|step| middle + 60.0 * part * Vec2::angled(step as f32 / 60.0 * std::f32::consts::TAU)).collect::<Vec<_>>();
            painter.extend(Shape::dashed_line(&far, Stroke::new((3.0 * part).max(1.0), fill), 14.0 * part, 9.0 * part));
        }
        Mood::Working => {
            // Its eyes are down, and three dots go by beneath.
            for x in [34.0, 56.0] {
                curve([(x, 40.0), (x + 5.0, 34.0), (x + 10.0, 40.0)], pen);
            }
            curve([(43.0, 62.0), (50.0, 62.0), (57.0, 62.0)], pen);
            for index in 0..3 {
                let lift = (time * 3.0 - index as f32 * 0.7).sin().max(0.0) * 5.0;
                painter.circle_filled(at(28.0 + index as f32 * 22.0, 109.0 - lift), 6.0 * part, fill);
            }
        }
        Mood::Speaking => {
            painter.add(egui::epaint::EllipseShape::filled(at(50.0, 62.0), vec2(9.5, 7.5) * part, ink));
            for side in [-1.0f32, 1.0] {
                for (far, tall, out) in [(48.0, 18.0, 12.0), (60.0, 28.0, 18.0)] {
                    curve([(50.0 + side * far, 50.0 - tall), (50.0 + side * (far + out), 50.0), (50.0 + side * far, 50.0 + tall)], ring);
                }
            }
        }
    }
}

/// A button at least 56 points tall, sized to its words.
pub fn button(ui: &mut Ui, look: &Look, icon: Option<Icon>, label: &str, style: Style) -> Response {
    let (fill, ink) = colours(look, style);
    let icon_size = if icon.is_some() { 24.0 * look.scale } else { 0.0 };
    let gap = if icon.is_some() { 12.0 } else { 0.0 };
    let room = (ui.available_width() - 48.0 - icon_size - gap).max(80.0);
    let words = ui.painter().layout(label.to_owned(), look.bold(20.0), ink, room);
    let size = vec2(words.size().x + 48.0 + icon_size + gap, (words.size().y + 26.0).max(56.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let edge = if matches!(style, Style::Plain | Style::Outline) { look.press_edge() } else { Stroke::NONE };
    ui.painter().rect(rect, 12.0, shade(fill, &response), edge, StrokeKind::Inside);
    if let Some(icon) = icon {
        let at = pos2(rect.left() + 24.0, rect.center().y - icon_size / 2.0);
        icon.paint(ui.painter(), Rect::from_min_size(at, Vec2::splat(icon_size)), ink);
    }
    let at = pos2(rect.left() + 24.0 + icon_size + gap, rect.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, ink);
    focus_ring(ui, look, &response, 12.0);
    response
}

/// One place in the permanent list on the left. `colour` is its own colour, which
/// is only ever behind its picture. The place being shown has a light block
/// around it and an arrow as well.
pub fn navigation(ui: &mut Ui, look: &Look, icon: Icon, label: &str, colour: Option<Color32>, here: bool, height: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, here, label));
    let (fill, ink) = if here { (look.here, look.on_here) } else { (look.rail, look.on_rail) };
    ui.painter().rect_filled(rect, 10.0, shade(fill, &response));
    if here {
        let tip = pos2(rect.right() - 11.0, rect.center().y);
        let arrow = vec![tip, tip + vec2(-9.0, -8.0), tip + vec2(-9.0, 8.0)];
        ui.painter().add(Shape::convex_polygon(arrow, ink, Stroke::NONE));
    }
    let size = (36.0 * look.scale.min(1.2)).min(height - 4.0);
    let block = Rect::from_center_size(pos2(rect.left() + 8.0 + size / 2.0, rect.center().y), Vec2::splat(size));
    let sign = match colour {
        Some(colour) => {
            ui.painter().rect_filled(block, 9.0, colour);
            Color32::from_rgb(16, 35, 60)
        }
        None => {
            ui.painter().rect_stroke(block, 9.0, Stroke::new(1.5, ink), StrokeKind::Inside);
            ink
        }
    };
    icon.paint(ui.painter(), block.shrink(size * 0.2), sign);
    let left = block.right() + 12.0;
    let room = rect.right() - left - if here { 26.0 } else { 6.0 };
    let font = look.bold(19.0);
    let mut words = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), ink);
    if words.size().x > room {
        let smaller = egui::FontId { size: font.size * room / words.size().x, ..font };
        words = ui.painter().layout_no_wrap(label.to_owned(), smaller, ink);
    }
    ui.painter().galley(pos2(left, rect.center().y - words.size().y / 2.0), words, ink);
    focus_ring(ui, look, &response, 10.0);
    response
}

/// An on or off choice, or one of several. The state is a word, not only a colour.
pub fn choice(ui: &mut Ui, look: &Look, label: &str, about: &str, on: bool, one_of_many: bool) -> Response {
    let width = ui.available_width();
    let state = match (one_of_many, on) {
        (true, true) => "Chosen",
        (true, false) => "Choose",
        (false, true) => "On",
        (false, false) => "Off",
    };
    let tag_width = 110.0 * look.scale;
    let title = ui.painter().layout(label.to_owned(), look.bold(20.0), look.ink, width - tag_width - 60.0);
    let more = ui.painter().layout(about.to_owned(), look.text(18.0), look.ink_soft, width - tag_width - 60.0);
    let words = title.size().y + if about.is_empty() { 0.0 } else { more.size().y + 2.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, (words + 26.0).max(40.0 * look.scale + 20.0)), Sense::click());
    let role = if one_of_many { Role::RadioButton } else { Role::CheckBox };
    response.widget_info(|| WidgetInfo::selected(role, true, on, label));
    let edge = if on { Stroke::new(3.0, look.accent_words) } else { look.press_edge() };
    ui.painter().rect(rect, 12.0, shade(look.surface, &response), edge, StrokeKind::Inside);
    let top = rect.center().y - words / 2.0;
    let below = top + title.size().y + 2.0;
    ui.painter().galley(pos2(rect.left() + 20.0, top), title, look.ink);
    if !about.is_empty() {
        ui.painter().galley(pos2(rect.left() + 20.0, below), more, look.ink_soft);
    }
    let tag = Rect::from_center_size(
        pos2(rect.right() - 16.0 - tag_width / 2.0, rect.center().y),
        vec2(tag_width, 40.0 * look.scale),
    );
    let (fill, ink) = if on { (look.accent, look.on_accent) } else { (Color32::TRANSPARENT, look.ink) };
    ui.painter().rect(tag, 8.0, fill, Stroke::new(1.5, if on { look.accent } else { look.accent_soft }), StrokeKind::Inside);
    ui.painter().text(tag.center(), egui::Align2::CENTER_CENTER, state, look.bold(18.0), ink);
    focus_ring(ui, look, &response, 12.0);
    response
}

/// A labelled box to type in. The label stays visible while typing.
pub fn field(ui: &mut Ui, look: &Look, label: &str, text: &mut String, width: f32, dark: bool) -> Response {
    any_field(ui, look, label, text, width, dark, false)
}

/// For keys. The letters are hidden, and screen readers are told so.
pub fn secret(ui: &mut Ui, look: &Look, label: &str, text: &mut String, width: f32) -> Response {
    any_field(ui, look, label, text, width, true, true)
}

/// For a name or a few words, where words are offered.
pub fn wording(ui: &mut Ui, look: &Look, label: &str, text: &mut String, width: f32, dark: bool) -> Response {
    typing::line(ui, look, &Line { dark, words: true, ..Line::new(label, width) }, text)
}

fn any_field(ui: &mut Ui, look: &Look, label: &str, text: &mut String, width: f32, dark: bool, secret: bool) -> Response {
    typing::line(ui, look, &Line { dark, secret, ..Line::new(label, width) }, text)
}

/// A labelled box that shows what is chosen. Pressing it drops a list of choices
/// below it, which the page draws.
pub fn drop_box(ui: &mut Ui, look: &Look, label: &str, chosen: &str, empty: &str, open: bool, width: f32) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let name = ui.label(RichText::new(label).font(look.bold(18.0)).color(look.on_dark));
        // The box says it all, so that it is not read twice.
        ui.ctx().accesskit_node_builder(name.id, |node| node.set_hidden());
        let words = if chosen.is_empty() { empty } else { chosen };
        let sign = 16.0 * look.scale;
        let mut job = egui::text::LayoutJob::simple(words.to_owned(), look.text(22.0), look.ink, width - sign - 44.0);
        job.wrap.max_rows = 1;
        let words = ui.painter().layout_job(job);
        let (rect, response) = ui.allocate_exact_size(vec2(width, words.size().y + 28.0), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, label));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_value(if chosen.is_empty() { empty } else { chosen });
            node.set_expanded(open);
        });
        ui.painter().rect_filled(rect, 6.0, shade(look.surface, &response));
        box_edge(ui, look, &response);
        ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - words.size().y / 2.0), words, look.ink);
        // An arrow that points at the list, or back up when it is open.
        let middle = pos2(rect.right() - 16.0 - sign / 2.0, rect.center().y);
        let down = if open { -1.0 } else { 1.0 } * sign * 0.3;
        let arrow = vec![middle + vec2(-sign / 2.0, -down), middle + vec2(sign / 2.0, -down), middle + vec2(0.0, down)];
        ui.painter().add(egui::Shape::convex_polygon(arrow, look.ink, Stroke::NONE));
        focus_ring(ui, look, &response, 6.0);
        response
    })
    .inner
}

/// The size of the name of a page.
pub const TITLE: f32 = 32.0;

pub fn heading(ui: &mut Ui, look: &Look, text: &str) {
    let response = ui.label(RichText::new(text).font(look.title(TITLE)).color(look.on_dark));
    response.ctx.accesskit_node_builder(response.id, |node| {
        // Its words count as a name only for a label, so a heading needs them again.
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(text);
    });
}

/// A heading with the way back at the other end of the line. Returns whether to go back.
pub fn heading_with_back(ui: &mut Ui, look: &Look, text: &str, size: f32, back: &str) -> bool {
    let end = ui.painter().layout_no_wrap(back.to_owned(), look.bold(20.0), look.ink).size().x + 50.0;
    ui.horizontal(|ui| {
        let width = ui.available_width() - end - ui.spacing().item_spacing.x;
        ui.vertical(|ui| {
            ui.set_width(width.max(60.0));
            let name = ui.label(RichText::new(text).font(look.title(size)).color(look.on_dark));
            name.ctx.accesskit_node_builder(name.id, |node| {
                node.set_role(egui::accesskit::Role::Heading);
                node.set_label(text);
            });
        });
        button(ui, look, None, back, Style::Outline).clicked()
    })
    .inner
}

pub fn subheading(ui: &mut Ui, look: &Look, text: &str) {
    ui.add_space(6.0);
    let response = ui.label(RichText::new(text).font(look.title(24.0)).color(look.on_dark));
    response.ctx.accesskit_node_builder(response.id, |node| {
        // Its words count as a name only for a label, so a heading needs them again.
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(text);
    });
}

pub fn words(ui: &mut Ui, look: &Look, text: &str) {
    ui.label(RichText::new(text).font(look.text(20.0)).color(look.on_dark_soft));
}

/// A panel for reading.
pub fn panel<R>(ui: &mut Ui, look: &Look, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(look.surface)
        .stroke(look.edge())
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(20, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn ink(ui: &mut Ui, look: &Look, text: &str, size: f32, bold: bool) {
    let font = match bold {
        true if size >= 22.0 => look.title(size),
        true => look.bold(size),
        false => look.text(size),
    };
    ui.label(RichText::new(text).font(font).color(look.ink));
}

/// The middle part of a picture that fills a frame of another shape.
pub fn crop(picture: Vec2, frame: Vec2) -> Rect {
    let scale = (frame.x / picture.x).max(frame.y / picture.y);
    let part = frame / (picture * scale);
    Rect::from_center_size(pos2(0.5, 0.5), part)
}

/// A square key, such as a number on the PIN pad.
pub fn key(ui: &mut Ui, look: &Look, label: &str, size: Vec2, main: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let (fill, ink) = look.accent_if(main);
    ui.painter().rect(rect, 10.0, shade(fill, &response), look.press_edge(), StrokeKind::Inside);
    let font = if label.len() > 2 { look.bold(18.0) } else { look.bold(26.0) };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, font, ink);
    focus_ring(ui, look, &response, 10.0);
    response
}

/// A lower button, for the rows above a web page.
pub fn small(ui: &mut Ui, look: &Look, label: &str, fill: Color32, ink: Color32) -> Response {
    small_with(ui, look, None, label, fill, ink)
}

/// Puts something among the favourites, or takes it out. It says which in words.
pub fn favourite(ui: &mut Ui, look: &Look, on: bool, fill: Color32, ink: Color32) -> Response {
    let (icon, label) = if on { (Icon::Starred, "Take out of favourites") } else { (Icon::Star, "Add to favourites") };
    small_with(ui, look, Some(icon), label, fill, ink)
}

/// How wide a lower button is.
pub fn small_width(ui: &Ui, look: &Look, icon: bool, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_owned(), look.bold(18.0), look.ink).size().x + 28.0 + if icon { 22.0 * look.scale + 8.0 } else { 0.0 }
}

pub fn small_height(ui: &Ui, look: &Look) -> f32 {
    (ui.painter().layout_no_wrap("A".to_owned(), look.bold(18.0), look.ink).size().y + 18.0).max(44.0)
}

/// A lower button with a picture before its words.
pub fn small_with(ui: &mut Ui, look: &Look, icon: Option<Icon>, label: &str, fill: Color32, ink: Color32) -> Response {
    let ink = if ui.is_enabled() { ink } else { ink.gamma_multiply(0.45) };
    let words = ui.painter().layout_no_wrap(label.to_owned(), look.bold(18.0), ink);
    let sign = if icon.is_some() { 22.0 * look.scale } else { 0.0 };
    let before = if icon.is_some() { sign + 8.0 } else { 0.0 };
    let size = vec2(words.size().x + 28.0 + before, (words.size().y + 18.0).max(44.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let edge = if fill == look.accent { Stroke::NONE } else { look.press_edge() };
    ui.painter().rect(rect, 9.0, shade(fill, &response), edge, StrokeKind::Inside);
    if let Some(icon) = icon {
        icon.paint(ui.painter(), Rect::from_min_size(pos2(rect.left() + 14.0, rect.center().y - sign / 2.0), Vec2::splat(sign)), ink);
    }
    let at = pos2(rect.left() + 14.0 + before, rect.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, ink);
    focus_ring(ui, look, &response, 9.0);
    response
}

/// The top of a page: its name, a line about it, and its buttons at the other
/// end, with the main one last. They go under the name when there is no room.
pub fn header<R>(ui: &mut Ui, look: &Look, title: &str, about: &str, buttons: impl FnOnce(&mut Ui) -> R) -> R {
    let id = egui::Id::unique(("top of the page", title));
    // How wide the buttons were last time. They are drawn once unseen to find out.
    let known = ui.data(|data| data.get_temp::<f32>(id));
    let whole = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    let name = ui.painter().layout_no_wrap(title.to_owned(), look.title(TITLE), look.ink).size().x;
    let wide = known.unwrap_or(0.0);
    let line = ui.painter().layout_no_wrap(about.to_owned(), look.text(18.0), look.ink).size().x;
    let beside = name.max(line.min(260.0 * look.scale)).min(whole) + wide + 2.0 * gap <= whole;
    let words = |ui: &mut Ui| {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            heading(ui, look, title);
            if !about.is_empty() {
                ui.label(RichText::new(about).font(look.text(18.0)).color(look.on_dark_soft));
            }
        });
    };
    let row = |ui: &mut Ui| {
        let shown = ui.scope(|ui| {
            // As wide as they like to be, to find out how wide that is.
            if beside {
                ui.set_max_width(whole);
            }
            buttons(ui)
        });
        let now = shown.response.rect.width();
        if (now - wide).abs() > 0.5 && beside {
            ui.data_mut(|data| data.insert_temp(id, now));
            ui.ctx().request_discard("the buttons at the top have changed");
        }
        shown.inner
    };
    if beside {
        ui.horizontal_top(|ui| {
            let room = whole - wide - gap;
            ui.vertical(|ui| {
                ui.set_width(room);
                words(ui);
            });
            ui.horizontal(row).inner
        })
        .inner
    } else {
        words(ui);
        ui.horizontal_wrapped(row).inner
    }
}

/// The room on each side of the words of a choice.
const SEGMENT: f32 = 15.0;

/// How wide the strip of choices is when they are joined.
pub fn segments_width(ui: &Ui, look: &Look, choices: &[(&str, bool)]) -> f32 {
    let words: f32 = choices.iter().map(|(name, _)| ui.painter().layout_no_wrap((*name).to_owned(), look.bold(18.0), look.ink).size().x + 2.0 * SEGMENT).sum();
    words + 15.0 * look.scale + 16.0
}

/// Choices joined into one strip, of which one is on. That one is filled in and
/// has a tick as well. They come apart into rows when there is no room for the strip.
pub fn segments(ui: &mut Ui, look: &Look, role: Role, choices: &[(&str, bool)]) -> Option<usize> {
    let pad = SEGMENT;
    let sign = 15.0 * look.scale;
    let height = (18.0 * look.scale * 1.3 + 16.0).max(44.0);
    let words: Vec<_> = choices.iter().map(|(name, on)| ui.painter().layout_no_wrap((*name).to_owned(), look.bold(18.0), look.accent_if(*on).1)).collect();
    let wide = |index: usize| words[index].size().x + 2.0 * pad + if choices[index].1 { sign + 8.0 } else { 0.0 };
    let joined = segments_width(ui, look, choices) <= ui.available_width();
    let mut pressed = None;
    let mut all = |ui: &mut Ui| {
        if joined {
            ui.spacing_mut().item_spacing.x = 0.0;
        }
        for (index, (name, on)) in choices.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(wide(index), height), Sense::click());
            response.widget_info(|| WidgetInfo::selected(role, true, *on, *name));
            let (fill, ink) = look.accent_if(*on);
            let edge = if joined || *on { Stroke::NONE } else { look.press_edge() };
            ui.painter().rect(rect, 8.0, shade(fill, &response), edge, StrokeKind::Inside);
            let mut left = rect.left() + pad;
            if *on {
                let tick = Rect::from_min_size(pos2(left, rect.center().y - sign / 2.0), Vec2::splat(sign));
                Icon::Tick.paint(ui.painter(), tick, ink);
                left += sign + 8.0;
            }
            ui.painter().galley(pos2(left, rect.center().y - words[index].size().y / 2.0), words[index].clone(), ink);
            focus_ring(ui, look, &response, 8.0);
            if response.clicked() {
                pressed = Some(index);
            }
        }
    };
    if joined {
        ui.horizontal(|ui| {
            Frame::new().fill(look.surface).stroke(look.press_edge()).corner_radius(11).inner_margin(Margin::same(3)).show(ui, |ui| ui.horizontal(&mut all));
        });
    } else {
        ui.horizontal_wrapped(&mut all);
    }
    pressed
}

pub fn cross(ui: &Ui, area: Rect, colour: Color32) {
    let arm = 7.0;
    for side in [-1.0, 1.0] {
        let ends = [area.center() + vec2(-arm, -arm * side), area.center() + vec2(arm, arm * side)];
        ui.painter().line_segment(ends, Stroke::new(3.0, colour));
    }
}

/// One open page. Returns whether it was chosen, and whether it was closed.
pub fn tab(ui: &mut Ui, look: &Look, title: &str, here: bool, width: f32) -> (bool, bool) {
    let height = (30.0 * look.scale + 14.0).max(44.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, here, title));
    let (fill, ink) = if here { (look.accent_faint, look.ink) } else { (look.navigation, look.on_dark) };
    ui.painter().rect(rect, 9.0, shade(fill, &response), Stroke::new(1.5, look.accent_soft), StrokeKind::Inside);
    if here {
        let line = Rect::from_min_max(pos2(rect.left() + 10.0, rect.bottom() - 5.0), pos2(rect.right() - 10.0, rect.bottom() - 1.0));
        ui.painter().rect_filled(line, 2.0, look.accent_words);
    }
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_owned(), if here { look.bold(17.0) } else { look.text(17.0) }, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((width - 56.0).max(10.0));
    let words = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - words.size().y / 2.0), words, ink);
    focus_ring(ui, look, &response, 9.0);
    let area = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(38.0, height));
    let close = ui.interact(area, response.id.with("close"), Sense::click());
    close.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Close {title}")));
    cross(ui, area, if close.hovered() || close.has_focus() { look.warning } else { ink });
    (response.clicked(), close.clicked())
}

/// One of the user's own words. Returns whether it is to go.
pub fn word_tile(ui: &mut Ui, look: &Look, word: &str, width: f32) -> bool {
    let height = (20.0 * look.scale * 1.3 + 18.0).max(48.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect(rect, 9.0, look.surface, Stroke::new(1.5, look.accent_soft), StrokeKind::Inside);
    let area = Rect::from_min_max(pos2(rect.right() - height, rect.top()), rect.max);
    let remove = ui.interact(area, ui.scope_id().with(("take out", word)), Sense::click());
    remove.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Take out {word}")));
    let mut job = egui::text::LayoutJob::simple_singleline(word.to_owned(), look.bold(20.0), look.ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - height - 16.0);
    let shown = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left() + 14.0, rect.center().y - shown.size().y / 2.0), shown, look.ink);
    cross(ui, area, if remove.hovered() || remove.has_focus() { look.danger_words } else { look.ink_soft });
    focus_ring(ui, look, &remove, 9.0);
    remove.clicked()
}

pub fn button_width(ui: &Ui, look: &Look, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_owned(), look.bold(20.0), look.ink).size().x + 50.0
}

/// Fills the rest of the row.
pub fn address_box(ui: &mut Ui, look: &Look, text: &mut String, label: &str, done: &str, finder: Option<&dyn Fn(&str) -> Vec<Hint>>) -> Response {
    let words = finder.is_none();
    typing::line(ui, look, &Line { size: 18.0, inside: true, words, finder, at_once: true, done, ..Line::new(label, ui.available_width() - 6.0) }, text)
}

/// One line of news with a few answers beside it.
pub fn banner(ui: &mut Ui, look: &Look, fill: Color32, ink: Color32, text: &str, answers: &[&str], mut pressed: impl FnMut(usize)) {
    let mut choice = None;
    Frame::new().fill(fill).corner_radius(9).stroke(Stroke::new(1.5, look.accent_soft)).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            // As tall as the buttons, so the words sit level with them.
            ui.set_row_height(18.0 * look.scale + 20.0);
            ui.label(RichText::new(text).font(look.bold(18.0)).color(ink));
            for (index, answer) in answers.iter().enumerate() {
                if small(ui, look, answer, look.surface, look.ink).clicked() {
                    choice = Some(index);
                }
            }
        });
    });
    if let Some(choice) = choice {
        pressed(choice);
    }
}

/// Words that lead somewhere, with a line beneath them.
pub fn link(ui: &mut Ui, look: &Look, label: &str) -> Response {
    let words = ui.painter().layout_no_wrap(label.to_owned(), look.bold(18.0), look.accent_words);
    let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + 4.0, (words.size().y + 14.0).max(40.0)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let at = pos2(rect.left() + 2.0, rect.center().y - words.size().y / 2.0);
    let under = at.y + words.size().y;
    ui.painter().hline(at.x..=at.x + words.size().x, under, Stroke::new(if response.hovered() { 3.0 } else { 1.5 }, look.accent_words));
    ui.painter().galley(at, words, look.accent_words);
    focus_ring(ui, look, &response, 6.0);
    response
}

/// The name of a panel, alone on its line.
pub fn title(ui: &mut Ui, look: &Look, text: &str) {
    let name = ui.label(RichText::new(text).font(look.title(22.0)).color(look.ink));
    name.ctx.accesskit_node_builder(name.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(text);
    });
}

fn title_and<R>(ui: &mut Ui, look: &Look, title: &str, wide: f32, end: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let room = ui.available_width() - wide - ui.spacing().item_spacing.x;
        ui.allocate_ui_with_layout(vec2(room.max(60.0), 0.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(room.max(60.0));
            let name = ui.label(RichText::new(title).font(look.title(22.0)).color(look.ink));
            name.ctx.accesskit_node_builder(name.id, |node| {
                node.set_role(egui::accesskit::Role::Heading);
                node.set_label(title);
            });
        });
        end(ui)
    })
    .inner
}

/// The top of a panel, with a way to see more at its other end. Returns whether that was pressed.
pub fn title_and_link(ui: &mut Ui, look: &Look, title: &str, label: &str) -> bool {
    let wide = ui.painter().layout_no_wrap(label.to_owned(), look.bold(18.0), look.ink).size().x + 4.0;
    title_and(ui, look, title, wide, |ui| link(ui, look, label).clicked())
}

/// The top of a panel, with a few words at its other end.
pub fn title_and_note(ui: &mut Ui, look: &Look, title: &str, note: &str) {
    let wide = ui.painter().layout_no_wrap(note.to_owned(), look.text(18.0), look.ink).size().x;
    title_and(ui, look, title, wide, |ui| {
        if !note.is_empty() {
            ui.label(RichText::new(note).font(look.text(18.0)).color(look.ink_soft));
        }
    });
}

/// Choices joined into a strip, with something else at the other end of the
/// line, `wide` across. It goes beneath when there is no room for both.
pub fn segments_beside(ui: &mut Ui, look: &Look, role: Role, choices: &[(&str, bool)], wide: f32, end: impl FnOnce(&mut Ui)) -> Option<usize> {
    if segments_width(ui, look, choices) + wide + 2.0 * ui.spacing().item_spacing.x > ui.available_width() {
        let pressed = segments(ui, look, role, choices);
        if wide > 0.0 {
            ui.horizontal_wrapped(end);
        }
        return pressed;
    }
    ui.horizontal(|ui| {
        let shown = ui.scope(|ui| segments(ui, look, role, choices));
        let row = shown.response.rect;
        let right = ui.max_rect().right();
        let area = Rect::from_min_max(pos2(right - wide, row.top()), pos2(right, row.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)), end);
        shown.inner
    })
    .inner
}

/// The last thing in a panel, against its bottom edge when there is room above.
pub fn at_foot<R>(ui: &mut Ui, id: &str, bottom: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = egui::Id::unique(("foot of", id));
    // How tall it was last time. It is drawn once unseen to find out.
    let known = ui.data(|data| data.get_temp::<f32>(id));
    let left = bottom - ui.cursor().top() - known.unwrap_or(44.0) - ui.spacing().item_spacing.y;
    if left > 0.0 {
        ui.add_space(left);
    }
    let shown = ui.scope(add);
    let now = shown.response.rect.height();
    if known.is_none_or(|known| (known - now).abs() > 0.5) {
        ui.data_mut(|data| data.insert_temp(id, now));
        ui.ctx().request_discard("the foot of a panel has changed");
    }
    shown.inner
}

/// How tall one `line` is.
pub fn line_height(ui: &Ui, look: &Look) -> f32 {
    let one = |font| ui.painter().layout_no_wrap("Ag".to_owned(), font, look.ink).size().y;
    one(look.bold(19.0)) + one(look.text(17.0)) + 18.0
}

/// A line in a list, with an amount at its end and a rule beneath it. It is
/// read out as `name`, and can be pressed when `press` is set.
#[allow(clippy::too_many_arguments)]
pub fn line(ui: &mut Ui, look: &Look, title: &str, about: &str, end: &str, name: &str, press: bool, rule: bool) -> Response {
    let width = ui.available_width();
    let end = ui.painter().layout_no_wrap(end.to_owned(), look.bold(19.0), look.ink);
    let words = |text: &str, font, ink| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((width - end.size().x - 24.0).max(20.0));
        ui.painter().layout_job(job)
    };
    let (title, about) = (words(title, look.bold(19.0), look.ink), words(about, look.text(17.0), look.ink_soft));
    let (rect, response) = ui.allocate_exact_size(vec2(width, line_height(ui, look)), if press { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::labeled(if press { Role::Button } else { Role::Label }, true, name));
    let area = rect.expand2(vec2(8.0, -2.0));
    if press && response.hovered() {
        ui.painter().rect(area, 9.0, look.accent_faint, look.press_edge(), StrokeKind::Inside);
    } else if rule {
        ui.painter().hline(rect.x_range(), rect.bottom(), look.edge());
    }
    let top = rect.center().y - (title.size().y + about.size().y) / 2.0;
    let below = top + title.size().y;
    ui.painter().galley(pos2(rect.left(), top), title, look.ink);
    ui.painter().galley(pos2(rect.left(), below), about, look.ink_soft);
    ui.painter().galley(pos2(rect.right() - end.size().x, rect.center().y - end.size().y / 2.0), end, look.ink);
    if response.has_focus() {
        ui.painter().rect_stroke(area, 9.0, Stroke::new(3.5, look.warning), StrokeKind::Inside);
    }
    response
}

/// One figure in a strip: what it is, how much, and a few words about it.
pub struct Figure {
    pub name: &'static str,
    pub amount: String,
    pub about: String,
    /// The one that matters most has a tint.
    pub main: bool,
}

/// Figures side by side in one panel, or two by two when there is less room.
pub fn figures(ui: &mut Ui, look: &Look, all: &[Figure]) {
    let whole = ui.available_width();
    let across = if whole / all.len() as f32 >= 200.0 * look.scale { all.len() } else if whole >= 400.0 * look.scale { 2 } else { 1 };
    let wide = whole / across as f32;
    let lay = |text: &str, font, ink| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(wide - 40.0);
        ui.painter().layout_job(job)
    };
    let cells: Vec<_> = all.iter().map(|one| [lay(one.name, look.bold(18.0), look.ink), lay(&one.amount, look.bold(29.0), look.ink), lay(&one.about, look.text(17.0), look.ink_soft)]).collect();
    let tall = cells.iter().map(|cell| cell.iter().map(|words| words.size().y).sum::<f32>()).fold(0.0, f32::max) + 28.0;
    let rows = all.len().div_ceil(across);
    let (rect, _) = ui.allocate_exact_size(vec2(whole, tall * rows as f32), Sense::hover());
    ui.painter().rect_filled(rect, 14.0, look.surface);
    for (index, (one, words)) in all.iter().zip(cells).enumerate() {
        let (row, column) = (index / across, index % across);
        let area = Rect::from_min_size(rect.min + vec2(wide * column as f32, tall * row as f32), vec2(wide, tall));
        if one.main {
            let round = |on: bool| if on { 14 } else { 0 };
            let (first, last, left, right) = (row == 0, row + 1 == rows, column == 0, column + 1 == across);
            let corners = CornerRadius { nw: round(first && left), ne: round(first && right), sw: round(last && left), se: round(last && right) };
            ui.painter().rect_filled(area, corners, look.accent_faint);
        }
        if column > 0 {
            ui.painter().vline(area.left(), area.y_range(), look.edge());
        }
        if row > 0 {
            ui.painter().hline(area.x_range(), area.top(), look.edge());
        }
        let shown = ui.interact(area, egui::Id::unique(("figure", one.name)), Sense::hover());
        shown.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{}: {}, {}", one.name, one.amount, one.about)));
        let mut at = area.min + vec2(20.0, 14.0);
        for galley in words {
            let tall = galley.size().y;
            ui.painter().galley(at, galley, look.ink);
            at.y += tall;
        }
    }
    ui.painter().rect_stroke(rect, 14.0, look.edge(), StrokeKind::Inside);
}

/// One line in a list, with the word for what pressing it does at its end. The
/// whole of it can be pressed.
pub fn row(ui: &mut Ui, look: &Look, icon: Icon, title: &str, about: &str, action: &str) -> Response {
    row_with(ui, look, icon, title, about, action, true)
}

/// The same. Without `says`, what pressing it does is only read out.
pub fn row_with(ui: &mut Ui, look: &Look, icon: Icon, title: &str, about: &str, action: &str, says: bool) -> Response {
    let width = ui.available_width();
    let end = ui.painter().layout_no_wrap(if says { action } else { "" }.to_owned(), look.bold(18.0), look.accent_words);
    let size = 28.0 * look.scale.min(1.3);
    let room = width - size - end.size().x - if end.size().x > 0.0 { 52.0 } else { 34.0 };
    let words = |text: &str, font, ink| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(20.0));
        ui.painter().layout_job(job)
    };
    let (title_text, about_text) = (words(title, look.bold(20.0), look.ink), words(about, look.text(17.0), look.ink_soft));
    let tall = title_text.size().y + about_text.size().y;
    let sense = if action.is_empty() { Sense::hover() } else { Sense::click() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, tall + 14.0), sense);
    let name = if action.is_empty() { format!("{title}. {about}") } else { format!("{action} {title}. {about}") };
    let role = if action.is_empty() { Role::Label } else { Role::Button };
    response.widget_info(|| WidgetInfo::labeled(role, true, &name));
    if !action.is_empty() {
        ui.painter().rect(rect, 9.0, shade(look.surface, &response), Stroke::new(1.0, look.accent_soft), StrokeKind::Inside);
    }
    let at = pos2(rect.left() + 12.0, rect.center().y - size / 2.0);
    icon.paint(ui.painter(), Rect::from_min_size(at, Vec2::splat(size)), look.accent_words);
    let left = at.x + size + 14.0;
    let below = rect.top() + 7.0 + title_text.size().y;
    ui.painter().galley(pos2(left, rect.top() + 7.0), title_text, look.ink);
    ui.painter().galley(pos2(left, below), about_text, look.ink_soft);
    ui.painter().galley(pos2(rect.right() - 12.0 - end.size().x, rect.center().y - end.size().y / 2.0), end, look.accent_words);
    focus_ring(ui, look, &response, 9.0);
    response
}

/// A box as wide as the screen allows, with Search at its end. Returns whether to search.
pub fn search(ui: &mut Ui, look: &Look, label: &str, text: &mut String, ready: bool, finder: &dyn Fn(&str) -> Vec<Hint>) -> bool {
    let line = Line { words: true, finder: Some(finder), at_once: true, done: "Search", ..Line::new(label, 0.0) };
    line_and_button(ui, look, &line, text, ready, Style::Main)
}

/// The same, with another word on a quieter button.
pub fn search_beside(ui: &mut Ui, look: &Look, label: &str, done: &str, text: &mut String, ready: bool, finder: &dyn Fn(&str) -> Vec<Hint>) -> bool {
    let line = Line { words: true, finder: Some(finder), at_once: true, done, ..Line::new(label, 0.0) };
    line_and_button(ui, look, &line, text, ready, Style::Plain)
}

/// The same, with another word on the button. Returns whether it was pressed
/// with something typed.
pub fn ask_line(ui: &mut Ui, look: &Look, label: &str, done: &str, text: &mut String) -> bool {
    ask_with(ui, look, label, done, text, false, Style::Main)
}

/// The same, beside a button that matters more. `ready` starts the typing.
pub fn ask_beside(ui: &mut Ui, look: &Look, label: &str, done: &str, text: &mut String, ready: bool) -> bool {
    ask_with(ui, look, label, done, text, ready, Style::Plain)
}

fn ask_with(ui: &mut Ui, look: &Look, label: &str, done: &str, text: &mut String, ready: bool, style: Style) -> bool {
    line_and_button(ui, look, &Line { words: true, at_once: true, done, ..Line::new(label, 0.0) }, text, ready, style) && !text.trim().is_empty()
}

fn line_and_button(ui: &mut Ui, look: &Look, line: &Line, text: &mut String, ready: bool, style: Style) -> bool {
    let end = button_width(ui, look, line.done);
    ui.horizontal(|ui| {
        let width = ui.available_width() - end - ui.spacing().item_spacing.x;
        let typed = typing::line(ui, look, &Line { width, ..*line }, text);
        if ready {
            // Somebody quick may have begun before the box was there.
            if !typed.has_focus() {
                typing::begin_with(ui.ctx(), typed.id, text);
            }
            typed.request_focus();
        }
        let entered = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let pressed = ui.vertical(|ui| {
            ui.add_space(24.0 * look.scale + 6.0);
            button(ui, look, None, line.done, style)
        });
        entered || pressed.inner.clicked()
    })
    .inner
}

/// A row that stands by itself on the background.
pub fn row_card(ui: &mut Ui, look: &Look, icon: Icon, title: &str, about: &str, action: &str) -> Response {
    panel(ui, look, |ui| row(ui, look, icon, title, about, action))
}

/// A picture with a title and a line beneath, for the top of a panel.
pub fn titled(ui: &mut Ui, look: &Look, icon: Icon, title: &str, about: &str) {
    ui.horizontal(|ui| {
        let (area, _) = ui.allocate_exact_size(Vec2::splat(40.0 * look.scale.min(1.3)), Sense::hover());
        icon.paint(ui.painter(), area, look.accent_words);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ink(ui, look, title, 22.0, true);
            ink(ui, look, about, 18.0, false);
        });
    });
}

/// A button whose short words need more explaining to a screen reader.
pub fn named_button(ui: &mut Ui, look: &Look, label: &str, name: &str, style: Style) -> Response {
    let response = button(ui, look, None, label, style);
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(name));
    response
}

/// Where a folder is: "Pictures › Christmas 2025". Each part can be pressed to
/// go back to it, except the last, which is already open.
pub fn place(ui: &mut Ui, look: &Look, parts: &[(String, std::path::PathBuf)]) -> Option<std::path::PathBuf> {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("You are in:").font(look.text(18.0)).color(look.on_dark_soft));
        for (index, (name, path)) in parts.iter().enumerate() {
            if index > 0 {
                ui.label(RichText::new("›").font(look.bold(22.0)).color(look.on_dark));
            }
            if index + 1 == parts.len() {
                ui.label(RichText::new(name).font(look.bold(20.0)).color(look.on_dark));
            } else if small(ui, look, name, look.navigation, look.on_dark).clicked() {
                chosen = Some(path.clone());
            }
        }
    });
    chosen
}

/// How tall one `kind` is.
pub fn kind_height(ui: &Ui, look: &Look) -> f32 {
    (ui.painter().layout_no_wrap("Ag".to_owned(), look.bold(19.0), look.ink).size().y + 20.0).max(46.0)
}

/// One kind of thing in a list down the side, with how many there are.
pub fn kind(ui: &mut Ui, look: &Look, icon: Icon, name: &str, count: usize, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), kind_height(ui, look)), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format!("{name}, {count}")));
    if on {
        ui.painter().rect(rect, 10.0, look.accent_faint, Stroke::new(2.5, look.accent_words), StrokeKind::Inside);
    } else if response.hovered() {
        ui.painter().rect(rect, 10.0, look.accent_faint, look.press_edge(), StrokeKind::Inside);
    }
    let size = 24.0 * look.scale.min(1.4);
    icon.paint(ui.painter(), Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - size / 2.0), Vec2::splat(size)), look.accent_words);
    let count = ui.painter().layout_no_wrap(count.to_string(), look.text(18.0), look.ink);
    let name = ui.painter().layout_no_wrap(name.to_owned(), look.bold(19.0), look.ink);
    ui.painter().galley(pos2(rect.left() + size + 24.0, rect.center().y - name.size().y / 2.0), name, look.ink);
    ui.painter().galley(pos2(rect.right() - 14.0 - count.size().x, rect.center().y - count.size().y / 2.0), count, look.ink);
    focus_ring(ui, look, &response, 10.0);
    response
}

/// One file in a list, with what pressing it does drawn as a button at its end.
/// The whole line can be pressed.
pub fn file(ui: &mut Ui, look: &Look, icon: Icon, name: &str, about: &str, action: &str) -> Response {
    let width = ui.available_width();
    let word = ui.painter().layout_no_wrap(action.to_owned(), look.bold(18.0), look.ink);
    let button = vec2(word.size().x + 28.0, (word.size().y + 16.0).max(42.0));
    let sign = 42.0 * look.scale.min(1.3);
    let painter = ui.painter().clone();
    let words = |text: &str, font, ink| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((width - button.x - sign - 48.0).max(20.0));
        painter.layout_job(job)
    };
    let (title, line) = (words(name, look.bold(19.0), look.ink), words(about, look.text(17.0), look.ink_soft));
    let (rect, response) = ui.allocate_exact_size(vec2(width, file_height(ui, look)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{action} {name}")));
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(about));
    if response.hovered() {
        ui.painter().rect(rect, 10.0, look.accent_faint, look.press_edge(), StrokeKind::Inside);
    } else {
        ui.painter().hline(rect.x_range().shrink(6.0), rect.bottom(), look.edge());
    }
    let tile = Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - sign / 2.0), Vec2::splat(sign));
    ui.painter().rect_filled(tile, 9.0, look.accent_faint);
    icon.paint(ui.painter(), tile.shrink(sign * 0.22), look.accent_words);
    let left = tile.right() + 14.0;
    let top = rect.center().y - (title.size().y + line.size().y) / 2.0;
    let below = top + title.size().y;
    ui.painter().galley(pos2(left, top), title, look.ink);
    ui.painter().galley(pos2(left, below), line, look.ink_soft);
    let area = Rect::from_center_size(pos2(rect.right() - 10.0 - button.x / 2.0, rect.center().y), button);
    ui.painter().rect(area, 9.0, look.surface, look.press_edge(), StrokeKind::Inside);
    ui.painter().galley(area.center() - word.size() / 2.0, word, look.ink);
    focus_ring(ui, look, &response, 10.0);
    // A long name can be read by resting the mouse on it.
    response.on_hover_text(name)
}

/// How tall one `file` is.
pub fn file_height(ui: &Ui, look: &Look) -> f32 {
    let one = |font| ui.painter().layout_no_wrap("Ag".to_owned(), font, look.ink).size().y;
    (one(look.bold(19.0)) + one(look.text(17.0)) + 14.0).max(60.0)
}

/// What a line in the list of emails says.
pub struct Letter<'a> {
    pub who: &'a str,
    pub subject: &'a str,
    pub when: &'a str,
    /// Anything else, such as that it has a file.
    pub also: &'a str,
    pub new: bool,
    /// Something about who it is from looks wrong.
    pub scam: bool,
    /// The one that is open beside the list.
    pub open: bool,
}

/// How tall one `letter` is.
pub fn letter_height(ui: &Ui, look: &Look) -> f32 {
    2.0 * ui.painter().layout_no_wrap("Ag".to_owned(), look.bold(19.0), look.ink).size().y + 22.0
}

/// One email in the list: who, when, and what it is about.
pub fn letter(ui: &mut Ui, look: &Look, one: &Letter) -> Response {
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let words = |text: &str, font, ink, room: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(20.0));
        painter.layout_job(job)
    };
    let when = words(one.when, look.text(17.0), look.ink_soft, width * 0.5);
    let who = words(one.who, look.bold(19.0), look.ink, width - when.size().x - 42.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, letter_height(ui, look)), Sense::click());
    let before = match (one.scam, one.new) {
        (true, true) => "New. May be a scam. ",
        (true, false) => "May be a scam. ",
        (false, true) => "New. ",
        (false, false) => "",
    };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, one.open, format!("{before}{}. {}. {}{}{}", one.who, one.subject, one.when, if one.also.is_empty() { "" } else { ", " }, one.also)));
    if one.open {
        ui.painter().rect(rect, 10.0, look.accent_faint, Stroke::new(2.5, look.accent_words), StrokeKind::Inside);
    } else if response.hovered() {
        ui.painter().rect(rect, 10.0, look.accent_faint, look.press_edge(), StrokeKind::Inside);
    } else {
        ui.painter().hline(rect.x_range().shrink(4.0), rect.bottom(), look.edge());
    }
    let top = rect.top() + 9.0;
    let below = top + who.size().y + 3.0;
    let mut left = rect.left() + 14.0;
    ui.painter().galley(pos2(rect.right() - 14.0 - when.size().x, top + 2.0), when, look.ink_soft);
    ui.painter().galley(pos2(left, top), who, look.ink);
    if one.scam {
        let sign = 20.0 * look.scale.min(1.4);
        Icon::Shield.paint(ui.painter(), Rect::from_min_size(pos2(left, below + 2.0), Vec2::splat(sign)), look.danger_words);
        let tag = ui.painter().layout_no_wrap("May be a scam.".to_owned(), look.bold(17.0), look.danger_words);
        let wide = tag.size().x;
        ui.painter().galley(pos2(left + sign + 6.0, below + 1.0), tag, look.danger_words);
        left += sign + wide + 14.0;
    } else if one.new {
        let tag = ui.painter().layout_no_wrap("New".to_owned(), look.bold(16.0), look.on_accent);
        let area = Rect::from_min_size(pos2(left, below), tag.size() + vec2(16.0, 4.0));
        ui.painter().rect_filled(area, 6.0, look.accent);
        ui.painter().galley(area.min + vec2(8.0, 2.0), tag, look.on_accent);
        left = area.right() + 10.0;
    }
    let also = words(one.also, look.text(16.0), look.ink_soft, width * 0.45);
    let subject = words(one.subject, if one.new { look.bold(18.0) } else { look.text(18.0) }, look.ink, rect.right() - left - 14.0 - if also.size().x > 0.0 { also.size().x + 12.0 } else { 0.0 });
    ui.painter().galley(pos2(left, below), subject, look.ink);
    ui.painter().galley(pos2(rect.right() - 14.0 - also.size().x, below + 1.0), also, look.ink_soft);
    focus_ring(ui, look, &response, 10.0);
    response
}
