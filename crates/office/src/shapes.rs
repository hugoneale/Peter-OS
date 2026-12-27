//! The outlines of shapes on slides.

use crate::{canvas::Area, xml::Element};
use tiny_skia::{Path, PathBuilder};

/// A bend for a quarter of a circle.
const ROUND: f64 = 0.552_284_75;

struct Drawing {
    path: PathBuilder,
    area: Area,
    at: (f64, f64),
}

impl Drawing {
    fn point(&self, x: f64, y: f64) -> (f32, f32) {
        ((self.area[0] + x) as f32, (self.area[1] + y) as f32)
    }

    fn to(&mut self, x: f64, y: f64) {
        let (px, py) = self.point(x, y);
        if self.path.is_empty() { self.path.move_to(px, py) } else { self.path.line_to(px, py) }
        self.at = (x, y);
    }

    fn start(&mut self, x: f64, y: f64) {
        let (px, py) = self.point(x, y);
        self.path.move_to(px, py);
        self.at = (x, y);
    }

    fn bend(&mut self, a: (f64, f64), b: (f64, f64), end: (f64, f64)) {
        let (a, b, to) = (self.point(a.0, a.1), self.point(b.0, b.1), self.point(end.0, end.1));
        self.path.cubic_to(a.0, a.1, b.0, b.1, to.0, to.1);
        self.at = end;
    }

    /// Part of an oval, in degrees, from where it is now.
    fn turn(&mut self, wide: f64, tall: f64, from: f64, by: f64) {
        let (from, by) = (from.to_radians(), by.to_radians());
        let middle = (self.at.0 - wide * from.cos(), self.at.1 - tall * from.sin());
        let count = (by.abs() / 0.2).ceil().max(1.0) as usize;
        for step in 1..=count {
            let angle = from + by * step as f64 / count as f64;
            self.to(middle.0 + wide * angle.cos(), middle.1 + tall * angle.sin());
        }
    }

    fn all(&mut self, points: &[(f64, f64)]) {
        for (index, (x, y)) in points.iter().enumerate() {
            if index == 0 { self.start(*x, *y) } else { self.to(*x, *y) }
        }
        self.path.close();
    }
}

