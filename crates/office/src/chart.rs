//! Draws the usual kinds of chart. What a file says about one that can't be
//! drawn is still kept.

use crate::{
    canvas::{Area, BLACK, Canvas, Colour, WHITE},
    colours::{Theme, mixed},
    numbers,
    text::{self, Look},
    xml::Element,
};
use tiny_skia::PathBuilder;

/// A number with the words for it, or only words.
pub type Point = (String, Option<f64>);

struct Series {
    name: String,
    values: Vec<Option<f64>>,
    across: Vec<Option<f64>>,
    colour: Colour,
    /// The parts of a pie have their own.
    parts: Vec<Option<Colour>>,
}

struct Group {
    kind: Kind,
    series: Vec<Series>,
    stacked: bool,
    /// Every stack is as tall as the others.
    whole: bool,
    gap: f64,
    hole: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Columns,
    Bars,
    Lines,
    Areas,
    Pie,
    Dots { joined: bool },
}

const GREY: Colour = [217, 217, 217];

/// The points of a series, from the sheet if that is here, and else as the
/// file has them.
fn points(source: Option<&Element>, live: &dyn Fn(&str) -> Option<Vec<Point>>) -> Vec<Point> {
    let Some(source) = source else { return Vec::new() };
    if let Some(found) = source.find("c:f").and_then(|says| live(&says.text())) {
        return found;
    }
    let Some(kept) = ["c:numCache", "c:strCache", "c:numLit", "c:strLit", "c:lvl"].iter().find_map(|name| source.find(name)) else {
        return source.find("c:v").map(|value| vec![(value.text(), value.text().parse().ok())]).unwrap_or_default();
    };
    let format = kept.child("c:formatCode").map(Element::text);
    let count = kept.child("c:ptCount").and_then(|count| count.number("val")).unwrap_or(0.0).clamp(0.0, 20_000.0) as usize;
    let mut all = vec![(String::new(), None); count];
    for point in kept.all("c:pt") {
        let (Some(at), Some(value)) = (point.number("idx"), point.child("c:v")) else { continue };
        let said = value.text();
        let number = said.trim().parse::<f64>().ok().filter(|_| kept.name.starts_with("c:num"));
        let words = number.map_or(said, |number| numbers::written(number, format.as_deref().unwrap_or("General"), false).0);
        if let Some(slot) = all.get_mut(at as usize) {
            *slot = (words, number);
        }
    }
    all
}

fn fill(element: Option<&Element>, theme: &Theme) -> Option<Colour> {
    let about = element?.child("c:spPr")?;
    let solid = about.child("a:solidFill").or_else(|| about.child("a:ln")?.child("a:solidFill"))?;
    theme.inside(solid, None).map(|(colour, _)| colour)
}

/// Steps that are easy to read, such as 20, 50 or 100.
fn steps(least: f64, most: f64, room: f64) -> f64 {
    let rough = ((most - least) / room.clamp(2.0, 10.0)).max(1e-9);
    let ten = 10_f64.powf(rough.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|by| by * ten).find(|step| *step >= rough * 0.999).unwrap_or(ten * 10.0)
}

fn short(text: &str, look: &Look, room: f64) -> String {
    if text::measure(text, look) <= room {
        return text.into();
    }
    let mut cut: String = text.into();
    while !cut.is_empty() && text::measure(&cut, look) + look.size > room {
        cut.pop();
    }
    format!("{}…", cut.trim_end())
}

