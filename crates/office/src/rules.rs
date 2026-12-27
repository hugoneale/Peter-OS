//! Boxes that change how they look because of what is in them.

use crate::{
    book::{Book, Touch},
    canvas::Colour,
    colours::mixed,
    formula::{self, Node, Value, read_area},
    sums::{Known, Sums},
    xml::Element,
};
use std::cmp::Ordering;

enum Kind {
    /// The rule holds when this is so, seen from the first box.
    When(String),
    /// Compared with one or two others.
    Is(String, Vec<String>),
    Twice(bool),
    /// The first or the last so many.
    Top { count: f64, last: bool, percent: bool },
    Average { above: bool },
    /// Colours from the least to the most.
    Scale(Vec<(String, f64, Colour)>),
}

struct Rule {
    areas: Vec<[u32; 4]>,
    kind: Kind,
    touch: Touch,
    order: f64,
    stops: bool,
}

#[derive(Default)]
pub struct Rules(Vec<Rule>);

impl Rules {
    pub fn read(root: &Element, book: &Book) -> Self {
        let mut all = Vec::new();
        for group in root.all("conditionalFormatting") {
            let areas: Vec<[u32; 4]> = group.attr("sqref").unwrap_or_default().split_whitespace().filter_map(read_area).collect();
            if areas.is_empty() {
                continue;
            }
            for rule in group.all("cfRule") {
                let says: Vec<String> = rule.all("formula").map(Element::text).collect();
                let on = |name: &str| rule.attr(name) == Some("1");
                let kind = match rule.attr("type") {
                    Some("cellIs") => Kind::Is(rule.attr("operator").unwrap_or("equal").into(), says),
                    Some("duplicateValues") => Kind::Twice(true),
                    Some("uniqueValues") => Kind::Twice(false),
                    Some("top10") => Kind::Top { count: rule.number("rank").unwrap_or(10.0), last: on("bottom"), percent: on("percent") },
                    Some("aboveAverage") => Kind::Average { above: rule.attr("aboveAverage") != Some("0") },
                    Some("colorScale") => {
                        let Some(scale) = rule.child("colorScale") else { continue };
                        let steps = scale.all("cfvo").zip(scale.all("color")).filter_map(|(step, colour)| Some((step.attr("type").unwrap_or("num").to_owned(), step.number("val").unwrap_or(0.0), book.theme.of_sheet(colour)?))).collect();
                        Kind::Scale(steps)
                    }
                    Some("dataBar" | "iconSet") | None => continue,
                    _ => match says.into_iter().next() {
                        Some(says) => Kind::When(says),
                        None => continue,
                    },
                };
                let touch = rule.number("dxfId").and_then(|at| book.styles.touches.get(at as usize)).cloned().unwrap_or_default();
                all.push(Rule { areas: areas.clone(), kind, touch, order: rule.number("priority").unwrap_or(1e9), stops: on("stopIfTrue") });
            }
        }
        all.sort_by(|a, b| a.order.total_cmp(&b.order));
        Self(all)
    }

    /// What the rules change about one box.
    pub fn touch(&self, book: &Book, sheet: usize, row: u32, column: u32) -> Touch {
        let mut touch = Touch::default();
        for rule in &self.0 {
            if !rule.areas.iter().any(|[top, left, bottom, right]| (*top..=*bottom).contains(&row) && (*left..=*right).contains(&column)) {
                continue;
            }
            let value = book.value(sheet, row, column);
            if let Kind::Scale(steps) = &rule.kind {
                touch.fill = touch.fill.or_else(|| rule.scaled(book, sheet, &value, steps));
                continue;
            }
            if rule.holds(book, sheet, row, column, &value) == Some(true) {
                touch.colour = touch.colour.or(rule.touch.colour);
                touch.bold = touch.bold.or(rule.touch.bold);
                touch.fill = touch.fill.or(rule.touch.fill);
                if rule.stops {
                    break;
                }
            }
        }
        touch
    }
}