/// The outline of a shape in this place, and whether it can be filled.
pub fn outline(about: Option<&Element>, area: Area) -> Option<(Path, bool)> {
    let [_, _, w, h] = area;
    let mut draw = Drawing { path: PathBuilder::new(), area, at: (0.0, 0.0) };
    if let Some(own) = about.and_then(|about| about.child("a:custGeom")) {
        let mut filled = false;
        for path in own.child("a:pathLst")?.all("a:path") {
            filled |= path.attr("fill") != Some("none");
            let (across, down) = (w / path.number("w").filter(|w| *w > 0.0).unwrap_or(w * 12_700.0), h / path.number("h").filter(|h| *h > 0.0).unwrap_or(h * 12_700.0));
            let points = |step: &Element| step.all("a:pt").map(|point| (point.number("x").unwrap_or(0.0) * across, point.number("y").unwrap_or(0.0) * down)).collect::<Vec<_>>();
            for step in path.elements() {
                let at = points(step);
                match (step.name.as_str(), at.as_slice()) {
                    ("a:moveTo", [to]) => draw.start(to.0, to.1),
                    ("a:lnTo", [to]) => draw.to(to.0, to.1),
                    ("a:cubicBezTo", [a, b, to]) => draw.bend(*a, *b, *to),
                    ("a:quadBezTo", [a, to]) => {
                        let from = draw.at;
                        draw.bend((from.0 + (a.0 - from.0) * 2.0 / 3.0, from.1 + (a.1 - from.1) * 2.0 / 3.0), (to.0 + (a.0 - to.0) * 2.0 / 3.0, to.1 + (a.1 - to.1) * 2.0 / 3.0), *to);
                    }
                    ("a:arcTo", _) => {
                        let angle = |name: &str| step.number(name).unwrap_or(0.0);
                        draw.turn(angle("wR") * across, angle("hR") * down, angle("stAng") / 60_000.0, angle("swAng") / 60_000.0);
                    }
                    ("a:close", _) => draw.path.close(),
                    _ => {}
                }
            }
        }
        return draw.path.finish().map(|path| (path, filled));
    }
    let kind = about.and_then(|about| about.child("a:prstGeom"));
    let adjusted = |at: usize, usual: f64| kind.and_then(|kind| kind.child("a:avLst")).and_then(|list| list.elements().nth(at)).and_then(|guide| guide.attr("fmla")).and_then(|says| says.strip_prefix("val ")).and_then(|value| value.trim().parse::<f64>().ok()).unwrap_or(usual) / 100_000.0;
    let short = w.min(h);
    match kind.and_then(|kind| kind.attr("prst")).unwrap_or("rect") {
        "line" | "straightConnector1" | "bentConnector3" | "curvedConnector3" => {
            draw.start(0.0, 0.0);
            draw.to(w, h);
            return draw.path.finish().map(|path| (path, false));
        }
        "ellipse" | "flowChartConnector" => {
            let (a, b) = (w / 2.0, h / 2.0);
            draw.start(0.0, b);
            draw.bend((0.0, b - b * ROUND), (a - a * ROUND, 0.0), (a, 0.0));
            draw.bend((a + a * ROUND, 0.0), (w, b - b * ROUND), (w, b));
            draw.bend((w, b + b * ROUND), (a + a * ROUND, h), (a, h));
            draw.bend((a - a * ROUND, h), (0.0, b + b * ROUND), (0.0, b));
            draw.path.close();
        }
        kind @ ("roundRect" | "flowChartAlternateProcess" | "wedgeRoundRectCallout" | "round2SameRect" | "flowChartTerminator") => {
            let r = short * if kind == "flowChartTerminator" { 0.5 } else { adjusted(0, 16_667.0).clamp(0.0, 0.5) };
            let below = if kind == "round2SameRect" { 0.0 } else { r };
            let k = r * (1.0 - ROUND);
            let low = below * (1.0 - ROUND);
            draw.start(r, 0.0);
            draw.to(w - r, 0.0);
            draw.bend((w - k, 0.0), (w, k), (w, r));
            draw.to(w, h - below);
            draw.bend((w, h - low), (w - low, h), (w - below, h));
            draw.to(below, h);
            draw.bend((low, h), (0.0, h - low), (0.0, h - below));
            draw.to(0.0, r);
            draw.bend((0.0, k), (k, 0.0), (r, 0.0));
            draw.path.close();
        }
        "triangle" | "flowChartExtract" => draw.all(&[(w * adjusted(0, 50_000.0), 0.0), (w, h), (0.0, h)]),
        "rtTriangle" => draw.all(&[(0.0, 0.0), (w, h), (0.0, h)]),
        "diamond" | "flowChartDecision" => draw.all(&[(w / 2.0, 0.0), (w, h / 2.0), (w / 2.0, h), (0.0, h / 2.0)]),
        "parallelogram" | "flowChartInputOutput" => {
            let by = (short * adjusted(0, 25_000.0)).min(w);
            draw.all(&[(by, 0.0), (w, 0.0), (w - by, h), (0.0, h)]);
        }
        "trapezoid" => {
            let by = (short * adjusted(0, 25_000.0)).min(w / 2.0);
            draw.all(&[(by, 0.0), (w - by, 0.0), (w, h), (0.0, h)]);
        }
        kind @ ("rightArrow" | "leftArrow") => {
            let (thick, head) = (h * (1.0 - adjusted(0, 50_000.0).clamp(0.0, 1.0)) / 2.0, (short * adjusted(1, 50_000.0)).min(w));
            let mut points = vec![(0.0, thick), (w - head, thick), (w - head, 0.0), (w, h / 2.0), (w - head, h), (w - head, h - thick), (0.0, h - thick)];
            if kind == "leftArrow" {
                points.iter_mut().for_each(|point| point.0 = w - point.0);
            }
            draw.all(&points);
        }
        kind @ ("downArrow" | "upArrow") => {
            let (thick, head) = (w * (1.0 - adjusted(0, 50_000.0).clamp(0.0, 1.0)) / 2.0, (short * adjusted(1, 50_000.0)).min(h));
            let mut points = vec![(thick, 0.0), (thick, h - head), (0.0, h - head), (w / 2.0, h), (w, h - head), (w - thick, h - head), (w - thick, 0.0)];
            if kind == "upArrow" {
                points.iter_mut().for_each(|point| point.1 = h - point.1);
            }
            draw.all(&points);
        }
        "chevron" => {
            let by = (short * adjusted(0, 50_000.0)).min(w);
            draw.all(&[(0.0, 0.0), (w - by, 0.0), (w, h / 2.0), (w - by, h), (0.0, h), (by, h / 2.0)]);
        }
        "homePlate" => {
            let by = (short * adjusted(0, 50_000.0)).min(w);
            draw.all(&[(0.0, 0.0), (w - by, 0.0), (w, h / 2.0), (w - by, h), (0.0, h)]);
        }
        "hexagon" => {
            let by = (short * adjusted(0, 25_000.0)).min(w / 2.0);
            draw.all(&[(by, 0.0), (w - by, 0.0), (w, h / 2.0), (w - by, h), (by, h), (0.0, h / 2.0)]);
        }
        kind @ ("pentagon" | "star5" | "star4" | "star6" | "star8" | "octagon") => {
            let (count, inner) = match kind {
                "pentagon" => (5, None),
                "octagon" => (8, None),
                "star4" => (4, Some(0.38)),
                "star6" => (6, Some(0.58)),
                "star8" => (8, Some(0.75)),
                _ => (5, Some(0.382)),
            };
            let steps = if inner.is_some() { count * 2 } else { count };
            let start = if kind == "octagon" { std::f64::consts::PI / 8.0 } else { 0.0 };
            let points: Vec<(f64, f64)> = (0..steps)
                .map(|step| {
                    let far = if step % 2 == 1 { inner.unwrap_or(1.0) } else { 1.0 };
                    let angle = start + std::f64::consts::TAU * step as f64 / steps as f64 - std::f64::consts::FRAC_PI_2;
                    (angle.cos() * far, angle.sin() * far)
                })
                .collect();
            // As large as the place that it has.
            let edge = |pick: fn(&(f64, f64)) -> f64| (points.iter().map(pick).fold(f64::MAX, f64::min), points.iter().map(pick).fold(f64::MIN, f64::max));
            let ((left, right), (top, bottom)) = (edge(|point| point.0), edge(|point| point.1));
            let points: Vec<(f64, f64)> = points.iter().map(|(x, y)| ((x - left) / (right - left) * w, (y - top) / (bottom - top) * h)).collect();
            draw.all(&points);
        }
        "plus" | "mathPlus" => {
            let by = short * adjusted(0, 25_000.0);
            draw.all(&[(by, 0.0), (w - by, 0.0), (w - by, by), (w, by), (w, h - by), (w - by, h - by), (w - by, h), (by, h), (by, h - by), (0.0, h - by), (0.0, by), (by, by)]);
        }
        _ => draw.all(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]),
    }
    draw.path.finish().map(|path| (path, true))
}