/// Draws a chart in this place. `live` gives the numbers of a sheet by where
/// they are.
pub fn draw(canvas: &mut dyn Canvas, area: Area, root: &Element, theme: &Theme, live: &dyn Fn(&str) -> Option<Vec<Point>>) {
    let [x, y, w, h] = area;
    let Some(chart) = root.child("c:chart") else { return text::missing(canvas, area, "A chart") };
    let Some(plot) = chart.child("c:plotArea") else { return text::missing(canvas, area, "A chart") };
    let mut names: Vec<String> = Vec::new();
    let mut groups = Vec::new();
    let mut counted = 0;
    let mut format = "General".to_owned();
    for one in plot.elements() {
        let said = |name: &str| one.child(name).and_then(|child| child.attr("val"));
        let kind = match one.name.as_str() {
            "c:barChart" | "c:bar3DChart" => if said("c:barDir") == Some("bar") { Kind::Bars } else { Kind::Columns },
            "c:lineChart" | "c:line3DChart" | "c:stockChart" | "c:radarChart" => Kind::Lines,
            "c:areaChart" | "c:area3DChart" => Kind::Areas,
            "c:pieChart" | "c:pie3DChart" | "c:doughnutChart" | "c:ofPieChart" => Kind::Pie,
            "c:scatterChart" | "c:bubbleChart" => Kind::Dots { joined: said("c:scatterStyle").is_some_and(|style| style.contains("ine") || style.contains("mooth")) },
            _ => continue,
        };
        let mut series = Vec::new();
        for own in one.all("c:ser") {
            let values = points(own.child("c:val").or_else(|| own.child("c:yVal")), live);
            let along = points(own.child("c:cat").or_else(|| own.child("c:xVal")), live);
            if names.is_empty() && !matches!(kind, Kind::Dots { .. }) {
                names = along.iter().map(|(words, _)| words.clone()).collect();
            }
            if format == "General"
                && let Some(code) = own.find("c:formatCode")
            {
                format = code.text();
            }
            let accent = |at: usize| {
                let colour = theme.named(&format!("accent{}", at % 6 + 1)).unwrap_or(BLACK);
                if at / 6 % 2 == 1 { mixed(colour, BLACK, 0.35) } else { colour }
            };
            let parts = (0..values.len())
                .map(|at| {
                    let said = own.all("c:dPt").find(|point| point.child("c:idx").and_then(|idx| idx.number("val")) == Some(at as f64));
                    fill(said, theme).or((kind == Kind::Pie).then(|| accent(at)))
                })
                .collect();
            series.push(Series {
                name: points(own.child("c:tx"), live).into_iter().next().map(|(words, _)| words).unwrap_or_default(),
                across: along.iter().enumerate().map(|(at, (_, number))| number.or(Some(at as f64 + 1.0))).collect(),
                values: values.into_iter().map(|(_, number)| number).collect(),
                colour: fill(Some(own), theme).unwrap_or_else(|| accent(counted)),
                parts,
            });
            counted += 1;
        }
        let grouping = said("c:grouping").unwrap_or_default();
        groups.push(Group {
            kind,
            series,
            stacked: grouping.contains("tacked"),
            whole: grouping == "percentStacked",
            gap: said("c:gapWidth").and_then(|gap| gap.parse().ok()).unwrap_or(150.0) / 100.0,
            hole: if one.name == "c:doughnutChart" { said("c:holeSize").and_then(|size| size.parse().ok()).unwrap_or(50.0) / 100.0 } else { 0.0 },
        });
    }
    let most = groups.iter().flat_map(|group| &group.series).map(|series| series.values.len()).max().unwrap_or(0);
    if most == 0 {
        return text::missing(canvas, area, "A chart");
    }
    canvas.rect(area, fill(Some(root), theme).unwrap_or(WHITE));
    for (from, to) in [((x, y), (x + w, y)), ((x, y + h), (x + w, y + h)), ((x, y), (x, y + h)), ((x + w, y), (x + w, y + h))] {
        canvas.line(from, to, 0.6, GREY, None);
    }
    let said = root.child("c:txPr").and_then(|says| says.find("a:defRPr")).and_then(|says| says.number("sz")).map(|size| (size / 100.0).clamp(6.0, w / 20.0));
    let size = said.unwrap_or((w / 34.0).clamp(6.0, 18.0));
    let look = Look { size, colour: [70, 70, 70], ..Look::default() };
    let (mut top, mut bottom) = (y + size * 0.6, y + h - size * 0.6);
    let (left, mut right) = (x + size * 0.8, x + w - size * 0.8);
    // Its title.
    let hidden = chart.child("c:autoTitleDeleted").is_some_and(|gone| gone.attr("val") == Some("1"));
    let title = chart.child("c:title").map(|title| title.find("c:rich").map_or_else(|| points(title.child("c:tx"), live).into_iter().next().map(|(words, _)| words), |rich| Some(rich.text())));
    let title = match title {
        Some(Some(title)) if !title.is_empty() => Some(title),
        Some(_) if !hidden && counted == 1 => groups.iter().flat_map(|group| &group.series).next().map(|series| series.name.clone()),
        _ => None,
    };
    if let Some(title) = title.filter(|title| !title.is_empty()) {
        let look = Look { size: size * 1.35, bold: true, colour: [50, 50, 50], ..look.clone() };
        let title = short(&title, &look, w - size * 2.0);
        text::write(canvas, &title, &look, x + (w - text::measure(&title, &look)) / 2.0, top + look.size);
        top += look.size * 1.7;
    }
    // What each colour is.
    let is_pie = groups.iter().any(|group| group.kind == Kind::Pie);
    if let Some(legend) = chart.child("c:legend") {
        let keys: Vec<(String, Colour)> = if is_pie {
            groups[0].series.iter().take(1).flat_map(|series| series.parts.iter().enumerate()).map(|(at, colour)| (names.get(at).cloned().unwrap_or_else(|| (at + 1).to_string()), colour.unwrap_or(BLACK))).collect()
        } else {
            groups.iter().flat_map(|group| &group.series).enumerate().map(|(at, series)| (if series.name.is_empty() { format!("Series {}", at + 1) } else { series.name.clone() }, series.colour)).collect()
        };
        let key = |canvas: &mut dyn Canvas, x: f64, base: f64, (name, colour): &(String, Colour), room: f64| {
            canvas.rect([x, base - size * 0.7, size * 0.75, size * 0.75], *colour);
            text::write(canvas, &short(name, &look, room - size * 1.2), &look, x + size * 1.1, base);
        };
        match legend.child("c:legendPos").and_then(|place| place.attr("val")) {
            Some(place @ ("b" | "t")) => {
                let widths: Vec<f64> = keys.iter().map(|(name, _)| (text::measure(name, &look) + size * 2.2).min(w * 0.4)).collect();
                let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
                let mut wide = 0.0;
                for (at, own) in widths.iter().enumerate() {
                    if wide + own > right - left && wide > 0.0 {
                        rows.push(Vec::new());
                        wide = 0.0;
                    }
                    wide += own;
                    if let Some(row) = rows.last_mut() {
                        row.push(at);
                    }
                }
                rows.truncate(4);
                let tall = rows.len() as f64 * size * 1.5;
                let from = if place == "b" { bottom - tall } else { top };
                for (at, row) in rows.iter().enumerate() {
                    let mut at_x = x + (w - row.iter().map(|at| widths[*at]).sum::<f64>()) / 2.0;
                    for index in row {
                        key(canvas, at_x, from + (at as f64 + 0.9) * size * 1.5, &keys[*index], widths[*index]);
                        at_x += widths[*index];
                    }
                }
                if place == "b" { bottom -= tall + size * 0.4 } else { top += tall + size * 0.4 }
            }
            _ => {
                let wide = keys.iter().map(|(name, _)| text::measure(name, &look)).fold(0.0, f64::max).min(w * 0.3) + size * 1.4;
                let room = ((bottom - top) / (size * 1.5)) as usize;
                let from = top + ((bottom - top) - keys.len().min(room) as f64 * size * 1.5) / 2.0;
                for (at, own) in keys.iter().take(room).enumerate() {
                    key(canvas, right - wide, from + (at as f64 + 0.8) * size * 1.5, own, wide);
                }
                right -= wide + size;
            }
        }
    }
    if right - left < 20.0 || bottom - top < 20.0 {
        return;
    }
    if is_pie {
        return pie(canvas, [left, top, right - left, bottom - top], &groups[0], &look);
    }
    axes(canvas, [left, top, right, bottom], &groups, &names, most, &format, &look, plot);
}