impl Rule {
    fn numbers(&self, book: &Book, sheet: usize) -> Vec<f64> {
        let (rows, columns) = book.used(sheet);
        let mut all = Vec::new();
        for [top, left, bottom, right] in &self.areas {
            for row in *top..(*bottom + 1).min(rows) {
                for column in *left..(*right + 1).min(columns) {
                    if let Value::Number(number) = book.value(sheet, row, column) {
                        all.push(number);
                    }
                }
            }
        }
        all
    }

    fn holds(&self, book: &Book, sheet: usize, row: u32, column: u32, value: &Value) -> Option<bool> {
        let [top, left, ..] = self.areas[0];
        let answer = |says: &str| {
            let node: Node = formula::read(&formula::copied(says, i64::from(row) - i64::from(top), i64::from(column) - i64::from(left)))?;
            Sums { known: book, here: (sheet, row, column), many: true }.answer(&node).ok()
        };
        Some(match &self.kind {
            Kind::When(says) => match answer(says)? {
                Value::Is(is) => is,
                Value::Number(number) => number != 0.0,
                _ => false,
            },
            Kind::Is(how, says) => {
                if matches!(value, Value::Error(_)) {
                    return None;
                }
                let first = value.order(&answer(says.first()?)?);
                let between = |says: &[String]| Some(first != Ordering::Less && value.order(&answer(says.get(1)?)?) != Ordering::Greater);
                match how.as_str() {
                    "equal" => first == Ordering::Equal,
                    "notEqual" => first != Ordering::Equal,
                    "lessThan" => first == Ordering::Less && *value != Value::Empty,
                    "lessThanOrEqual" => first != Ordering::Greater && *value != Value::Empty,
                    "greaterThan" => first == Ordering::Greater,
                    "greaterThanOrEqual" => first != Ordering::Less,
                    "between" => between(says)?,
                    "notBetween" => !between(says)?,
                    _ => return None,
                }
            }
            Kind::Twice(twice) => {
                if *value == Value::Empty {
                    return None;
                }
                let (rows, columns) = book.used(sheet);
                let count: usize = self.areas.iter().map(|[top, left, bottom, right]| (*top..(*bottom + 1).min(rows)).flat_map(|row| (*left..(*right + 1).min(columns)).map(move |column| (row, column))).filter(|(row, column)| book.value(sheet, *row, *column).order(value) == Ordering::Equal).count()).sum();
                (count > 1) == *twice
            }
            Kind::Top { count, last, percent } => {
                let Value::Number(number) = value else { return None };
                let mut all = self.numbers(book, sheet);
                all.sort_by(|a, b| if *last { a.total_cmp(b) } else { b.total_cmp(a) });
                let count = if *percent { (all.len() as f64 * count / 100.0).floor().max(1.0) } else { *count };
                let edge = *all.get((count as usize).min(all.len()).checked_sub(1)?)?;
                if *last { *number <= edge } else { *number >= edge }
            }
            Kind::Average { above } => {
                let Value::Number(number) = value else { return None };
                let all = self.numbers(book, sheet);
                let middle = all.iter().sum::<f64>() / all.len().max(1) as f64;
                if *above { *number > middle } else { *number < middle }
            }
            Kind::Scale(_) => false,
        })
    }

    fn scaled(&self, book: &Book, sheet: usize, value: &Value, steps: &[(String, f64, Colour)]) -> Option<Colour> {
        let Value::Number(number) = value else { return None };
        let mut all = self.numbers(book, sheet);
        all.sort_by(f64::total_cmp);
        let (least, most) = (*all.first()?, *all.last()?);
        let places: Vec<(f64, Colour)> = steps
            .iter()
            .map(|(kind, by, colour)| {
                let at = match kind.as_str() {
                    "min" => least,
                    "max" => most,
                    "percent" => least + (most - least) * by / 100.0,
                    "percentile" => all[((all.len() - 1) as f64 * by / 100.0).round() as usize % all.len()],
                    _ => *by,
                };
                (at, *colour)
            })
            .collect();
        let after = places.iter().position(|(at, _)| at >= number).unwrap_or(places.len());
        match (after.checked_sub(1).and_then(|before| places.get(before)), places.get(after)) {
            (Some((from, a)), Some((to, b))) => Some(mixed(*a, *b, (number - from) / (to - from))),
            (one, other) => one.or(other).map(|(_, colour)| *colour),
        }
    }
}