/// How much of each side of a shape has no words: left, top, right and bottom.
pub fn words(about: Option<&Element>, (w, h): (f64, f64)) -> [f64; 4] {
    let round = 0.146_447;
    let parts = match about.and_then(|about| about.child("a:prstGeom")).and_then(|kind| kind.attr("prst")).unwrap_or("rect") {
        "ellipse" | "flowChartConnector" | "octagon" => [round; 4],
        "diamond" | "flowChartDecision" => [0.25; 4],
        "triangle" | "flowChartExtract" => [0.25, 0.5, 0.25, 0.0],
        "rtTriangle" => [0.08, 0.55, 0.4, 0.05],
        "star5" => [0.31, 0.38, 0.31, 0.24],
        "star4" | "star6" => [0.28; 4],
        "star8" | "pentagon" => [0.17; 4],
        "hexagon" | "parallelogram" | "trapezoid" | "flowChartInputOutput" => [0.12, 0.08, 0.12, 0.08],
        "rightArrow" => [0.0, 0.25, 0.15, 0.25],
        "leftArrow" => [0.15, 0.25, 0.0, 0.25],
        "downArrow" => [0.25, 0.0, 0.25, 0.15],
        "upArrow" => [0.25, 0.15, 0.25, 0.0],
        "chevron" => [0.25, 0.0, 0.25, 0.0],
        "homePlate" => [0.0, 0.0, 0.15, 0.0],
        _ => [0.0; 4],
    };
    [parts[0] * w, parts[1] * h, parts[2] * w, parts[3] * h]
}
