//! Works out the answers to sums.

use crate::{
    formula::{Boxes, MOST_COLUMNS, MOST_ROWS, Node, Sign, Value, Wrong, column_name, read, read_area, read_spot, sheet_name},
    numbers,
};
use chrono::{Datelike, Days, Local, Months, NaiveDate, Timelike};
use std::{cmp::Ordering, collections::HashMap, rc::Rc};

/// This sum has something in it that is not known here, so the answer that the
/// file came with is kept.
#[derive(Debug, PartialEq)]
pub struct Unknown;

/// Some boxes on one sheet: the first row and column, and the last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub sheet: usize,
    pub area: [u32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub across: usize,
    pub all: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    One(Value),
    Span(Span),
    Grid(Grid),
}

/// What a sum can ask for.
pub trait Known {
    fn value(&self, sheet: usize, row: u32, column: u32) -> Value;
    fn sheet(&self, name: &str) -> Option<usize>;
    /// How many rows and columns of a sheet have something in them.
    fn used(&self, sheet: usize) -> (u32, u32);
    fn name(&self, name: &str, sheet: usize) -> Option<Rc<Node>>;
    fn part(&self, table: &str, part: &str, here: (usize, u32, u32)) -> Option<Span>;
    fn from_1904(&self) -> bool;
    fn has_sum(&self, sheet: usize, row: u32, column: u32) -> bool;
}

pub struct Sums<'a> {
    pub known: &'a dyn Known,
    /// The sheet, the row and the column of the sum.
    pub here: (usize, u32, u32),
    /// Whether many answers at once are wanted.
    pub many: bool,
}

type Answer = Result<Got, Unknown>;

fn wrong(wrong: Wrong) -> Got {
    Got::One(Value::Error(wrong))
}

fn number(number: f64) -> Value {
    if number.is_finite() { Value::Number(number) } else { Value::Error(Wrong::Number) }
}

fn text(text: impl Into<Rc<str>>) -> Value {
    Value::Text(text.into())
}

impl Value {
    pub fn as_number(&self) -> Result<f64, Wrong> {
        match self {
            Self::Empty => Ok(0.0),
            Self::Number(number) => Ok(*number),
            Self::Is(is) => Ok(f64::from(u8::from(*is))),
            Self::Text(text) => numbers::meant(text).map(|(number, _)| number).or_else(|| text.trim().parse().ok().filter(|number: &f64| number.is_finite())).ok_or(Wrong::Value),
            Self::Error(wrong) => Err(*wrong),
        }
    }

    pub fn as_text(&self) -> Result<Rc<str>, Wrong> {
        Ok(match self {
            Self::Empty => "".into(),
            Self::Number(number) => numbers::plain(*number).into(),
            Self::Is(is) => if *is { "TRUE" } else { "FALSE" }.into(),
            Self::Text(text) => text.clone(),
            Self::Error(wrong) => return Err(*wrong),
        })
    }

    fn as_is(&self) -> Result<bool, Wrong> {
        match self {
            Self::Text(text) if text.eq_ignore_ascii_case("true") => Ok(true),
            Self::Text(text) if text.eq_ignore_ascii_case("false") => Ok(false),
            Self::Text(_) => Err(Wrong::Value),
            value => value.as_number().map(|number| number != 0.0),
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Empty | Self::Number(_) => 0,
            Self::Text(_) => 1,
            Self::Is(_) => 2,
            Self::Error(_) => 3,
        }
    }

    /// Numbers come before words, and words before yes and no.
    pub fn order(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Empty, Self::Text(text)) => "".cmp(text),
            (Self::Text(text), Self::Empty) => (**text).cmp(""),
            (Self::Empty, Self::Is(is)) => false.cmp(is),
            (Self::Is(is), Self::Empty) => is.cmp(&false),
            (Self::Text(a), Self::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
            (Self::Is(a), Self::Is(b)) => a.cmp(b),
            (a, b) if a.rank() == b.rank() => {
                let (a, b) = (a.as_number().unwrap_or(0.0), b.as_number().unwrap_or(0.0));
                // The small errors of computers are not a difference.
                if a != b && (a - b).abs() <= a.abs().max(b.abs()) * 4e-16 { Ordering::Equal } else { a.total_cmp(&b) }
            }
            (a, b) => a.rank().cmp(&b.rank()),
        }
    }
}

/// What COUNTIF and the like look for.
struct Wanted {
    sign: Sign,
    value: Value,
    pattern: Option<Vec<char>>,
}

impl Wanted {
    fn new(value: &Value) -> Self {
        let Value::Text(said) = value else { return Self { sign: Sign::Same, value: value.clone(), pattern: None } };
        let (sign, rest) = [("<>", Sign::Different), ("<=", Sign::LessOrSame), (">=", Sign::MoreOrSame), ("=", Sign::Same), ("<", Sign::Less), (">", Sign::More)]
            .into_iter()
            .find_map(|(start, sign)| Some((sign, said.strip_prefix(start)?)))
            .unwrap_or((Sign::Same, said));
        let value = match numbers::meant(rest) {
            Some((number, _)) => Value::Number(number),
            None if rest.eq_ignore_ascii_case("true") => Value::Is(true),
            None if rest.eq_ignore_ascii_case("false") => Value::Is(false),
            None if rest.is_empty() => Value::Empty,
            None => text(rest),
        };
        let pattern = (rest.contains(['*', '?', '~']) && matches!(value, Value::Text(_))).then(|| rest.to_lowercase().chars().collect());
        Self { sign, value, pattern }
    }

    fn fits(&self, value: &Value) -> bool {
        let same = match (&self.value, value) {
            (Value::Empty, value) => matches!(value, Value::Empty) || matches!(value, Value::Text(text) if text.is_empty()),
            (_, Value::Text(text)) if self.pattern.is_some() => self.pattern.as_ref().is_some_and(|pattern| like(pattern, &text.to_lowercase().chars().collect::<Vec<_>>())),
            (Value::Number(a), Value::Text(b)) => numbers::number(b) == Some(*a),
            (a, b) => !matches!(b, Value::Empty) && a.rank() == b.rank() && a.order(b) == Ordering::Equal,
        };
        match self.sign {
            Sign::Same => same,
            Sign::Different => !same,
            _ if matches!(value, Value::Empty) || value.rank() != self.value.rank() => false,
            Sign::Less => value.order(&self.value) == Ordering::Less,
            Sign::More => value.order(&self.value) == Ordering::Greater,
            Sign::LessOrSame => value.order(&self.value) != Ordering::Greater,
            _ => value.order(&self.value) != Ordering::Less,
        }
    }
}

/// `*` is any letters, `?` is one, and `~` makes the next one ordinary.
fn like(pattern: &[char], said: &[char]) -> bool {
    let (mut p, mut s) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while s < said.len() {
        let fits = match pattern.get(p) {
            Some('*') => {
                back = Some((p, s));
                p += 1;
                continue;
            }
            Some('?') => Some(1),
            Some('~') if pattern.get(p + 1).is_some_and(|c| *c == said[s]) => Some(2),
            Some(c) if *c == said[s] => Some(1),
            _ => None,
        };
        match (fits, back) {
            (Some(by), _) => {
                p += by;
                s += 1;
            }
            (None, Some((star, from))) => {
                p = star + 1;
                s = from + 1;
                back = Some((star, from + 1));
            }
            _ => return false,
        }
    }
    pattern[p.min(pattern.len())..].iter().all(|c| *c == '*')
}

fn round(number: f64, places: f64) -> f64 {
    let by = 10_f64.powf(places.clamp(-15.0, 15.0).trunc());
    let large = number * by;
    // A little more, so that 1.005 goes up as it does on paper.
    let answer = (large.abs() * (1.0 + 4e-16) + 0.5).floor().copysign(large) / by;
    if answer.is_finite() { answer } else { number }
}

/// Several numbers and how far apart they are.
fn spread(all: &[f64], whole: bool) -> Result<f64, Wrong> {
    let less = if whole { 0.0 } else { 1.0 };
    if all.len() as f64 <= less {
        return Err(Wrong::Divide);
    }
    let middle = all.iter().sum::<f64>() / all.len() as f64;
    Ok(all.iter().map(|number| (number - middle).powi(2)).sum::<f64>() / (all.len() as f64 - less))
}

fn at_part(sorted: &[f64], part: f64) -> Result<f64, Wrong> {
    if sorted.is_empty() || !(0.0..=1.0).contains(&part) {
        return Err(Wrong::Number);
    }
    let place = part * (sorted.len() - 1) as f64;
    let (low, more) = (place.floor() as usize, place.fract());
    Ok(sorted[low] + more * (sorted.get(low + 1).copied().unwrap_or(sorted[low]) - sorted[low]))
}

fn sorted(mut all: Vec<f64>) -> Vec<f64> {
    all.sort_by(f64::total_cmp);
    all
}

/// The one that is there most often, and first of those.
fn commonest(all: &[f64]) -> Result<f64, Wrong> {
    let mut counts: HashMap<u64, usize> = HashMap::new();
    for number in all {
        *counts.entry(number.to_bits()).or_default() += 1;
    }
    let most = counts.values().copied().max().filter(|most| *most > 1).ok_or(Wrong::Missing)?;
    all.iter().copied().find(|number| counts[&number.to_bits()] == most).ok_or(Wrong::Missing)
}

/// The same amount each time, for money that is borrowed or put away.
fn payment(rate: f64, times: f64, now: f64, later: f64, at_start: f64) -> f64 {
    if rate == 0.0 {
        return -(now + later) / times;
    }
    let grown = (1.0 + rate).powf(times);
    -(later + now * grown) * rate / ((1.0 + rate * at_start) * (grown - 1.0))
}

fn later(rate: f64, times: f64, each: f64, now: f64, at_start: f64) -> f64 {
    if rate == 0.0 {
        return -(now + each * times);
    }
    let grown = (1.0 + rate).powf(times);
    -(now * grown + each * (1.0 + rate * at_start) * (grown - 1.0) / rate)
}

/// Finds where something is nothing.
fn solve(guess: f64, what: impl Fn(f64) -> f64) -> Result<f64, Wrong> {
    let (mut x, mut y) = (guess, guess + 0.01);
    let (mut at_x, mut at_y) = (what(x), what(y));
    for _ in 0..200 {
        if at_y.abs() < 1e-9 || (x - y).abs() < 1e-13 {
            return if at_y.is_finite() && at_y.abs() < 1e-4 { Ok(y) } else { Err(Wrong::Number) };
        }
        let next = y - at_y * (y - x) / (at_y - at_x);
        (x, at_x) = (y, at_y);
        y = if next.is_finite() && next > -0.999_999 { next } else { (y - 0.999_999) / 2.0 };
        at_y = what(y);
    }
    Err(Wrong::Number)
}