fn pie(canvas: &mut dyn Canvas, [x, y, w, h]: Area, group: &Group, look: &Look) {
    let Some(series) = group.series.first() else { return };
    let total: f64 = series.values.iter().flatten().map(|value| value.abs()).sum();
    if total <= 0.0 {
        return;
    }
    let round = w.min(h) / 2.0 * 0.94;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let mut from = -std::f64::consts::FRAC_PI_2;
    for (value, colour) in series.values.iter().zip(&series.parts) {
        let part = value.unwrap_or(0.0).abs() / total;
        if part <= 0.0 {
            continue;
        }
        let to = from + part * std::f64::consts::TAU;
        let at = |turn: f64, far: f64| ((cx + turn.cos() * far) as f32, (cy + turn.sin() * far) as f32);
        let count = (part * 120.0).ceil().max(2.0) as usize;
        let mut path = PathBuilder::new();
        let inner = round * group.hole;
        let (start_x, start_y) = at(from, inner);
        path.move_to(start_x, start_y);
        for step in 0..=count {
            let (x, y) = at(from + (to - from) * step as f64 / count as f64, round);
            path.line_to(x, y);
        }
        if inner > 0.0 {
            for step in (0..=count).rev() {
                let (x, y) = at(from + (to - from) * step as f64 / count as f64, inner);
                path.line_to(x, y);
            }
        }
        path.close();
        if let Some(path) = path.finish() {
            canvas.shape(&path, Some(colour.unwrap_or(BLACK)), Some((WHITE, 1.0, false)));
        }
        if part > 0.05 {
            let said = format!("{:.0}%", part * 100.0);
            let look = Look { colour: WHITE, bold: true, ..look.clone() };
            let (lx, ly) = at(from + (to - from) / 2.0, (round + inner) * if inner > 0.0 { 0.5 } else { 0.62 });
            text::write(canvas, &said, &look, f64::from(lx) - text::measure(&said, &look) / 2.0, f64::from(ly) + look.size * 0.35);
        }
        from = to;
    }
}

#[allow(clippy::too_many_arguments)]
fn axes(canvas: &mut dyn Canvas, [mut left, top, mut right, mut bottom]: [f64; 4], groups: &[Group], names: &[String], most: usize, format: &str, look: &Look, plot: &Element) {
    let size = look.size;
    let whole = groups.iter().any(|group| group.whole);
    let on_side = groups.iter().any(|group| group.kind == Kind::Bars);
    // From the least to the most that has to be shown.
    let (mut low, mut high) = (0.0_f64, 0.0_f64);
    let dots = groups.iter().all(|group| matches!(group.kind, Kind::Dots { .. }));
    for group in groups {
        for at in 0..most {
            let values = group.series.iter().filter_map(|series| series.values.get(at).copied().flatten());
            if group.stacked {
                let (up, down) = values.fold((0.0, 0.0), |(up, down), value| if value > 0.0 { (up + value, down) } else { (up, down + value) });
                (low, high) = (low.min(down), high.max(up));
            } else {
                (low, high) = values.fold((low, high), |(low, high), value| (low.min(value), high.max(value)));
            }
        }
    }
    if whole {
        (low, high) = (if low < 0.0 { -100.0 } else { 0.0 }, 100.0);
    }
    let axis = plot.child("c:valAx");
    let limit = |name: &str| axis.and_then(|axis| axis.at(&format!("c:scaling/{name}"))).and_then(|limit| limit.number("val"));
    if high - low < 1e-12 {
        high = low + 1.0;
    }
    let step = steps(low, high, if on_side { (right - left) / (size * 5.0) } else { (bottom - top) / (size * 2.4) });
    let (low, high) = (limit("c:min").unwrap_or((low / step + 1e-9).floor() * step), limit("c:max").unwrap_or_else(|| ((high * if whole { 1.0 } else { 1.02 }) / step - 1e-9).ceil() * step));
    let high = if high <= low { low + step } else { high };
    let ticks: Vec<f64> = (0..=((high - low) / step + 1e-6).min(50.0) as usize).map(|at| low + at as f64 * step).collect();
    let said = |value: f64| if whole { format!("{value:.0}%") } else { numbers::written((value / step).round() * step, format, false).0 };
    let wide_ticks = ticks.iter().map(|tick| text::measure(&said(*tick), look)).fold(0.0, f64::max);
    let name = |at: usize| names.get(at).cloned().unwrap_or_else(|| (at + 1).to_string());
    bottom -= size * 1.6;
    if on_side {
        left += (0..most).map(|at| text::measure(&name(at), look)).fold(0.0, f64::max).min((right - left) * 0.35) + size * 0.6;
        right -= size;
    } else {
        left += wide_ticks + size * 0.6;
    }
    let (wide, tall) = (right - left, bottom - top);
    if wide < 10.0 || tall < 10.0 {
        return;
    }
    let place = |value: f64| {
        let part = (value.clamp(low, high) - low) / (high - low);
        if on_side { left + part * wide } else { bottom - part * tall }
    };
    for tick in &ticks {
        let at = place(*tick);
        let words = said(*tick);
        if on_side {
            canvas.line((at, top), (at, bottom), 0.6, GREY, None);
            text::write(canvas, &words, look, at - text::measure(&words, look) / 2.0, bottom + size * 1.2);
        } else {
            canvas.line((left, at), (right, at), 0.6, GREY, None);
            text::write(canvas, &words, look, left - size * 0.4 - text::measure(&words, look), at + size * 0.35);
        }
    }
    if dots {
        return scatter(canvas, [left, top, right, bottom], groups, look, &place);
    }
    // The names along the bottom, or down the side.
    let slot = if on_side { tall } else { wide } / most as f64;
    let every = if on_side { (size * 1.3 / slot).ceil() } else { (((0..most).map(|at| text::measure(&name(at), look)).fold(0.0, f64::max).min(size * 7.0) + size * 0.4) / slot).ceil() }.max(1.0) as usize;
    for at in (0..most).step_by(every) {
        if on_side {
            let words = short(&name(at), look, left - size * 0.4);
            text::write(canvas, &words, look, left - size * 0.4 - text::measure(&words, look), bottom - (at as f64 + 0.5) * slot + size * 0.35);
        } else {
            let words = short(&name(at), look, slot * every as f64);
            text::write(canvas, &words, look, left + (at as f64 + 0.5) * slot - text::measure(&words, look) / 2.0, bottom + size * 1.2);
        }
    }
    let zero = place(0.0);
    for group in groups {
        let count = group.series.len().max(1);
        let mut below: Vec<[f64; 2]> = vec![[0.0; 2]; most];
        let totals: Vec<f64> = (0..most).map(|at| group.series.iter().filter_map(|series| series.values.get(at).copied().flatten()).map(f64::abs).sum()).collect();
        for (order, series) in group.series.iter().enumerate() {
            let mut line: Vec<Option<(f64, f64)>> = Vec::new();
            let mut floor: Vec<f64> = Vec::new();
            for at in 0..most {
                let value = series.values.get(at).copied().flatten();
                let Some(value) = value else {
                    line.push(None);
                    floor.push(zero);
                    continue;
                };
                let value = if group.whole { value / totals[at].max(1e-12) * 100.0 } else { value };
                let from = if group.stacked {
                    let own = &mut below[at][usize::from(value < 0.0)];
                    let before = *own;
                    *own += value;
                    before
                } else {
                    0.0
                };
                let (a, b) = (place(from), place(from + value));
                if matches!(group.kind, Kind::Columns | Kind::Bars) {
                    let across = if group.stacked { 1 } else { count };
                    let thick = slot / (across as f64 + group.gap);
                    let start = at as f64 * slot + (slot - thick * across as f64) / 2.0 + if group.stacked { 0.0 } else { order as f64 * thick };
                    let colour = series.parts.get(at).copied().flatten().unwrap_or(series.colour);
                    let (from, long) = (a.min(b), (a - b).abs());
                    canvas.rect(if on_side { [from, bottom - start - thick, long, thick] } else { [left + start, from, thick, long] }, colour);
                } else {
                    line.push(Some((left + (at as f64 + 0.5) * slot, b)));
                    floor.push(a);
                }
            }
            if group.kind == Kind::Areas {
                let mut path = PathBuilder::new();
                let all: Vec<(f64, f64, f64)> = line.iter().zip(&floor).filter_map(|(point, floor)| point.map(|(x, y)| (x, y, *floor))).collect();
                if let Some((x, _, floor)) = all.first() {
                    path.move_to(*x as f32, *floor as f32);
                    all.iter().for_each(|(x, y, _)| path.line_to(*x as f32, *y as f32));
                    all.iter().rev().for_each(|(x, _, floor)| path.line_to(*x as f32, *floor as f32));
                    path.close();
                }
                if let Some(path) = path.finish() {
                    canvas.shape(&path, Some(series.colour), None);
                }
            } else if group.kind == Kind::Lines {
                joined(canvas, &line, series.colour, size);
            }
        }
    }
    if on_side { canvas.line((zero, top), (zero, bottom), 1.0, [130, 130, 130], None) } else { canvas.line((left, zero), (right, zero), 1.0, [130, 130, 130], None) }
}