fn days(date: NaiveDate) -> f64 {
    numbers::from_date(date)
}

impl Sums<'_> {
    /// The answer for one box.
    pub fn answer(&self, node: &Node) -> Result<Value, Unknown> {
        Ok(match self.got(node)? {
            Got::One(Value::Empty) => Value::Number(0.0),
            Got::One(value) => value,
            Got::Span(span) if self.many => self.at(&Got::Span(span), 0, 0),
            Got::Span(span) => self.meeting(span),
            Got::Grid(grid) => grid.all.into_iter().next().unwrap_or_default(),
        })
        .map(|value| if value == Value::Empty { Value::Number(0.0) } else { value })
    }

    /// All the answers, for a sum that fills more than one box.
    pub fn answers(&self, node: &Node) -> Result<Grid, Unknown> {
        let got = self.got(node)?;
        Ok(self.grid(&got))
    }

    /// The one that is in the same row or column as the sum.
    fn meeting(&self, span: Span) -> Value {
        let [top, left, bottom, right] = span.area;
        let (_, row, column) = self.here;
        if top == bottom && left == right {
            self.known.value(span.sheet, top, left)
        } else if left == right && (top..=bottom).contains(&row) {
            self.known.value(span.sheet, row, left)
        } else if top == bottom && (left..=right).contains(&column) {
            self.known.value(span.sheet, top, column)
        } else {
            Value::Error(Wrong::Value)
        }
    }

    fn one(&self, node: &Node) -> Result<Value, Unknown> {
        Ok(match self.got(node)? {
            Got::One(value) => value,
            Got::Span(span) if !self.many => self.meeting(span),
            got => self.at(&got, 0, 0),
        })
    }

    /// Only as much of whole columns as has something in it.
    fn trimmed(&self, span: Span) -> Span {
        let [top, left, bottom, right] = span.area;
        if bottom - top < 1000 && right - left < 100 {
            return span;
        }
        let (rows, columns) = self.known.used(span.sheet);
        Span { area: [top, left, bottom.min(rows.max(top + 1) - 1), right.min(columns.max(left + 1) - 1)], ..span }
    }

    fn size(&self, got: &Got) -> (usize, usize) {
        match got {
            Got::One(_) => (1, 1),
            Got::Span(Span { area: [top, left, bottom, right], .. }) => ((bottom - top) as usize + 1, (right - left) as usize + 1),
            Got::Grid(grid) => (grid.all.len().checked_div(grid.across).unwrap_or(0), grid.across),
        }
    }

    fn at(&self, got: &Got, row: usize, column: usize) -> Value {
        match got {
            Got::One(value) => value.clone(),
            Got::Span(span) => self.known.value(span.sheet, span.area[0] + row as u32, span.area[1] + column as u32),
            Got::Grid(grid) => grid.all.get(row * grid.across + column).cloned().unwrap_or(Value::Error(Wrong::Missing)),
        }
    }

    fn grid(&self, got: &Got) -> Grid {
        match got {
            Got::Grid(grid) => grid.clone(),
            Got::One(value) => Grid { across: 1, all: vec![value.clone()] },
            Got::Span(span) => {
                let span = Got::Span(self.trimmed(*span));
                let (rows, across) = self.size(&span);
                Grid { across, all: (0..rows).flat_map(|row| (0..across).map(move |column| (row, column))).map(|(row, column)| self.at(&span, row, column)).collect() }
            }
        }
    }

    fn boxes(&self, boxes: &Boxes) -> Option<Span> {
        let sheet = match &boxes.sheet {
            Some(name) => self.known.sheet(name)?,
            None => self.here.0,
        };
        Some(Span { sheet, area: boxes.area() })
    }

    fn got(&self, node: &Node) -> Answer {
        Ok(match node {
            Node::Value(value) => Got::One(value.clone()),
            Node::Boxes(boxes) => match self.boxes(boxes) {
                Some(span) if span.area[0] == span.area[2] && span.area[1] == span.area[3] => Got::Span(span),
                Some(span) => Got::Span(span),
                // It is in another file.
                None if boxes.sheet.as_ref().is_some_and(|sheet| sheet.starts_with('[')) => return Err(Unknown),
                None => wrong(Wrong::Place),
            },
            Node::Name(name) => match self.known.name(name, self.here.0) {
                Some(node) => self.got(&node)?,
                None => wrong(Wrong::Name),
            },
            Node::Part(table, part) => Got::Span(self.known.part(table, part, self.here).ok_or(Unknown)?),
            Node::List(rows) => Got::Grid(Grid { across: rows[0].len(), all: rows.concat() }),
            Node::Nothing => Got::One(Value::Empty),
            Node::Minus(inside) => {
                let got = self.scalar_or_many(inside)?;
                self.each(&got, |value| value.as_number().map_or_else(Value::Error, |value| number(-value)))
            }
            Node::Percent(inside) => {
                let got = self.scalar_or_many(inside)?;
                self.each(&got, |value| value.as_number().map_or_else(Value::Error, |value| number(value / 100.0)))
            }
            Node::Two(sign, left, right) => {
                let (left, right) = (self.scalar_or_many(left)?, self.scalar_or_many(right)?);
                self.pairs(&left, &right, |left, right| two(sign, left, right))
            }
            Node::Span(from, to) => match (self.got(from)?, self.got(to)?) {
                (Got::Span(from), Got::Span(to)) if from.sheet == to.sheet => {
                    let (a, b) = (from.area, to.area);
                    Got::Span(Span { area: [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])], ..from })
                }
                _ => wrong(Wrong::Place),
            },
            Node::Call(name, with) => self.call(name, with)?,
        })
    }

    /// In an ordinary sum, many boxes next to a sign mean the one beside the sum.
    fn scalar_or_many(&self, node: &Node) -> Answer {
        Ok(match self.got(node)? {
            Got::Span(span) if !self.many => Got::One(self.meeting(span)),
            Got::Span(span) => Got::Span(self.trimmed(span)),
            got => got,
        })
    }

    fn each(&self, got: &Got, what: impl Fn(&Value) -> Value) -> Got {
        match got {
            Got::One(value) => Got::One(what(value)),
            got => {
                let grid = self.grid(got);
                Got::Grid(Grid { across: grid.across, all: grid.all.iter().map(what).collect() })
            }
        }
    }

    fn pairs(&self, left: &Got, right: &Got, what: impl Fn(&Value, &Value) -> Value) -> Got {
        if let (Got::One(left), Got::One(right)) = (left, right) {
            return Got::One(what(left, right));
        }
        let (a, b) = (self.size(left), self.size(right));
        let size = (a.0.max(b.0), a.1.max(b.1));
        let pick = |got: &Got, size: (usize, usize), row: usize, column: usize| {
            let (row, column) = (if size.0 == 1 { 0 } else { row }, if size.1 == 1 { 0 } else { column });
            if row < size.0 && column < size.1 { self.at(got, row, column) } else { Value::Error(Wrong::Missing) }
        };
        let mut all = Vec::with_capacity(size.0 * size.1);
        for row in 0..size.0 {
            for column in 0..size.1 {
                all.push(what(&pick(left, a, row, column), &pick(right, b, row, column)));
            }
        }
        Got::Grid(Grid { across: size.1, all })
    }

    /// Every value of these, and whether it was written in the sum itself.
    fn values(&self, with: &[Node], what: &mut dyn FnMut(&Value, bool)) -> Result<(), Unknown> {
        for node in with {
            match self.got(node)? {
                Got::One(value) => what(&value, true),
                Got::Grid(grid) => grid.all.iter().for_each(|value| what(value, false)),
                Got::Span(span) => {
                    let Span { sheet, area: [top, left, bottom, right] } = self.trimmed(span);
                    for row in top..=bottom {
                        for column in left..=right {
                            what(&self.known.value(sheet, row, column), false);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The numbers in these. Words in boxes are passed over.
    fn numbers(&self, with: &[Node]) -> Result<Result<Vec<f64>, Wrong>, Unknown> {
        let mut all = Vec::new();
        let mut trouble = None;
        self.values(with, &mut |value, written| match value {
            Value::Number(number) => all.push(*number),
            Value::Error(wrong) => trouble = trouble.or(Some(*wrong)),
            value if written => match value.as_number() {
                Ok(number) => all.push(number),
                Err(wrong) => trouble = trouble.or(Some(wrong)),
            },
            _ => {}
        })?;
        Ok(trouble.map_or(Ok(all), Err))
    }

    fn many(&self) -> Self {
        Self { known: self.known, here: self.here, many: true }
    }

    fn call(&self, name: &str, with: &[Node]) -> Answer {
        let count = with.len();
        // Those that look at the place, and not only at what is in it.
        match name {
            "IF" if count >= 1 => {
                let asked = self.scalar_or_many(&with[0])?;
                if let Got::One(value) = &asked {
                    return match value.as_is() {
                        Ok(true) => with.get(1).map_or(Ok(Got::One(Value::Is(true))), |node| self.got(node)),
                        Ok(false) => with.get(2).map_or(Ok(Got::One(Value::Is(false))), |node| self.got(node)),
                        Err(error) => Ok(wrong(error)),
                    };
                }
                let yes = with.get(1).map_or(Ok(Got::One(Value::Is(true))), |node| self.got(node))?;
                let no = with.get(2).map_or(Ok(Got::One(Value::Is(false))), |node| self.got(node))?;
                let grid = self.grid(&asked);
                let (yes_size, no_size) = (self.size(&yes), self.size(&no));
                let all = grid.all.iter().enumerate().map(|(index, value)| {
                    let (row, column) = (index / grid.across, index % grid.across);
                    let pick = |got: &Got, size: (usize, usize)| self.at(got, if size.0 == 1 { 0 } else { row }, if size.1 == 1 { 0 } else { column });
                    match value.as_is() {
                        Ok(true) => pick(&yes, yes_size),
                        Ok(false) => pick(&no, no_size),
                        Err(wrong) => Value::Error(wrong),
                    }
                });
                return Ok(Got::Grid(Grid { across: grid.across, all: all.collect() }));
            }
            "IFERROR" | "IFNA" if count == 2 => {
                let got = self.scalar_or_many(&with[0])?;
                let instead = |value: &Value| if name == "IFNA" { *value == Value::Error(Wrong::Missing) } else { matches!(value, Value::Error(_)) };
                return if let Got::One(value) = &got {
                    if instead(value) { self.got(&with[1]) } else { Ok(got) }
                } else {
                    let other = self.one(&with[1])?;
                    Ok(self.each(&got, |value| if instead(value) { other.clone() } else { value.clone() }))
                };
            }
            "IFS" => {
                for pair in with.chunks(2) {
                    match self.one(&pair[0])?.as_is() {
                        Ok(true) => return pair.get(1).map_or(Ok(wrong(Wrong::Missing)), |node| self.got(node)),
                        Ok(false) => {}
                        Err(error) => return Ok(wrong(error)),
                    }
                }
                return Ok(wrong(Wrong::Missing));
            }
            "SWITCH" if count >= 3 => {
                let value = self.one(&with[0])?;
                for pair in with[1..].chunks(2) {
                    match pair {
                        [other, answer] if self.one(other)?.order(&value) == Ordering::Equal => return self.got(answer),
                        [last] => return self.got(last),
                        _ => {}
                    }
                }
                return Ok(wrong(Wrong::Missing));
            }
            "CHOOSE" if count >= 2 => {
                return match self.one(&with[0])?.as_number() {
                    Ok(which) if which >= 1.0 && (which as usize) < count => self.got(&with[which as usize]),
                    Ok(_) => Ok(wrong(Wrong::Value)),
                    Err(error) => Ok(wrong(error)),
                };
            }
            "ROW" | "COLUMN" => {
                let area = match with.first() {
                    None => [self.here.1, self.here.2, self.here.1, self.here.2],
                    Some(node) => match self.got(node)? {
                        Got::Span(span) => span.area,
                        _ => return Ok(wrong(Wrong::Value)),
                    },
                };
                let (from, to) = if name == "ROW" { (area[0], area[2]) } else { (area[1], area[3]) };
                if from == to || !self.many {
                    return Ok(Got::One(number(f64::from(from) + 1.0)));
                }
                let all: Vec<Value> = (from..=to.min(from + 100_000)).map(|place| number(f64::from(place) + 1.0)).collect();
                return Ok(Got::Grid(Grid { across: if name == "ROW" { 1 } else { all.len() }, all }));
            }
            "ROWS" | "COLUMNS" if count == 1 => {
                let size = self.size(&self.got(&with[0])?);
                return Ok(Got::One(number(if name == "ROWS" { size.0 } else { size.1 } as f64)));
            }
            "OFFSET" if count >= 3 => {
                let Got::Span(span) = self.got(&with[0])? else { return Ok(wrong(Wrong::Value)) };
                let mut parts = [0.0, 0.0, f64::from(span.area[2] - span.area[0]) + 1.0, f64::from(span.area[3] - span.area[1]) + 1.0];
                for (part, node) in parts.iter_mut().zip(&with[1..]) {
                    if *node != Node::Nothing {
                        match self.one(node)?.as_number() {
                            Ok(number) => *part = number.trunc(),
                            Err(error) => return Ok(wrong(error)),
                        }
                    }
                }
                let [down, right, tall, wide] = parts;
                let (top, left) = (f64::from(span.area[0]) + down, f64::from(span.area[1]) + right);
                let (bottom, end) = (top + tall - 1.0, left + wide - 1.0);
                if top < 0.0 || left < 0.0 || tall < 1.0 || wide < 1.0 || bottom >= f64::from(MOST_ROWS) || end >= f64::from(MOST_COLUMNS) {
                    return Ok(wrong(Wrong::Place));
                }
                return Ok(Got::Span(Span { sheet: span.sheet, area: [top as u32, left as u32, bottom as u32, end as u32] }));
            }
            "INDIRECT" if count == 1 => {
                let said = match self.one(&with[0])?.as_text() {
                    Ok(said) => said,
                    Err(error) => return Ok(wrong(error)),
                };
                return match read(&said) {
                    Some(node @ (Node::Boxes(_) | Node::Name(_) | Node::Part(..))) => self.got(&node),
                    _ => Ok(wrong(Wrong::Place)),
                };
            }
            "INDEX" if count >= 2 => {
                let got = self.got(&with[0])?;
                let size = self.size(&got);
                let mut place = [0, 0];
                for (part, node) in place.iter_mut().zip(&with[1..]) {
                    match self.one(node)?.as_number() {
                        Ok(number) if number >= 0.0 => *part = number as usize,
                        Ok(_) => return Ok(wrong(Wrong::Value)),
                        Err(error) => return Ok(wrong(error)),
                    }
                }
                let [mut row, mut column] = place;
                // One number is enough for one row.
                if count == 2 && size.0 == 1 {
                    (row, column) = (1, row);
                } else if count == 2 && size.1 == 1 {
                    column = 1;
                }
                if row > size.0 || column > size.1 {
                    return Ok(wrong(Wrong::Place));
                }
                let (rows, columns) = (if row == 0 { 0..size.0 } else { row - 1..row }, if column == 0 { 0..size.1 } else { column - 1..column });
                return Ok(match &got {
                    Got::Span(Span { sheet, area: [top, left, ..] }) => Got::Span(Span { sheet: *sheet, area: [top + rows.start as u32, left + columns.start as u32, top + rows.end as u32 - 1, left + columns.end as u32 - 1] }),
                    got if row > 0 && column > 0 => Got::One(self.at(got, row - 1, column - 1)),
                    got => Got::Grid(Grid { across: columns.len(), all: rows.flat_map(|row| columns.clone().map(move |column| (row, column))).map(|(row, column)| self.at(got, row, column)).collect() }),
                });
            }
            "ISBLANK" if count == 1 => return Ok(Got::One(Value::Is(self.one(&with[0])? == Value::Empty))),
            "ISFORMULA" if count == 1 => {
                return Ok(match self.got(&with[0])? {
                    Got::Span(Span { sheet, area }) => Got::One(Value::Is(self.known.has_sum(sheet, area[0], area[1]))),
                    _ => wrong(Wrong::Value),
                });
            }
            "TRANSPOSE" if count == 1 => {
                let grid = self.grid(&self.got(&with[0])?);
                let rows = grid.all.len() / grid.across.max(1);
                return Ok(Got::Grid(Grid { across: rows, all: (0..grid.across).flat_map(|column| (0..rows).map(move |row| (row, column))).map(|(row, column)| grid.all[row * grid.across + column].clone()).collect() }));
            }
            "SUMPRODUCT" => {
                let own = self.many();
                let mut total: Option<Vec<f64>> = None;
                let mut size = (0, 0);
                for node in with {
                    let grid = own.grid(&own.got(node)?);
                    let mut numbers = Vec::with_capacity(grid.all.len());
                    for value in &grid.all {
                        match value {
                            Value::Number(number) => numbers.push(*number),
                            Value::Error(error) => return Ok(wrong(*error)),
                            _ => numbers.push(0.0),
                        }
                    }
                    let own_size = (numbers.len(), grid.across);
                    match &mut total {
                        None => {
                            size = own_size;
                            total = Some(numbers);
                        }
                        Some(_) if size != own_size => return Ok(wrong(Wrong::Value)),
                        Some(total) => total.iter_mut().zip(numbers).for_each(|(sum, number)| *sum *= number),
                    }
                }
                return Ok(Got::One(number(total.unwrap_or_default().iter().sum())));
            }
            "FILTER" if count >= 2 => {
                let own = self.many();
                let (grid, keep) = (own.grid(&own.got(&with[0])?), own.grid(&own.got(&with[1])?));
                let rows = grid.all.len() / grid.across.max(1);
                if keep.all.len() < rows {
                    return Err(Unknown);
                }
                let all: Vec<Value> = grid.all.chunks(grid.across.max(1)).zip(&keep.all).filter(|(_, keep)| keep.as_is() == Ok(true)).flat_map(|(row, _)| row.to_vec()).collect();
                return if all.is_empty() { with.get(2).map_or(Ok(wrong(Wrong::Number)), |node| self.got(node)) } else { Ok(Got::Grid(Grid { across: grid.across, all })) };
            }
            "UNIQUE" if count == 1 => {
                let grid = self.grid(&self.got(&with[0])?);
                let mut rows: Vec<&[Value]> = Vec::new();
                for row in grid.all.chunks(grid.across.max(1)) {
                    if !rows.iter().any(|other| other.iter().zip(row).all(|(a, b)| a.order(b) == Ordering::Equal)) {
                        rows.push(row);
                    }
                }
                return Ok(Got::Grid(Grid { across: grid.across, all: rows.concat() }));
            }
            "SORT" => {
                let grid = self.grid(&self.got(with.first().ok_or(Unknown)?)?);
                let by = with.get(1).map_or(Ok(Value::Number(1.0)), |node| self.one(node))?.as_number().unwrap_or(1.0).max(1.0) as usize - 1;
                let down = with.get(2).map_or(Ok(Value::Number(1.0)), |node| self.one(node))?.as_number().unwrap_or(1.0) < 0.0;
                if count > 3 || by >= grid.across {
                    return Err(Unknown);
                }
                let mut rows: Vec<&[Value]> = grid.all.chunks(grid.across).collect();
                rows.sort_by(|a, b| if down { b[by].order(&a[by]) } else { a[by].order(&b[by]) });
                return Ok(Got::Grid(Grid { across: grid.across, all: rows.concat() }));
            }
            _ => {}
        }
        if let Some(got) = self.about_many(name, with)? {
            return Ok(got.map_or_else(wrong, Got::One));
        }
        if let Some(got) = self.looked_up(name, with)? {
            return Ok(got.unwrap_or_else(wrong));
        }
        // The rest take one value for each, and do it for all of them when there are many.
        let mut got = Vec::with_capacity(count);
        for node in with {
            got.push(self.scalar_or_many(node)?);
        }
        let size = got.iter().map(|got| self.size(got)).fold((1, 1), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        if size == (1, 1) {
            let values: Vec<Value> = got.iter().map(|got| self.at(got, 0, 0)).collect();
            return self.simple(name, &values, with).map(|answer| Got::One(answer.unwrap_or_else(Value::Error)));
        }
        let mut all = Vec::with_capacity(size.0 * size.1);
        for row in 0..size.0 {
            for column in 0..size.1 {
                let values: Vec<Value> = got
                    .iter()
                    .map(|got| {
                        let own = self.size(got);
                        self.at(got, if own.0 == 1 { 0 } else { row }, if own.1 == 1 { 0 } else { column })
                    })
                    .collect();
                all.push(self.simple(name, &values, with)?.unwrap_or_else(Value::Error));
            }
        }
        Ok(Got::Grid(Grid { across: size.1, all }))
    }

    /// Functions that make one answer from many boxes.
    fn about_many(&self, name: &str, with: &[Node]) -> Result<Option<Result<Value, Wrong>>, Unknown> {
        let count = with.len();
        // All that is needed from the numbers.
        let simple = |numbers: &[f64], name: &str| -> Option<Result<f64, Wrong>> {
            let total = || numbers.iter().sum::<f64>();
            Some(match name {
                // Money adds up to the penny.
                "SUM" => Ok(total()).map(|sum: f64| if sum.abs() < 1e-12 { 0.0 } else { sum }),
                "AVERAGE" => if numbers.is_empty() { Err(Wrong::Divide) } else { Ok(total() / numbers.len() as f64) },
                "MIN" => Ok(numbers.iter().copied().reduce(f64::min).unwrap_or(0.0)),
                "MAX" => Ok(numbers.iter().copied().reduce(f64::max).unwrap_or(0.0)),
                "PRODUCT" => Ok(if numbers.is_empty() { 0.0 } else { numbers.iter().product() }),
                "SUMSQ" => Ok(numbers.iter().map(|number| number * number).sum()),
                "MEDIAN" => at_part(&sorted(numbers.to_vec()), 0.5),
                "MODE" | "MODE.SNGL" => commonest(numbers),
                "STDEV" | "STDEV.S" => spread(numbers, false).map(f64::sqrt),
                "STDEVP" | "STDEV.P" => spread(numbers, true).map(f64::sqrt),
                "VAR" | "VAR.S" => spread(numbers, false),
                "VARP" | "VAR.P" => spread(numbers, true),
                "GEOMEAN" => if numbers.is_empty() || numbers.iter().any(|number| *number <= 0.0) { Err(Wrong::Number) } else { Ok((numbers.iter().map(|number| number.ln()).sum::<f64>() / numbers.len() as f64).exp()) },
                "GCD" | "LCM" => {
                    let common = |mut a: f64, mut b: f64| {
                        while b != 0.0 {
                            (a, b) = (b, a % b);
                        }
                        a
                    };
                    if numbers.iter().any(|number| *number < 0.0) { Err(Wrong::Number) } else { Ok(numbers.iter().map(|number| number.trunc()).reduce(|a, b| if name == "GCD" { common(a, b) } else if a == 0.0 || b == 0.0 { 0.0 } else { a / common(a, b) * b }).unwrap_or(0.0)) }
                }
                _ => return None,
            })
        };
        if simple(&[], name).is_some() {
            let numbers = self.numbers(with)?;
            return Ok(Some(numbers.and_then(|numbers| simple(&numbers, name).unwrap_or(Err(Wrong::Name))).map(number)));
        }
        let answer = match name {
            "COUNT" | "COUNTA" | "COUNTBLANK" => {
                let mut total = 0;
                self.values(with, &mut |value, written| {
                    total += usize::from(match name {
                        "COUNT" => matches!(value, Value::Number(_)) || written && value.as_number().is_ok() && *value != Value::Empty,
                        "COUNTA" => *value != Value::Empty,
                        _ => *value == Value::Empty || matches!(value, Value::Text(text) if text.is_empty()),
                    });
                })?;
                if name == "COUNTBLANK"
                    && let [node] = with
                    && let Got::Span(span) = self.got(node)?
                {
                    // Those after the last one with something in it are empty too.
                    let size = |span: Span| u64::from(span.area[2] - span.area[0] + 1) * u64::from(span.area[3] - span.area[1] + 1);
                    return Ok(Some(Ok(number(total as f64 + (size(span) - size(self.trimmed(span))) as f64))));
                }
                Ok(number(total as f64))
            }
            "AND" | "OR" | "XOR" => {
                let mut all = Vec::new();
                let mut trouble = None;
                self.values(with, &mut |value, written| match value {
                    Value::Text(_) | Value::Empty if !written => {}
                    value => match value.as_is() {
                        Ok(is) => all.push(is),
                        Err(wrong) => trouble = trouble.or(Some(wrong)),
                    },
                })?;
                match (trouble, all.is_empty()) {
                    (Some(wrong), _) => Err(wrong),
                    (None, true) => Err(Wrong::Value),
                    _ => Ok(Value::Is(match name {
                        "AND" => all.iter().all(|is| *is),
                        "OR" => all.iter().any(|is| *is),
                        _ => all.iter().filter(|is| **is).count() % 2 == 1,
                    })),
                }
            }
            "SUBTOTAL" | "AGGREGATE" => {
                let from = if name == "SUBTOTAL" { 1 } else { 2 };
                if count <= from {
                    return Err(Unknown);
                }
                let which = self.one(&with[0])?.as_number().unwrap_or(0.0) as u32 % 100;
                let name = ["", "AVERAGE", "COUNT", "COUNTA", "MAX", "MIN", "PRODUCT", "STDEV", "STDEVP", "SUM", "VAR", "VARP", "MEDIAN"].get(which as usize).filter(|name| !name.is_empty()).ok_or(Unknown)?;
                let mut found = Vec::new();
                let mut words = 0;
                let mut trouble = None;
                self.values(&with[from..], &mut |value, _| match value {
                    Value::Number(number) => found.push(*number),
                    Value::Error(wrong) if from == 1 => trouble = trouble.or(Some(*wrong)),
                    Value::Empty | Value::Error(_) => {}
                    _ => words += 1,
                })?;
                match (trouble, *name) {
                    (Some(wrong), _) => Err(wrong),
                    (None, "COUNT") => Ok(number(found.len() as f64)),
                    (None, "COUNTA") => Ok(number((found.len() + words) as f64)),
                    (None, name) => simple(&found, name).unwrap_or(Err(Wrong::Value)).map(number),
                }
            }
            "SUMIF" | "AVERAGEIF" | "COUNTIF" if count >= 2 => {
                let summed = if name == "COUNTIF" { None } else { Some(with.get(2).unwrap_or(&with[0])) };
                self.chosen(name, summed, &with[..2])?
            }
            "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" if count >= 3 => self.chosen(name, Some(&with[0]), &with[1..])?,
            "COUNTIFS" if count >= 2 => self.chosen(name, None, with)?,
            "LARGE" | "SMALL" | "PERCENTILE" | "PERCENTILE.INC" | "QUARTILE" | "QUARTILE.INC" | "TRIMMEAN" if count == 2 => {
                let which = self.one(&with[1])?.as_number();
                self.numbers(&with[..1])?.and_then(|all| {
                    let (all, which) = (sorted(all), which?);
                    let place = which.ceil() as usize;
                    Ok(number(match name {
                        "LARGE" | "SMALL" if which < 1.0 || place > all.len() => return Err(Wrong::Number),
                        "LARGE" => all[all.len() - place],
                        "SMALL" => all[place - 1],
                        "QUARTILE" | "QUARTILE.INC" => at_part(&all, which.trunc() / 4.0)?,
                        "TRIMMEAN" => {
                            let off = (all.len() as f64 * which / 2.0) as usize;
                            let kept = all.get(off..all.len() - off).filter(|kept| !kept.is_empty()).ok_or(Wrong::Number)?;
                            kept.iter().sum::<f64>() / kept.len() as f64
                        }
                        _ => at_part(&all, which)?,
                    }))
                })
            }
            "RANK" | "RANK.EQ" if count >= 2 => {
                let (value, up) = (self.one(&with[0])?.as_number(), with.get(2).map_or(Ok(Value::Empty), |node| self.one(node))?.as_is());
                self.numbers(&with[1..2])?.and_then(|all| {
                    let (value, up) = (value?, up?);
                    if !all.contains(&value) {
                        return Err(Wrong::Missing);
                    }
                    Ok(number(all.iter().filter(|other| if up { **other < value } else { **other > value }).count() as f64 + 1.0))
                })
            }
            "CORREL" | "SLOPE" | "INTERCEPT" | "FORECAST" | "FORECAST.LINEAR" if count >= 2 => {
                let from = usize::from(count == 3);
                let (ys, xs) = (self.grid(&self.got(&with[from])?), self.grid(&self.got(&with[from + 1])?));
                let all: Vec<(f64, f64)> = xs.all.iter().zip(&ys.all).filter_map(|pair| if let (Value::Number(x), Value::Number(y)) = pair { Some((*x, *y)) } else { None }).collect();
                let size = all.len() as f64;
                let (x, y) = (all.iter().map(|pair| pair.0).sum::<f64>() / size, all.iter().map(|pair| pair.1).sum::<f64>() / size);
                let sum = |what: &dyn Fn(&(f64, f64)) -> f64| all.iter().map(what).sum::<f64>();
                let (xy, xx, yy) = (sum(&|pair| (pair.0 - x) * (pair.1 - y)), sum(&|pair| (pair.0 - x).powi(2)), sum(&|pair| (pair.1 - y).powi(2)));
                if all.len() < 2 || xx == 0.0 {
                    Err(Wrong::Divide)
                } else {
                    match name {
                        "CORREL" => Ok(number(xy / (xx * yy).sqrt())),
                        "SLOPE" => Ok(number(xy / xx)),
                        "INTERCEPT" => Ok(number(y - xy / xx * x)),
                        _ => self.one(&with[0])?.as_number().map(|at| number(y + xy / xx * (at - x))),
                    }
                }
            }
            "CONCAT" | "CONCATENATE" => {
                let mut out = Ok(String::new());
                self.values(with, &mut |value, _| {
                    if let Ok(said) = &mut out {
                        match value.as_text() {
                            Ok(more) => said.push_str(&more),
                            Err(wrong) => out = Err(wrong),
                        }
                    }
                })?;
                out.map(text)
            }
            "TEXTJOIN" if count >= 3 => {
                let (between, skip) = (self.one(&with[0])?.as_text(), self.one(&with[1])?.as_is());
                let mut all = Vec::new();
                let mut trouble = None;
                self.values(&with[2..], &mut |value, _| match value.as_text() {
                    Ok(said) => all.push(said),
                    Err(wrong) => trouble = trouble.or(Some(wrong)),
                })?;
                match (trouble, between, skip) {
                    (None, Ok(between), Ok(skip)) => Ok(text(all.iter().filter(|said| !skip || !said.is_empty()).map(|said| &**said).collect::<Vec<_>>().join(&between))),
                    (Some(wrong), ..) | (_, Err(wrong), _) | (_, _, Err(wrong)) => Err(wrong),
                }
            }
            "NPV" if count >= 2 => {
                let rate = self.one(&with[0])?.as_number();
                self.numbers(&with[1..])?.and_then(|all| {
                    let rate = rate?;
                    Ok(number(all.iter().enumerate().map(|(at, value)| value / (1.0 + rate).powi(at as i32 + 1)).sum()))
                })
            }
            "IRR" if count >= 1 => self.numbers(&with[..1])?.and_then(|all| solve(0.1, |rate| all.iter().enumerate().map(|(at, value)| value / (1.0 + rate).powi(at as i32)).sum()).map(number)),
            "NETWORKDAYS" | "WORKDAY" if count >= 2 => {
                let off = match with.get(2) {
                    Some(node) => self.numbers(std::slice::from_ref(node))?.unwrap_or_default(),
                    None => Vec::new(),
                };
                let (from, to) = (self.one(&with[0])?.as_number(), self.one(&with[1])?.as_number());
                let works = |day: f64| (day.floor() as i64 + 5).rem_euclid(7) < 5 && !off.iter().any(|other| other.floor() == day.floor());
                match (from, to) {
                    (Err(wrong), _) | (_, Err(wrong)) => Err(wrong),
                    (Ok(from), Ok(to)) if from.abs() > 3e6 || to.abs() > 3e6 => Err(Wrong::Number),
                    (Ok(from), Ok(to)) if name == "NETWORKDAYS" => {
                        let (from, to) = (from.floor(), to.floor());
                        let (first, last) = (from.min(to) as i64, from.max(to) as i64);
                        let count = (first..=last).filter(|day| works(*day as f64)).count() as f64;
                        Ok(number(if to < from { -count } else { count }))
                    }
                    (Ok(from), Ok(by)) => {
                        let mut day = from.floor();
                        let mut left = by.trunc().abs();
                        while left > 0.0 {
                            day += by.signum();
                            left -= f64::from(u8::from(works(day)));
                        }
                        Ok(number(day))
                    }
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(answer))
    }

    /// Those of the boxes where every question has the right answer.
    fn chosen(&self, name: &str, summed: Option<&Node>, asked: &[Node]) -> Result<Result<Value, Wrong>, Unknown> {
        let mut spans = Vec::new();
        for pair in asked.chunks(2) {
            let [place, wanted] = pair else { return Ok(Err(Wrong::Value)) };
            let Got::Span(span) = self.got(place)? else { return Ok(Err(Wrong::Value)) };
            spans.push((span, Wanted::new(&self.one(wanted)?)));
        }
        let first = spans[0].0;
        let size = |span: &Span| (span.area[2] - span.area[0], span.area[3] - span.area[1]);
        let summed = match summed {
            Some(node) => match self.got(node)? {
                Got::Span(span) => Some(span),
                _ => return Ok(Err(Wrong::Value)),
            },
            None => None,
        };
        if spans.iter().any(|(span, _)| size(span) != size(&first)) {
            return Ok(Err(Wrong::Value));
        }
        // Empty boxes can be asked for too, so only as far as anything goes.
        let mut last = self.trimmed(first);
        for (span, _) in &spans {
            let own = self.trimmed(*span);
            last.area[2] = last.area[2].max(first.area[0] + size(&own).0);
            last.area[3] = last.area[3].max(first.area[1] + size(&own).1);
        }
        let mut found = Vec::new();
        for row in 0..=size(&last).0 {
            for column in 0..=size(&last).1 {
                if spans.iter().all(|(span, wanted)| wanted.fits(&self.known.value(span.sheet, span.area[0] + row, span.area[1] + column))) {
                    match summed.map(|span| self.known.value(span.sheet, span.area[0] + row, span.area[1] + column)) {
                        None => found.push(1.0),
                        Some(Value::Number(number)) => found.push(number),
                        Some(Value::Error(wrong)) => return Ok(Err(wrong)),
                        _ => {}
                    }
                }
            }
        }
        let total: f64 = found.iter().sum();
        Ok(match name {
            "AVERAGEIF" | "AVERAGEIFS" if found.is_empty() => Err(Wrong::Divide),
            "AVERAGEIF" | "AVERAGEIFS" => Ok(number(total / found.len() as f64)),
            "MAXIFS" => Ok(number(found.into_iter().reduce(f64::max).unwrap_or(0.0))),
            "MINIFS" => Ok(number(found.into_iter().reduce(f64::min).unwrap_or(0.0))),
            _ => Ok(number(total)),
        })
    }

    /// Where a value is in one row or column. `how` is 0 for the same, 1 for the
    /// last that is not more, and -1 for the last that is not less.
    fn position(&self, value: &Value, count: usize, how: i32, patterns: bool, at: impl Fn(usize) -> Value) -> Option<usize> {
        if how == 0 {
            let pattern: Option<Vec<char>> = match value {
                Value::Text(said) if patterns && said.contains(['*', '?', '~']) => Some(said.to_lowercase().chars().collect()),
                _ => None,
            };
            let value = if *value == Value::Empty { &Value::Number(0.0) } else { value };
            return (0..count).find(|index| match (&pattern, at(*index)) {
                (Some(pattern), Value::Text(said)) => like(pattern, &said.to_lowercase().chars().collect::<Vec<_>>()),
                (Some(_), _) | (_, Value::Empty) => false,
                (None, other) => other.rank() == value.rank() && other.order(value) == Ordering::Equal,
            });
        }
        // They are in order, but words may be among the numbers, so each is looked at.
        let mut best = None;
        for index in 0..count {
            let other = at(index);
            if other == Value::Empty || other.rank() != value.rank() {
                continue;
            }
            match (other.order(value), how > 0) {
                (Ordering::Equal, true) | (Ordering::Less, true) | (Ordering::Greater, false) => best = Some(index),
                (Ordering::Equal, false) => return Some(index),
                _ => break,
            }
        }
        best
    }

    fn looked_up(&self, name: &str, with: &[Node]) -> Result<Option<Result<Got, Wrong>>, Unknown> {
        let count = with.len();
        if !matches!(name, "VLOOKUP" | "HLOOKUP" | "LOOKUP" | "MATCH" | "XLOOKUP" | "XMATCH") || count < 2 {
            return Ok(None);
        }
        let value = self.one(&with[0])?;
        if let Value::Error(wrong) = value {
            return Ok(Some(Err(wrong)));
        }
        let own = self.many();
        let place = match own.got(&with[1])? {
            Got::Span(span) => Got::Span(self.trimmed(span)),
            got => got,
        };
        let (rows, columns) = self.size(&place);
        let extra = |at: usize, usual: f64| -> Result<Result<f64, Wrong>, Unknown> {
            match with.get(at) {
                None => Ok(Ok(usual)),
                Some(node) => Ok(self.one(node)?.as_number()),
            }
        };
        let answer = match name {
            "VLOOKUP" | "HLOOKUP" => {
                let (which, near) = (extra(2, 0.0)?, match with.get(3) {
                    None => Ok(true),
                    Some(node) => self.one(node)?.as_is(),
                });
                let (which, near) = match (which, near) {
                    (Ok(which), Ok(near)) => (which as i64 - 1, near),
                    (Err(wrong), _) | (_, Err(wrong)) => return Ok(Some(Err(wrong))),
                };
                let down = name == "VLOOKUP";
                let whole = self.size(&own.got(&with[1])?);
                if which < 0 {
                    return Ok(Some(Err(Wrong::Value)));
                }
                if which as usize >= if down { whole.1 } else { whole.0 } {
                    return Ok(Some(Err(Wrong::Place)));
                }
                let found = self.position(&value, if down { rows } else { columns }, i32::from(near), true, |index| if down { self.at(&place, index, 0) } else { self.at(&place, 0, index) });
                found.map(|index| Got::One(if down { self.at(&place, index, which as usize) } else { self.at(&place, which as usize, index) }))
            }
            "MATCH" | "XMATCH" => {
                let how = match extra(2, if name == "MATCH" { 1.0 } else { 0.0 })? {
                    Ok(how) => how as i32,
                    Err(wrong) => return Ok(Some(Err(wrong))),
                };
                let how = if name == "MATCH" { how.signum() } else if how == 2 { 0 } else if how == 0 && count < 4 { 0 } else { return Err(Unknown) };
                self.position(&value, rows.max(columns), how, true, |index| if rows > 1 { self.at(&place, index, 0) } else { self.at(&place, 0, index) }).map(|index| Got::One(number(index as f64 + 1.0)))
            }
            "LOOKUP" => {
                let down = rows >= columns;
                let found = self.position(&value, if down { rows } else { columns }, 1, false, |index| if down { self.at(&place, index, 0) } else { self.at(&place, 0, index) });
                match (found, with.get(2)) {
                    (None, _) => None,
                    (Some(index), None) => Some(Got::One(if down { self.at(&place, index, columns - 1) } else { self.at(&place, rows - 1, index) })),
                    (Some(index), Some(node)) => {
                        let answers = own.got(node)?;
                        Some(Got::One(if self.size(&answers).0 > 1 { self.at(&answers, index, 0) } else { self.at(&answers, 0, index) }))
                    }
                }
            }
            _ => {
                let (Some(node), Ok(how), Ok(from)) = (with.get(2), extra(4, 0.0)?, extra(5, 1.0)?) else { return Ok(Some(Err(Wrong::Value))) };
                let down = rows > 1 || columns == 1;
                let size = if down { rows } else { columns };
                let at = |index: usize| if down { self.at(&place, index, 0) } else { self.at(&place, 0, index) };
                let back = from < 0.0;
                let exact = self.position(&value, size, 0, how == 2.0, |index| at(if back { size - 1 - index } else { index })).map(|index| if back { size - 1 - index } else { index });
                // Otherwise the nearest one on the side that was asked for.
                let found = exact.or_else(|| {
                    let side = if how == -1.0 { Ordering::Less } else if how == 1.0 { Ordering::Greater } else { return None };
                    (0..size).filter(|index| at(*index).rank() == value.rank() && at(*index) != Value::Empty && at(*index).order(&value) == side).reduce(|best, index| if at(index).order(&at(best)) == side.reverse() { index } else { best })
                });
                match found {
                    Some(index) => {
                        let answers = own.got(node)?;
                        let size = self.size(&answers);
                        Some(if down {
                            let all: Vec<Value> = (0..size.1).map(|column| self.at(&answers, index, column)).collect();
                            if all.len() == 1 { Got::One(all[0].clone()) } else { Got::Grid(Grid { across: all.len(), all }) }
                        } else {
                            let all: Vec<Value> = (0..size.0).map(|row| self.at(&answers, row, index)).collect();
                            if all.len() == 1 { Got::One(all[0].clone()) } else { Got::Grid(Grid { across: 1, all }) }
                        })
                    }
                    None => match with.get(3).filter(|node| **node != Node::Nothing) {
                        Some(node) => Some(self.got(node)?),
                        None => None,
                    },
                }
            }
        };
        Ok(Some(answer.ok_or(Wrong::Missing)))
    }

    /// Functions that take one value for each of their parts.
    fn simple(&self, name: &str, with: &[Value], nodes: &[Node]) -> Result<Result<Value, Wrong>, Unknown> {
        // Those that ask about a mistake must see it.
        if let ([value], true) = (with, name.starts_with("IS") || matches!(name, "TYPE" | "ERROR.TYPE" | "N" | "T")) {
            let is = |is: bool| Ok(Ok(Value::Is(is)));
            match name {
                "ISERROR" => return is(matches!(value, Value::Error(_))),
                "ISERR" => return is(matches!(value, Value::Error(wrong) if *wrong != Wrong::Missing)),
                "ISNA" => return is(*value == Value::Error(Wrong::Missing)),
                "ISNUMBER" => return is(matches!(value, Value::Number(_))),
                "ISTEXT" => return is(matches!(value, Value::Text(_))),
                "ISNONTEXT" => return is(!matches!(value, Value::Text(_))),
                "ISLOGICAL" => return is(matches!(value, Value::Is(_))),
                "TYPE" => return Ok(Ok(number([1.0, 2.0, 4.0, 16.0][value.rank() as usize]))),
                "ERROR.TYPE" => return Ok(if let Value::Error(wrong) = value { Ok(number(f64::from(*wrong as u8) + 1.0)) } else { Err(Wrong::Missing) }),
                "N" => return Ok(if let Value::Error(wrong) = value { Err(*wrong) } else { Ok(number(if matches!(value, Value::Text(_)) { 0.0 } else { value.as_number().unwrap_or(0.0) })) }),
                "T" => return Ok(if let Value::Error(wrong) = value { Err(*wrong) } else { Ok(if matches!(value, Value::Text(_)) { value.clone() } else { text("") }) }),
                _ => {}
            }
        }
        if let Some(Value::Error(wrong)) = with.iter().find(|value| matches!(value, Value::Error(_))) {
            return Ok(Err(*wrong));
        }
        let answer = || -> Result<Option<Value>, Wrong> {
            let count = with.len();
            let given = |at: usize| nodes.get(at).is_some_and(|node| *node != Node::Nothing);
            let n = |at: usize| with.get(at).ok_or(Wrong::Value)?.as_number();
            let or = |at: usize, usual: f64| if given(at) { n(at) } else { Ok(usual) };
            let s = |at: usize| with.get(at).ok_or(Wrong::Value)?.as_text();
            let date = |at: usize| numbers::moment(n(at)?, self.known.from_1904()).ok_or(Wrong::Number);
            let own = |date: NaiveDate| number(days(date) - if self.known.from_1904() { 1462.0 } else { 0.0 });
            let only = |answer: f64| if count == 1 { Ok(Some(number(answer))) } else { Err(Wrong::Value) };
            let good = |ok: bool| if ok { Ok(()) } else { Err(Wrong::Number) };
            Ok(Some(match name {
                "TRUE" => Value::Is(true),
                "FALSE" => Value::Is(false),
                "NOT" => Value::Is(!with.first().ok_or(Wrong::Value)?.as_is()?),
                "NA" => return Err(Wrong::Missing),
                "PI" => number(std::f64::consts::PI),
                "ABS" => return only(n(0)?.abs()),
                "INT" => return only((n(0)? * (1.0 + f64::EPSILON)).floor().min(n(0)?.ceil())),
                "SIGN" => return only(if n(0)? == 0.0 { 0.0 } else { n(0)?.signum() }),
                "SQRT" => return only(n(0)?.sqrt()),
                "EXP" => return only(n(0)?.exp()),
                "LN" => return only(n(0)?.ln()),
                "LOG10" => return only(n(0)?.log10()),
                "SIN" => return only(n(0)?.sin()),
                "COS" => return only(n(0)?.cos()),
                "TAN" => return only(n(0)?.tan()),
                "ASIN" => return only(n(0)?.asin()),
                "ACOS" => return only(n(0)?.acos()),
                "ATAN" => return only(n(0)?.atan()),
                "SINH" => return only(n(0)?.sinh()),
                "COSH" => return only(n(0)?.cosh()),
                "TANH" => return only(n(0)?.tanh()),
                "ATAN2" => number(n(1)?.atan2(n(0)?)),
                "RADIANS" => return only(n(0)?.to_radians()),
                "DEGREES" => return only(n(0)?.to_degrees()),
                "EVEN" => return only((n(0)?.abs() / 2.0).ceil().copysign(n(0)?) * 2.0),
                "ODD" => return only(if n(0)? == 0.0 { 1.0 } else { (((n(0)?.abs() + 1.0) / 2.0).ceil() * 2.0 - 1.0).copysign(n(0)?) }),
                "ISEVEN" | "ISODD" => Value::Is((n(0)?.trunc() % 2.0 == 0.0) == (name == "ISEVEN")),
                "LOG" => number(n(0)?.log(or(1, 10.0)?)),
                "POWER" => number(n(0)?.powf(n(1)?)),
                "MOD" => {
                    let (a, b) = (n(0)?, n(1)?);
                    if b == 0.0 {
                        return Err(Wrong::Divide);
                    }
                    number(a - b * (a / b).floor())
                }
                "QUOTIENT" => {
                    if n(1)? == 0.0 {
                        return Err(Wrong::Divide);
                    }
                    number((n(0)? / n(1)?).trunc())
                }
                "FACT" => {
                    good((0.0..171.0).contains(&n(0)?))?;
                    number((1..=n(0)? as u32).map(f64::from).product())
                }
                "COMBIN" | "PERMUT" => {
                    let (all, some) = (n(0)?.trunc(), n(1)?.trunc());
                    good(some >= 0.0 && all >= some && some < 1e6)?;
                    let mut answer = 1.0;
                    for at in 0..some as u32 {
                        answer *= all - f64::from(at);
                        if name == "COMBIN" {
                            answer /= f64::from(at) + 1.0;
                        }
                    }
                    number(if name == "COMBIN" { answer.round() } else { answer })
                }
                "ROUND" => number(round(n(0)?, n(1)?)),
                "ROUNDUP" | "ROUNDDOWN" | "TRUNC" => {
                    let by = 10_f64.powf(or(1, 0.0)?.trunc());
                    let large = n(0)?.abs() * by;
                    // 0.29 times 100 is a little less than 29 to a computer.
                    let whole = if (large - large.round()).abs() < large.abs().max(1.0) * 1e-14 { large.round() } else if name == "ROUNDUP" { large.ceil() } else { large.floor() };
                    number((whole / by).copysign(n(0)?))
                }
                "MROUND" | "CEILING" | "FLOOR" | "CEILING.MATH" | "FLOOR.MATH" => {
                    let (value, step) = (n(0)?, or(1, 1.0)?);
                    if step == 0.0 {
                        return Ok(Some(number(0.0)));
                    }
                    good(value <= 0.0 || step > 0.0)?;
                    let step = step.abs();
                    let times = value / step;
                    let near = times.round();
                    let times = if (times - near).abs() < 1e-10 { near } else if name == "MROUND" { (times.abs() + 0.5).floor().copysign(times) } else if name.starts_with('C') { times.ceil() } else { times.floor() };
                    number(times * step)
                }
                "RAND" => number(chance()),
                "RANDBETWEEN" => {
                    let (from, to) = (n(0)?.ceil(), n(1)?.floor());
                    good(from <= to)?;
                    number(from + (chance() * (to - from + 1.0)).floor())
                }
                // Dates.
                "TODAY" => own(Local::now().date_naive()),
                "NOW" => {
                    let now = Local::now().naive_local();
                    let Value::Number(day) = own(now.date()) else { return Err(Wrong::Number) };
                    number(day + f64::from(now.num_seconds_from_midnight()) / 86_400.0)
                }
                "DATE" => {
                    let year = n(0)?.trunc();
                    let year = if year < 1900.0 { year + 1900.0 } else { year };
                    good((1900.0..=9999.0).contains(&year) && n(1)?.abs() < 1e5 && n(2)?.abs() < 4e6)?;
                    let months = year as i64 * 12 + n(1)?.floor() as i64 - 1;
                    let first = NaiveDate::from_ymd_opt(months.div_euclid(12) as i32, months.rem_euclid(12) as u32 + 1, 1).ok_or(Wrong::Number)?;
                    let Value::Number(first) = own(first) else { return Err(Wrong::Number) };
                    let answer = first + n(2)?.floor() - 1.0;
                    good(answer >= 0.0)?;
                    number(answer)
                }
                "TIME" => number(((n(0)? * 3600.0 + n(1)? * 60.0 + n(2)?) / 86_400.0).rem_euclid(1.0)),
                "YEAR" => number(f64::from(date(0)?.year())),
                "MONTH" => number(f64::from(date(0)?.month())),
                "DAY" => number(f64::from(date(0)?.day())),
                "HOUR" => number(f64::from(date(0)?.hour())),
                "MINUTE" => number(f64::from(date(0)?.minute())),
                "SECOND" => number(f64::from(date(0)?.second())),
                "WEEKDAY" => {
                    let monday = f64::from(date(0)?.weekday().num_days_from_monday());
                    number(match or(1, 1.0)? as i32 {
                        1 | 17 => (monday + 1.0) % 7.0 + 1.0,
                        2 | 11 => monday + 1.0,
                        3 => monday,
                        from @ 12..=16 => (monday - f64::from(from - 11)).rem_euclid(7.0) + 1.0,
                        _ => return Err(Wrong::Number),
                    })
                }
                "ISOWEEKNUM" => number(f64::from(date(0)?.iso_week().week())),
                "WEEKNUM" => {
                    let when = date(0)?.date();
                    let from_monday = match or(1, 1.0)? as i32 {
                        1 | 17 => 0,
                        2 | 11 => 1,
                        21 => return Ok(Some(number(f64::from(when.iso_week().week())))),
                        _ => return Err(Wrong::Number),
                    };
                    let start = NaiveDate::from_ymd_opt(when.year(), 1, 1).ok_or(Wrong::Number)?.weekday();
                    let before = if from_monday == 1 { start.num_days_from_monday() } else { start.num_days_from_sunday() };
                    number(f64::from((when.ordinal0() + before) / 7 + 1))
                }
                "DATEVALUE" => own(numbers::read_date(&s(0)?).ok_or(Wrong::Value)?),
                "TIMEVALUE" => number(numbers::meant(&s(0)?).ok_or(Wrong::Value)?.0.fract()),
                "EDATE" | "EOMONTH" => {
                    let (when, by) = (date(0)?.date(), n(1)?.trunc() as i64 + i64::from(name == "EOMONTH"));
                    let when = if name == "EOMONTH" { when.with_day(1).ok_or(Wrong::Number)? } else { when };
                    let months = Months::new(by.unsigned_abs().min(200_000) as u32);
                    let when = if by < 0 { when.checked_sub_months(months) } else { when.checked_add_months(months) }.ok_or(Wrong::Number)?;
                    own(if name == "EOMONTH" { when.checked_sub_days(Days::new(1)).ok_or(Wrong::Number)? } else { when })
                }
                "DAYS" => number(n(0)?.floor() - n(1)?.floor()),
                "DATEDIF" => {
                    let (from, to) = (date(0)?.date(), date(1)?.date());
                    good(from <= to)?;
                    let months = i64::from(to.year() - from.year()) * 12 + i64::from(to.month()) - i64::from(from.month()) - i64::from(to.day() < from.day());
                    let after = |months: i64| from.checked_add_months(Months::new(months as u32)).unwrap_or(from);
                    number(match s(2)?.to_uppercase().as_str() {
                        "Y" => (months / 12) as f64,
                        "M" => months as f64,
                        "D" => (to - from).num_days() as f64,
                        "YM" => (months % 12) as f64,
                        "MD" => (to - after(months)).num_days() as f64,
                        "YD" => (to - after(months / 12 * 12)).num_days() as f64,
                        _ => return Err(Wrong::Number),
                    })
                }
                "DAYS360" | "YEARFRAC" => {
                    let (a, b) = (date(0)?.date(), date(1)?.date());
                    let kind = or(2, 0.0)? as i32;
                    let (a, b) = if name == "YEARFRAC" && b < a { (b, a) } else { (a, b) };
                    let (mut from, mut to) = (a.day(), b.day());
                    let european = if name == "DAYS360" { kind != 0 } else { kind == 4 };
                    if from == 31 {
                        from = 30;
                    }
                    if to == 31 && (european || from == 30) {
                        to = 30;
                    }
                    let thirties = f64::from((b.year() - a.year()) * 360 + (b.month() as i32 - a.month() as i32) * 30 + to as i32 - from as i32);
                    let real = (b - a).num_days() as f64;
                    number(match kind {
                        _ if name == "DAYS360" => thirties,
                        0 | 4 => thirties / 360.0,
                        1 => {
                            let years: Vec<i32> = (a.year()..=b.year()).collect();
                            let whole = years.iter().map(|year| if NaiveDate::from_ymd_opt(*year, 2, 29).is_some() { 366.0 } else { 365.0 }).sum::<f64>() / years.len() as f64;
                            real / whole
                        }
                        2 => real / 360.0,
                        3 => real / 365.0,
                        _ => return Err(Wrong::Number),
                    })
                }
                // Words.
                "LEN" => number(s(0)?.encode_utf16().count() as f64),
                "UPPER" => text(s(0)?.to_uppercase()),
                "LOWER" => text(s(0)?.to_lowercase()),
                "PROPER" => {
                    let mut start = true;
                    text(
                        s(0)?
                            .chars()
                            .flat_map(|c| {
                                let new: String = if start { c.to_uppercase().collect() } else { c.to_lowercase().collect() };
                                start = !c.is_alphabetic();
                                new.chars().collect::<Vec<_>>()
                            })
                            .collect::<String>(),
                    )
                }
                "TRIM" => text(s(0)?.split(' ').filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")),
                "CLEAN" => text(s(0)?.chars().filter(|c| !c.is_control()).collect::<String>()),
                "LEFT" | "RIGHT" => {
                    let said: Vec<char> = s(0)?.chars().collect();
                    let some = or(1, 1.0)?;
                    if some < 0.0 {
                        return Err(Wrong::Value);
                    }
                    let some = (some as usize).min(said.len());
                    text(if name == "LEFT" { &said[..some] } else { &said[said.len() - some..] }.iter().collect::<String>())
                }
                "MID" => {
                    let (from, some) = (n(1)?, n(2)?);
                    if from < 1.0 || some < 0.0 {
                        return Err(Wrong::Value);
                    }
                    text(s(0)?.chars().skip(from as usize - 1).take(some as usize).collect::<String>())
                }
                "REPT" => {
                    let times = n(1)?;
                    if times < 0.0 || times * s(0)?.len() as f64 > 32_767.0 {
                        return Err(Wrong::Value);
                    }
                    text(s(0)?.repeat(times as usize))
                }
                "EXACT" => Value::Is(s(0)? == s(1)?),
                "CHAR" | "UNICHAR" => text(char::from_u32(n(0)? as u32).filter(|c| *c != '\0').ok_or(Wrong::Value)?.to_string()),
                "CODE" | "UNICODE" => number(f64::from(s(0)?.chars().next().ok_or(Wrong::Value)? as u32)),
                "FIND" | "SEARCH" => {
                    let from = or(2, 1.0)?;
                    if from < 1.0 {
                        return Err(Wrong::Value);
                    }
                    let lower = |said: Rc<str>| if name == "FIND" { said.chars().collect::<Vec<_>>() } else { said.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect() };
                    let (what, said) = (lower(s(0)?), lower(s(1)?));
                    let found = (from as usize - 1..=said.len()).find(|at| {
                        if name == "SEARCH" && what.iter().any(|c| "*?~".contains(*c)) {
                            let mut pattern = what.clone();
                            pattern.push('*');
                            like(&pattern, &said[*at..])
                        } else {
                            said[*at..].starts_with(&what)
                        }
                    });
                    number(found.ok_or(Wrong::Value)? as f64 + 1.0)
                }
                "SUBSTITUTE" => {
                    let (said, old, new) = (s(0)?, s(1)?, s(2)?);
                    if old.is_empty() {
                        text(said)
                    } else if given(3) {
                        let which = n(3)? as usize;
                        match said.match_indices(&*old).nth(which.max(1) - 1) {
                            Some((at, _)) => text(format!("{}{new}{}", &said[..at], &said[at + old.len()..])),
                            None => text(said),
                        }
                    } else {
                        text(said.replace(&*old, &new))
                    }
                }
                "REPLACE" => {
                    let said: Vec<char> = s(0)?.chars().collect();
                    if n(1)? < 1.0 || n(2)? < 0.0 {
                        return Err(Wrong::Value);
                    }
                    let from = (n(1)? as usize - 1).min(said.len());
                    let to = (from + n(2)? as usize).min(said.len());
                    text(format!("{}{}{}", said[..from].iter().collect::<String>(), s(3)?, said[to..].iter().collect::<String>()))
                }
                "TEXT" => match with.first().ok_or(Wrong::Value)? {
                    Value::Text(said) if numbers::meant(said).is_none() => text(said.clone()),
                    value => text(numbers::written(value.as_number()?, &s(1)?, self.known.from_1904()).0),
                },
                "VALUE" => number(with.first().ok_or(Wrong::Value)?.as_number()?),
                "NUMBERVALUE" => {
                    let point = if given(1) { s(1)? } else { ".".into() };
                    let group = if given(2) { s(2)? } else { ",".into() };
                    number(s(0)?.replace(&*group, "").replace(' ', "").replace(&*point, ".").parse().map_err(|_| Wrong::Value)?)
                }
                "FIXED" | "DOLLAR" => {
                    let places = or(1, 2.0)?;
                    let zeros = if places > 0.0 { format!(".{}", "0".repeat(places.min(30.0) as usize)) } else { String::new() };
                    let plain = name == "FIXED" && given(2) && with[2].as_is()?;
                    let format = format!("{}{}{zeros}", if name == "DOLLAR" { "\"£\"" } else { "" }, if plain { "0" } else { "#,##0" });
                    text(numbers::written(round(n(0)?, places), &format, false).0)
                }
                "HYPERLINK" => with.get(1).or(with.first()).cloned().ok_or(Wrong::Value)?,
                "ADDRESS" => {
                    let (row, column, kind) = (n(0)?, n(1)?, or(2, 1.0)? as i32);
                    if row < 1.0 || column < 1.0 || given(3) && !with[3].as_is()? {
                        return Err(Wrong::Value);
                    }
                    let sheet = if given(4) { format!("{}!", sheet_name(&s(4)?)) } else { String::new() };
                    text(format!("{sheet}{}{}{}{row:.0}", if matches!(kind, 1 | 3) { "$" } else { "" }, column_name(column as u32 - 1), if matches!(kind, 1 | 2) { "$" } else { "" }))
                }
                // Money.
                "PMT" => number(payment(n(0)?, n(1)?, n(2)?, or(3, 0.0)?, or(4, 0.0)?)),
                "FV" => number(later(n(0)?, n(1)?, n(2)?, or(3, 0.0)?, or(4, 0.0)?)),
                "PV" => {
                    let (rate, times, each, after, start) = (n(0)?, n(1)?, n(2)?, or(3, 0.0)?, or(4, 0.0)?);
                    let grown = (1.0 + rate).powf(times);
                    number(if rate == 0.0 { -(after + each * times) } else { -(after + each * (1.0 + rate * start) * (grown - 1.0) / rate) / grown })
                }
                "NPER" => {
                    let (rate, each, now, after, start) = (n(0)?, n(1)?, n(2)?, or(3, 0.0)?, or(4, 0.0)?);
                    let more = each * (1.0 + rate * start) / rate;
                    number(if rate == 0.0 { -(now + after) / each } else { ((more - after) / (more + now)).ln() / (1.0 + rate).ln() })
                }
                "RATE" => {
                    let (times, each, now, after, start) = (n(0)?, n(1)?, n(2)?, or(3, 0.0)?, or(4, 0.0)?);
                    number(solve(or(5, 0.1)?, |rate| later(rate, times, each, now, start) - after)?)
                }
                "IPMT" | "PPMT" => {
                    let (rate, which, times, now, after, start) = (n(0)?, n(1)?, n(2)?, n(3)?, or(4, 0.0)?, or(5, 0.0)?);
                    good(which >= 1.0 && which <= times)?;
                    let each = payment(rate, times, now, after, start);
                    let mut interest = if start != 0.0 && which == 1.0 { 0.0 } else { later(rate, which - 1.0, each, now, start) * rate };
                    if start != 0.0 {
                        interest /= 1.0 + rate;
                    }
                    number(if name == "IPMT" { interest } else { each - interest })
                }
                "SLN" => number((n(0)? - n(1)?) / n(2)?),
                "EFFECT" => number((1.0 + n(0)? / n(1)?.trunc()).powf(n(1)?.trunc()) - 1.0),
                "NOMINAL" => number(((1.0 + n(0)?).powf(1.0 / n(1)?.trunc()) - 1.0) * n(1)?.trunc()),
                _ => return Ok(None),
            }))
        };
        match answer() {
            Ok(Some(value)) => Ok(Ok(value)),
            Ok(None) => Err(Unknown),
            Err(wrong) => Ok(Err(wrong)),
        }
    }
}

/// A number from nothing up to one, that nobody can guess.
fn chance() -> f64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    (RandomState::new().build_hasher().finish() >> 11) as f64 / (1_u64 << 53) as f64
}

fn two(sign: &Sign, left: &Value, right: &Value) -> Value {
    if let (Value::Error(wrong), _) | (_, Value::Error(wrong)) = (left, right) {
        return Value::Error(*wrong);
    }
    let sums = |what: fn(f64, f64) -> f64| match (left.as_number(), right.as_number()) {
        (Ok(left), Ok(right)) => number(what(left, right)),
        (Err(wrong), _) | (_, Err(wrong)) => Value::Error(wrong),
    };
    match sign {
        // What is left of 0.3 - 0.1 - 0.2 should be nothing.
        Sign::Add => sums(|a, b| if (a + b).abs() < a.abs() * 1e-15 { 0.0 } else { a + b }),
        Sign::Take => sums(|a, b| if (a - b).abs() < a.abs() * 1e-15 { 0.0 } else { a - b }),
        Sign::Times => sums(|a, b| a * b),
        Sign::Divide if right.as_number() == Ok(0.0) && left.as_number().is_ok() => Value::Error(Wrong::Divide),
        Sign::Divide => sums(|a, b| a / b),
        Sign::Power => sums(f64::powf),
        Sign::Join => match (left.as_text(), right.as_text()) {
            (Ok(left), Ok(right)) => text(format!("{left}{right}")),
            (Err(wrong), _) | (_, Err(wrong)) => Value::Error(wrong),
        },
        sign => {
            let order = left.order(right);
            Value::Is(match sign {
                Sign::Same => order == Ordering::Equal,
                Sign::Different => order != Ordering::Equal,
                Sign::Less => order == Ordering::Less,
                Sign::More => order == Ordering::Greater,
                Sign::LessOrSame => order != Ordering::Greater,
                _ => order != Ordering::Less,
            })
        }
    }
}

/// The part of a table that is in the brackets after its name.
pub fn table_part(part: &str, columns: &[String], area: [u32; 4], heads: u32, totals: u32, row: u32) -> Option<[u32; 4]> {
    let [top, left, bottom, _] = area;
    let mut found: Vec<u32> = Vec::new();
    let (mut from, mut to) = (top + heads, bottom - totals.min(bottom - top));
    let part = part.trim();
    let mut pieces: Vec<String> = Vec::new();
    if part.contains('[') {
        for piece in part.split('[').skip(1) {
            pieces.push(piece.split(']').next()?.to_owned());
        }
        if part.starts_with('@') {
            (from, to) = (row, row);
        }
    } else if let Some(rest) = part.strip_prefix('@') {
        (from, to) = (row, row);
        pieces.extend((!rest.is_empty()).then(|| rest.to_owned()));
    } else {
        pieces.extend((!part.is_empty()).then(|| part.to_owned()));
    }
    for piece in pieces {
        match piece.trim().to_lowercase().as_str() {
            "#all" => (from, to) = (top, bottom),
            "#data" => {}
            "#headers" => (from, to) = (top, top),
            "#totals" => (from, to) = (bottom, bottom),
            "#this row" => (from, to) = (row, row),
            name => {
                let name = name.replace('\'', "");
                found.push(columns.iter().position(|column| column.to_lowercase().replace('\'', "") == name)? as u32);
            }
        }
    }
    if from > to || from < top || to > bottom {
        return None;
    }
    let (first, last) = (found.iter().copied().min().unwrap_or(0), found.iter().copied().max().unwrap_or(area[3] - left));
    Some([from, left + first, to, left + last])
}

/// Whether an answer changes by itself, or uses places that are only known later.
pub fn is_restless(node: &Node) -> bool {
    let mut is = false;
    node.each_boxes(&mut |node| is |= matches!(node, Node::Call(name, _) if matches!(&**name, "TODAY" | "NOW" | "RAND" | "RANDBETWEEN" | "OFFSET" | "INDIRECT")));
    is
}

/// Reads a place that somebody asks to go to, such as "b7" or "Sheet2!A1".
pub fn place(words: &str, known: &dyn Known, here: usize) -> Option<Span> {
    let words = words.trim();
    let (sheet, spot) = match words.rsplit_once('!') {
        Some((name, spot)) => (known.sheet(name.trim_matches('\''))?, spot),
        None => (here, words),
    };
    let area = read_spot(spot).map(|spot| [spot.row, spot.column, spot.row, spot.column]).or_else(|| read_area(spot))?;
    Some(Span { sheet, area })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A1 to A5 hold 1 to 5, B has words, and C is empty but for a mistake in C9.
    struct Small;

    impl Known for Small {
        fn value(&self, _: usize, row: u32, column: u32) -> Value {
            match (column, row) {
                (0, 0..5) => Value::Number(f64::from(row) + 1.0),
                (1, 0..5) => text(["Tea", "Milk", "Bread", "tea", "Teacake"][row as usize]),
                (2, 8) => Value::Error(Wrong::Divide),
                _ => Value::Empty,
            }
        }
        fn sheet(&self, name: &str) -> Option<usize> {
            (name == "One").then_some(0)
        }
        fn used(&self, _: usize) -> (u32, u32) {
            (9, 3)
        }
        fn name(&self, name: &str, _: usize) -> Option<Rc<Node>> {
            (name == "Costs").then(|| read("A1:A5").map(Rc::new)).flatten()
        }
        fn part(&self, _: &str, part: &str, here: (usize, u32, u32)) -> Option<Span> {
            Some(Span { sheet: 0, area: table_part(part, &["Cost".into(), "What".into()], [0, 0, 4, 1], 1, 0, here.1)? })
        }
        fn from_1904(&self) -> bool {
            false
        }
        fn has_sum(&self, _: usize, _: u32, _: u32) -> bool {
            false
        }
    }

    fn sum(said: &str) -> String {
        let node = read(said).unwrap_or_else(|| panic!("can't read {said}"));
        match (Sums { known: &Small, here: (0, 2, 5), many: false }).answer(&node) {
            Ok(Value::Error(wrong)) => wrong.name().into(),
            Ok(value) => value.as_text().unwrap().to_string(),
            Err(Unknown) => "unknown".into(),
        }
    }

    #[test]
    fn sums_are_right() {
        for (said, answer) in [
            ("1+2*3^2", "19"),
            ("-2^2", "4"),
            ("10%*50", "5"),
            ("0.1+0.2=0.3", "TRUE"),
            ("\"a\"&1+1", "a2"),
            ("SUM(A1:A5)", "15"),
            ("SUM(A:A)", "15"),
            ("SUM(Costs,One!A1)", "16"),
            ("SUM(A1:C9)", "#DIV/0!"),
            ("AVERAGE(A1:B5)", "3"),
            ("AVERAGE(C1:C2)", "#DIV/0!"),
            ("COUNT(A1:B5)", "5"),
            ("COUNTA(A1:B9)", "10"),
            ("COUNTBLANK(A1:A9)", "4"),
            ("COUNTIF(B1:B5,\"tea*\")", "3"),
            ("COUNTIF(A1:A5,\">=3\")", "3"),
            ("COUNTIF(B1:B9,\"\")", "4"),
            ("SUMIF(B1:B5,\"tea\",A1:A5)", "5"),
            ("SUMIFS(A1:A5,B1:B5,\"<>Milk\",A1:A5,\"<5\")", "8"),
            ("AVERAGEIF(A1:A5,\">9\")", "#DIV/0!"),
            ("SUMPRODUCT((A1:A5>2)*A1:A5)", "12"),
            ("A1:A5*2", "6"),
            ("VLOOKUP(2.5,A1:B5,2)", "Milk"),
            ("VLOOKUP(9,A1:B5,2,FALSE)", "#N/A"),
            ("INDEX(A1:A5,MATCH(\"bread\",B1:B5,0))", "3"),
            ("XLOOKUP(\"Bread\",B1:B5,A1:A5)", "3"),
            ("XLOOKUP(\"None\",B1:B5,A1:A5,\"no\")", "no"),
            ("LOOKUP(3,A1:A5,B1:B5)", "Bread"),
            ("IF(A1>0,\"yes\",1/0)", "yes"),
            ("IFERROR(1/0,\"none\")", "none"),
            ("IFS(A1>5,1,TRUE,2)", "2"),
            ("SWITCH(2,1,\"a\",2,\"b\",\"c\")", "b"),
            ("AND(A1:A5)", "TRUE"),
            ("ROUND(2.345,2)", "2.35"),
            ("ROUND(-1.5,0)", "-2"),
            ("ROUNDUP(1.21,1)", "1.3"),
            ("ROUNDDOWN(0.29*100,0)", "29"),
            ("INT(-1.5)", "-2"),
            ("INT(1.5)", "1"),
            ("MOD(-3,5)", "2"),
            ("CEILING(7,5)", "10"),
            ("MEDIAN(A1:A4)", "2.5"),
            ("STDEV(A1:A5)", "1.58113883008419"),
            ("LARGE(A1:A5,2)", "4"),
            ("RANK(A4,A1:A5)", "2"),
            ("YEAR(DATE(2026,14,1))", "2027"),
            ("TEXT(DATE(2026,12,25),\"dddd d mmmm\")", "Friday 25 December"),
            ("WEEKDAY(DATE(2026,12,27),2)", "7"),
            ("EOMONTH(DATE(2024,1,31),1)-DATE(2024,2,29)", "0"),
            ("DATEDIF(DATE(1950,5,20),DATE(2026,5,19),\"Y\")", "75"),
            ("NETWORKDAYS(DATE(2026,12,21),DATE(2026,12,27))", "5"),
            ("WORKDAY(DATE(2026,12,25),1)-DATE(2026,12,28)", "0"),
            ("LEFT(\"Garden\",3)&MID(\"Garden\",4,9)", "Garden"),
            ("PROPER(\"peter o'neil\")", "Peter O'Neil"),
            ("SUBSTITUTE(\"a-b-c\",\"-\",\"+\",2)", "a-b+c"),
            ("SEARCH(\"B?E\",\"a bread\")", "3"),
            ("TEXTJOIN(\", \",TRUE,B1:B3,C1)", "Tea, Milk, Bread"),
            ("TRIM(\"  a   b \")", "a b"),
            ("ROUND(PMT(5%/12,60,-10000),2)", "188.71"),
            ("ROUND(FV(3%,10,-100,-1000),2)", "2490.3"),
            ("ROUND(RATE(60,-188.71,10000)*12,4)", "0.05"),
            ("ROUND(IRR({-100,60,60}),4)", "0.1307"),
            ("ROUND(NPV(10%,110,121),6)", "200"),
            ("SUM(OFFSET(A1,1,0,2))", "5"),
            ("INDIRECT(\"A\"&4)", "4"),
            ("SUM(T[Cost])", "14"),
            ("T[@Cost]", "3"),
            ("SUM({1,2;3,4})", "10"),
            ("ROMAN(4)", "unknown"),
            ("NOTAFUNCTION(1)+1", "unknown"),
            ("notaname", "#NAME?"),
            ("B1+1", "#VALUE!"),
            ("SUBTOTAL(9,A1:A5)", "15"),
            ("GCD(12,18)", "6"),
            ("LCM(4,6)", "12"),
            ("ISEVEN(4)", "TRUE"),
            ("ADDRESS(2,3)", "$C$2"),
        ] {
            assert_eq!(sum(said), answer, "{said}");
        }
    }
}