fn joined(canvas: &mut dyn Canvas, line: &[Option<(f64, f64)>], colour: Colour, size: f64) {
    for pair in line.windows(2) {
        if let [Some(from), Some(to)] = pair {
            canvas.line(*from, *to, size * 0.2, colour, None);
        }
    }
    dots(canvas, line, colour, size);
}

fn dots(canvas: &mut dyn Canvas, line: &[Option<(f64, f64)>], colour: Colour, size: f64) {
    if line.len() > 60 {
        return;
    }
    for (x, y) in line.iter().flatten() {
        if let Some(path) = PathBuilder::from_circle(*x as f32, *y as f32, (size * 0.28) as f32) {
            canvas.shape(&path, Some(colour), None);
        }
    }
}

fn scatter(canvas: &mut dyn Canvas, [left, _, right, bottom]: [f64; 4], groups: &[Group], look: &Look, place: &dyn Fn(f64) -> f64) {
    let all = groups.iter().flat_map(|group| &group.series).flat_map(|series| series.across.iter().flatten().copied());
    let (low, high) = all.fold((f64::MAX, f64::MIN), |(low, high), value| (low.min(value), high.max(value)));
    if low > high {
        return;
    }
    let low = if low > 0.0 && low < (high - low) * 0.6 { 0.0 } else { low };
    let step = steps(low, high.max(low + 1e-9), (right - left) / (look.size * 5.0));
    let (low, high) = ((low / step).floor() * step, (high / step).ceil() * step);
    let at = |value: f64| left + (value - low) / (high - low).max(1e-12) * (right - left);
    let mut tick = low;
    while tick <= high + step * 0.01 {
        let words = numbers::plain((tick / step).round() * step);
        text::write(canvas, &words, look, at(tick) - text::measure(&words, look) / 2.0, bottom + look.size * 1.2);
        tick += step;
    }
    canvas.line((left, bottom), (right, bottom), 1.0, [130, 130, 130], None);
    for group in groups {
        for series in &group.series {
            let line: Vec<Option<(f64, f64)>> = series.values.iter().zip(&series.across).map(|(y, x)| Some((at((*x)?), place((*y)?)))).collect();
            if group.kind == (Kind::Dots { joined: true }) {
                joined(canvas, &line, series.colour, look.size);
            } else {
                dots(canvas, &line, series.colour, look.size);
            }
        }
    }
}
