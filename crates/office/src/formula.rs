//! The sums in a spreadsheet: reading what is written after an equals sign, and
//! moving it when rows and columns move.

use std::rc::Rc;

pub const MOST_ROWS: u32 = 1_048_576;
pub const MOST_COLUMNS: u32 = 16_384;

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Value {
    #[default]
    Empty,
    Number(f64),
    Text(Rc<str>),
    Is(bool),
    Error(Wrong),
}

/// Why there is no answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrong {
    Nothing,
    Divide,
    Value,
    Place,
    Name,
    Number,
    Missing,
    /// It uses its own answer.
    Circle,
}

impl Wrong {
    pub fn name(self) -> &'static str {
        match self {
            Self::Nothing => "#NULL!",
            Self::Divide => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Place => "#REF!",
            Self::Name => "#NAME?",
            Self::Number => "#NUM!",
            Self::Missing => "#N/A",
            Self::Circle => "#LOOP!",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        [Self::Nothing, Self::Divide, Self::Value, Self::Place, Self::Name, Self::Number, Self::Missing, Self::Circle].into_iter().find(|wrong| wrong.name().eq_ignore_ascii_case(name))
    }

    /// The same in words that help.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::Nothing => "The boxes in this sum do not meet",
            Self::Divide => "This sum divides by nothing",
            Self::Value => "This sum uses words where a number is needed",
            Self::Place => "This sum uses a box that is not there any more",
            Self::Name => "This sum has a word in it that I do not know",
            Self::Number => "This sum has no answer",
            Self::Missing => "What this sum looks for was not found",
            Self::Circle => "This sum uses its own answer, so it can't be worked out",
        }
    }
}

/// One box in a sum, and whether it stays when the sum is copied.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Spot {
    pub row: u32,
    pub column: u32,
    pub row_stays: bool,
    pub column_stays: bool,
}

/// A box, some boxes, whole columns or whole rows.
#[derive(Clone, PartialEq, Debug)]
pub struct Boxes {
    pub sheet: Option<Rc<str>>,
    pub from: Spot,
    pub to: Option<Spot>,
    pub all_rows: bool,
    pub all_columns: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Sign {
    Add,
    Take,
    Times,
    Divide,
    Power,
    Join,
    Same,
    Different,
    Less,
    More,
    LessOrSame,
    MoreOrSame,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Value(Value),
    Boxes(Boxes),
    Name(Rc<str>),
    /// Part of a table that has a name, and what is in its brackets.
    Part(Rc<str>, Rc<str>),
    Call(Rc<str>, Vec<Node>),
    Two(Sign, Box<Node>, Box<Node>),
    Minus(Box<Node>),
    Percent(Box<Node>),
    List(Vec<Vec<Value>>),
    /// From one place to another, where they have to be worked out first.
    Span(Box<Node>, Box<Node>),
    /// Nothing between two commas.
    Nothing,
}

#[derive(Clone, PartialEq, Debug)]
enum Token {
    Number(f64),
    Text(Rc<str>),
    Error(Wrong),
    Boxes(Boxes),
    Name(Rc<str>),
    Part(Rc<str>, Rc<str>),
    Call(Rc<str>),
    Sign(char),
    /// `<=`, `>=` and `<>`.
    Pair(char, char),
}

pub fn column_name(mut column: u32) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, char::from(b'A' + (column % 26) as u8));
        if column < 26 {
            return name;
        }
        column = column / 26 - 1;
    }
}

pub fn spot_name(row: u32, column: u32) -> String {
    format!("{}{}", column_name(column), row + 1)
}

fn column_of(letters: &str) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 || !letters.bytes().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let number = letters.bytes().fold(0, |sum, c| sum * 26 + u32::from(c.to_ascii_uppercase() - b'A') + 1) - 1;
    (number < MOST_COLUMNS).then_some(number)
}

/// "B7" or "$B$7".
pub fn read_spot(text: &str) -> Option<Spot> {
    let (column_stays, rest) = text.strip_prefix('$').map_or((false, text), |rest| (true, rest));
    let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (name, rest) = rest.split_at(letters);
    let (row_stays, digits) = rest.strip_prefix('$').map_or((false, rest), |rest| (true, rest));
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let row = digits.parse::<u32>().ok().filter(|row| *row <= MOST_ROWS)? - 1;
    Some(Spot { row, column: column_of(name)?, row_stays, column_stays })
}

/// "B2:C9" or "B2": the first row and column, and the last.
pub fn read_area(text: &str) -> Option<[u32; 4]> {
    let (from, to) = text.split_once(':').unwrap_or((text, text));
    if let (Some(from), Some(to)) = (read_spot(from), read_spot(to)) {
        return Some([from.row.min(to.row), from.column.min(to.column), from.row.max(to.row), from.column.max(to.column)]);
    }
    let bare = |text: &str| text.trim_start_matches('$').to_owned();
    let (from, to) = (bare(from), bare(to));
    if let (Some(from), Some(to)) = (column_of(&from), column_of(&to)) {
        return Some([0, from.min(to), MOST_ROWS - 1, from.max(to)]);
    }
    let (from, to) = (from.parse::<u32>().ok()?.checked_sub(1)?, to.parse::<u32>().ok()?.checked_sub(1)?);
    Some([from.min(to), 0, from.max(to), MOST_COLUMNS - 1])
}

pub fn area_name([top, left, bottom, right]: [u32; 4]) -> String {
    if (top, left) == (bottom, right) { spot_name(top, left) } else { format!("{}:{}", spot_name(top, left), spot_name(bottom, right)) }
}

impl Boxes {
    /// The first row and column, and the last.
    pub fn area(&self) -> [u32; 4] {
        let to = self.to.unwrap_or(self.from);
        let (a, b) = (self.from, to);
        [
            if self.all_rows { 0 } else { a.row.min(b.row) },
            if self.all_columns { 0 } else { a.column.min(b.column) },
            if self.all_rows { MOST_ROWS - 1 } else { a.row.max(b.row) },
            if self.all_columns { MOST_COLUMNS - 1 } else { a.column.max(b.column) },
        ]
    }

    fn write(&self, out: &mut String) {
        if let Some(sheet) = &self.sheet {
            out.push_str(&sheet_name(sheet));
            out.push('!');
        }
        let mut one = |spot: &Spot| {
            if !self.all_columns {
                out.push_str(if spot.column_stays { "$" } else { "" });
                out.push_str(&column_name(spot.column));
            }
            if !self.all_rows {
                out.push_str(if spot.row_stays { "$" } else { "" });
                out.push_str(&(spot.row + 1).to_string());
            }
        };
        one(&self.from);
        if let Some(to) = &self.to {
            out.push(':');
            let mut rest = String::new();
            std::mem::swap(out, &mut rest);
            let plain = Boxes { sheet: None, from: *to, to: None, ..self.clone() };
            plain.write(out);
            rest.push_str(out);
            *out = rest;
        }
    }
}

/// How the name of a sheet is written in a sum.
pub fn sheet_name(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') && !name.starts_with(|c: char| c.is_ascii_digit()) && read_spot(name).is_none() && !name.is_empty();
    if plain { name.into() } else { format!("'{}'", name.replace('\'', "''")) }
}

/// Takes a sum apart. Each piece comes with the text that it was written with.
fn pieces(text: &str) -> Option<Vec<(Token, String)>> {
    let letters: Vec<char> = text.chars().collect();
    let mut all: Vec<(Token, String)> = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        let from = at;
        let c = letters[at];
        let written = |to: usize| letters[from..to].iter().collect::<String>();
        if c.is_whitespace() {
            at += 1;
            // Kept with the piece before, so that nothing is lost.
            if let Some(last) = all.last_mut() {
                last.1.push(c);
            }
            continue;
        }
        let token = match c {
            '"' => {
                let mut said = String::new();
                at += 1;
                loop {
                    match (letters.get(at)?, letters.get(at + 1)) {
                        ('"', Some('"')) => {
                            said.push('"');
                            at += 2;
                        }
                        ('"', _) => break,
                        (c, _) => {
                            said.push(*c);
                            at += 1;
                        }
                    }
                }
                at += 1;
                Token::Text(said.into())
            }
            '#' => {
                while at < letters.len() && (letters[at].is_ascii_alphanumeric() || "#/!?".contains(letters[at])) {
                    at += 1;
                    if matches!(letters[at - 1], '!' | '?') || written(at).eq_ignore_ascii_case("#n/a") {
                        break;
                    }
                }
                Token::Error(Wrong::of(&written(at))?)
            }
            '0'..='9' | '.' => {
                // It could be whole rows, such as 2:4.
                let digits = letters[at..].iter().take_while(|c| c.is_ascii_digit()).count();
                if let Some(rows) = whole(&letters[at..], digits, false) {
                    at += rows.1;
                    Token::Boxes(rows.0)
                } else {
                    while at < letters.len() && (letters[at].is_ascii_digit() || letters[at] == '.') {
                        at += 1;
                    }
                    if matches!(letters.get(at), Some('e' | 'E')) {
                        let sign = usize::from(matches!(letters.get(at + 1), Some('+' | '-')));
                        if letters.get(at + 1 + sign).is_some_and(char::is_ascii_digit) {
                            at += 1 + sign;
                            while letters.get(at).is_some_and(char::is_ascii_digit) {
                                at += 1;
                            }
                        }
                    }
                    Token::Number(written(at).parse().ok()?)
                }
            }
            '<' | '>' if matches!((c, letters.get(at + 1)), ('<', Some('=' | '>')) | ('>', Some('='))) => {
                at += 2;
                Token::Pair(c, letters[at - 1])
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '<' | '>' | '(' | ')' | ',' | ';' | '%' | '{' | '}' | ':' | '@' => {
                at += 1;
                Token::Sign(c)
            }
            '×' | '÷' | '−' => {
                at += 1;
                Token::Sign(match c {
                    '×' => '*',
                    '÷' => '/',
                    _ => '-',
                })
            }
            '\'' => {
                let mut name = String::new();
                at += 1;
                loop {
                    match (letters.get(at)?, letters.get(at + 1)) {
                        ('\'', Some('\'')) => {
                            name.push('\'');
                            at += 2;
                        }
                        ('\'', _) => break,
                        (c, _) => {
                            name.push(*c);
                            at += 1;
                        }
                    }
                }
                at += 1;
                if letters.get(at) != Some(&'!') {
                    return None;
                }
                at += 1;
                let (token, used) = after_sheet(&letters[at..], name.into())?;
                at += used;
                token
            }
            c if c.is_alphabetic() || matches!(c, '_' | '\\' | '$' | '[') => {
                // A sheet in another file starts with a bracket.
                let mut inside = 0;
                while let Some(c) = letters.get(at) {
                    match c {
                        '[' if at == from => inside += 1,
                        ']' if inside > 0 => inside -= 1,
                        c if c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '$' | '?') || inside > 0 => {}
                        _ => break,
                    }
                    at += 1;
                }
                let word = written(at);
                match letters.get(at) {
                    Some('!') => {
                        at += 1;
                        let (token, used) = after_sheet(&letters[at..], word.into())?;
                        at += used;
                        token
                    }
                    Some('(') => {
                        at += 1;
                        Token::Call(word.to_uppercase().trim_start_matches("_XLFN.").trim_start_matches("_XLWS.").into())
                    }
                    Some('[') => {
                        let (mut deep, start) = (0, at + 1);
                        loop {
                            match letters.get(at)? {
                                '[' => deep += 1,
                                ']' => deep -= 1,
                                '\'' => at += 1,
                                _ => {}
                            }
                            at += 1;
                            if deep == 0 {
                                break;
                            }
                        }
                        Token::Part(word.into(), letters[start..at - 1].iter().collect::<String>().into())
                    }
                    _ => {
                        if let Some((boxes, used)) = boxes_at(&letters[from..], None) {
                            at = from + used;
                            Token::Boxes(boxes)
                        } else if word.contains('$') {
                            return None;
                        } else {
                            Token::Name(word.into())
                        }
                    }
                }
            }
            _ => return None,
        };
        all.push((token, letters[from..at].iter().collect()));
    }
    Some(all)
}

fn after_sheet(letters: &[char], sheet: Rc<str>) -> Option<(Token, usize)> {
    if let Some((boxes, used)) = boxes_at(letters, Some(sheet.clone())) {
        return Some((Token::Boxes(boxes), used));
    }
    let gone: String = letters.iter().take(5).collect();
    if gone.eq_ignore_ascii_case("#REF!") {
        return Some((Token::Error(Wrong::Place), 5));
    }
    let used = letters.iter().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.')).count();
    (used > 0).then(|| (Token::Name(letters[..used].iter().collect::<String>().into()), used))
}

/// Whole columns or rows, such as B:D or 2:4.
fn whole(letters: &[char], _: usize, columns: bool) -> Option<(Boxes, usize)> {
    let one = |letters: &[char]| {
        let stays = letters.first() == Some(&'$');
        let from = usize::from(stays);
        let used = letters[from.min(letters.len())..].iter().take_while(|c| if columns { c.is_ascii_alphabetic() } else { c.is_ascii_digit() }).count();
        let text: String = letters.get(from..from + used)?.iter().collect();
        let number = if columns { column_of(&text)? } else { text.parse::<u32>().ok().filter(|row| (1..=MOST_ROWS).contains(row))? - 1 };
        Some((if columns { Spot { column: number, column_stays: stays, ..Spot::default() } } else { Spot { row: number, row_stays: stays, ..Spot::default() } }, from + used))
    };
    let (from, used) = one(letters)?;
    if letters.get(used) != Some(&':') {
        return None;
    }
    let (to, more) = one(&letters[used + 1..])?;
    let end = used + 1 + more;
    if letters.get(end).is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '(' | '!' | '$' | '.')) {
        return None;
    }
    Some((Boxes { sheet: None, from, to: Some(to), all_rows: columns, all_columns: !columns }, end))
}

fn boxes_at(letters: &[char], sheet: Option<Rc<str>>) -> Option<(Boxes, usize)> {
    let one = |letters: &[char]| {
        let used = letters.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == '$').count();
        if letters.get(used).is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '(' | '.' | '[')) {
            return None;
        }
        Some((read_spot(&letters[..used].iter().collect::<String>())?, used))
    };
    if let Some((from, used)) = one(letters) {
        let mut boxes = Boxes { sheet, from, to: None, all_rows: false, all_columns: false };
        if letters.get(used) == Some(&':')
            && let Some((to, more)) = one(&letters[used + 1..])
        {
            boxes.to = Some(to);
            return Some((boxes, used + 1 + more));
        }
        return Some((boxes, used));
    }
    [true, false].into_iter().find_map(|columns| whole(letters, 0, columns)).map(|(boxes, used)| (Boxes { sheet, ..boxes }, used))
}

struct Reader {
    all: Vec<Token>,
    at: usize,
    deep: usize,
}

/// Reads a sum, without the equals sign in front.
pub fn read(text: &str) -> Option<Node> {
    let mut reader = Reader { all: pieces(text)?.into_iter().map(|(token, _)| token).collect(), at: 0, deep: 0 };
    let node = reader.compared()?;
    (reader.at == reader.all.len()).then_some(node)
}

impl Reader {
    fn sign(&mut self, signs: &str) -> Option<char> {
        match self.all.get(self.at) {
            Some(Token::Sign(c)) if signs.contains(*c) => {
                self.at += 1;
                Some(*c)
            }
            _ => None,
        }
    }

    fn compared(&mut self) -> Option<Node> {
        self.deep += 1;
        if self.deep > 200 {
            return None;
        }
        let mut left = self.joined()?;
        loop {
            let sign = match self.all.get(self.at) {
                Some(Token::Sign('=')) => Sign::Same,
                Some(Token::Sign('<')) => Sign::Less,
                Some(Token::Sign('>')) => Sign::More,
                Some(Token::Pair('<', '=')) => Sign::LessOrSame,
                Some(Token::Pair('>', _)) => Sign::MoreOrSame,
                Some(Token::Pair(..)) => Sign::Different,
                _ => break,
            };
            self.at += 1;
            left = Node::Two(sign, left.into(), self.joined()?.into());
        }
        self.deep -= 1;
        Some(left)
    }

    fn joined(&mut self) -> Option<Node> {
        let mut left = self.added()?;
        while self.sign("&").is_some() {
            left = Node::Two(Sign::Join, left.into(), self.added()?.into());
        }
        Some(left)
    }

    fn added(&mut self) -> Option<Node> {
        let mut left = self.multiplied()?;
        while let Some(sign) = self.sign("+-") {
            left = Node::Two(if sign == '+' { Sign::Add } else { Sign::Take }, left.into(), self.multiplied()?.into());
        }
        Some(left)
    }

    fn multiplied(&mut self) -> Option<Node> {
        let mut left = self.raised()?;
        while let Some(sign) = self.sign("*/") {
            left = Node::Two(if sign == '*' { Sign::Times } else { Sign::Divide }, left.into(), self.raised()?.into());
        }
        Some(left)
    }

    fn raised(&mut self) -> Option<Node> {
        let mut left = self.signed()?;
        while self.sign("^").is_some() {
            left = Node::Two(Sign::Power, left.into(), self.signed()?.into());
        }
        Some(left)
    }

    fn signed(&mut self) -> Option<Node> {
        let mut minus = false;
        while let Some(sign) = self.sign("+-@") {
            minus ^= sign == '-';
        }
        let mut node = self.single()?;
        while self.sign(":").is_some() {
            node = Node::Span(node.into(), self.single()?.into());
        }
        while self.sign("%").is_some() {
            node = Node::Percent(node.into());
        }
        Some(if minus { Node::Minus(node.into()) } else { node })
    }

    fn single(&mut self) -> Option<Node> {
        let token = self.all.get(self.at)?.clone();
        self.at += 1;
        Some(match token {
            Token::Number(number) => Node::Value(Value::Number(number)),
            Token::Text(text) => Node::Value(Value::Text(text)),
            Token::Error(wrong) => Node::Value(Value::Error(wrong)),
            Token::Boxes(boxes) => Node::Boxes(boxes),
            Token::Name(name) if name.eq_ignore_ascii_case("true") => Node::Value(Value::Is(true)),
            Token::Name(name) if name.eq_ignore_ascii_case("false") => Node::Value(Value::Is(false)),
            Token::Name(name) => Node::Name(name),
            Token::Part(table, part) => Node::Part(table, part),
            Token::Sign('(') => {
                let inside = self.compared()?;
                self.sign(")")?;
                inside
            }
            Token::Sign('{') => {
                let mut rows = vec![Vec::new()];
                loop {
                    let minus = self.sign("+-") == Some('-');
                    let value = match self.all.get(self.at)? {
                        Token::Number(number) => Value::Number(if minus { -number } else { *number }),
                        Token::Text(text) => Value::Text(text.clone()),
                        Token::Error(wrong) => Value::Error(*wrong),
                        Token::Name(name) => Value::Is(name.eq_ignore_ascii_case("true")),
                        _ => return None,
                    };
                    self.at += 1;
                    rows.last_mut()?.push(value);
                    match self.sign(",;}")? {
                        ',' => {}
                        ';' => rows.push(Vec::new()),
                        _ => break,
                    }
                }
                Node::List(rows)
            }
            Token::Call(name) => {
                let mut with = Vec::new();
                if self.sign(")").is_none() {
                    loop {
                        with.push(if matches!(self.all.get(self.at), Some(Token::Sign(',' | ')'))) { Node::Nothing } else { self.compared()? });
                        if self.sign(",)")? == ')' {
                            break;
                        }
                    }
                }
                Node::Call(name, with)
            }
            Token::Sign(_) | Token::Pair(..) => return None,
        })
    }
}

impl Node {
    /// Every place that this needs, as it is written.
    pub fn each_boxes(&self, what: &mut dyn FnMut(&Node)) {
        what(self);
        match self {
            Self::Call(_, with) => with.iter().for_each(|node| node.each_boxes(what)),
            Self::Two(_, left, right) | Self::Span(left, right) => {
                left.each_boxes(what);
                right.each_boxes(what);
            }
            Self::Minus(node) | Self::Percent(node) => node.each_boxes(what),
            _ => {}
        }
    }
}

/// The functions that files have to mark as newer than the first ones.
const NEWER: [&str; 24] = [
    "IFS", "SWITCH", "CONCAT", "TEXTJOIN", "MAXIFS", "MINIFS", "XLOOKUP", "XMATCH", "FILTER", "SORT", "SORTBY", "UNIQUE", "SEQUENCE", "RANDARRAY", "LET", "LAMBDA", "STDEV.S", "STDEV.P", "VAR.S", "VAR.P", "RANK.EQ", "PERCENTILE.INC", "QUARTILE.INC", "MODE.SNGL",
];
const NEWER_TOO: [&str; 9] = ["DAYS", "ISOWEEKNUM", "NUMBERVALUE", "UNICHAR", "UNICODE", "CEILING.MATH", "FLOOR.MATH", "IFNA", "XOR"];

/// Changes every place in a sum. Returns nothing if there is nothing to change.
fn with_boxes(text: &str, change: &mut dyn FnMut(&Boxes) -> Option<Boxes>) -> Option<String> {
    let mut out = String::new();
    let mut changed = false;
    for (token, written) in pieces(text)? {
        let Token::Boxes(boxes) = &token else {
            out.push_str(&written);
            continue;
        };
        match change(boxes) {
            Some(new) if new == *boxes => out.push_str(&written),
            Some(new) => {
                new.write(&mut out);
                changed = true;
            }
            None => {
                out.push_str("#REF!");
                changed = true;
            }
        }
        if changed {
            out.extend(written.chars().rev().take_while(|c| c.is_whitespace()));
        }
    }
    changed.then_some(out)
}

/// The same sum in another box, which is this far away.
pub fn copied(text: &str, down: i64, across: i64) -> String {
    let moved = |spot: &Spot, boxes: &Boxes| {
        let mut spot = *spot;
        if !spot.row_stays && !boxes.all_rows {
            spot.row = u32::try_from(i64::from(spot.row) + down).ok().filter(|row| *row < MOST_ROWS)?;
        }
        if !spot.column_stays && !boxes.all_columns {
            spot.column = u32::try_from(i64::from(spot.column) + across).ok().filter(|column| *column < MOST_COLUMNS)?;
        }
        Some(spot)
    };
    with_boxes(text, &mut |boxes| {
        let to = match &boxes.to {
            Some(to) => Some(moved(to, boxes)?),
            None => None,
        };
        Some(Boxes { from: moved(&boxes.from, boxes)?, to, ..boxes.clone() })
    })
    .unwrap_or_else(|| text.into())
}

/// Rows or columns that are put in or taken out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shift {
    pub rows: bool,
    pub at: u32,
    /// Fewer than none when they are taken out.
    pub by: i64,
}

impl Shift {
    /// Where a row or column is afterwards, or nothing if it is gone.
    pub fn one(&self, place: u32) -> Option<u32> {
        if place < self.at {
            return Some(place);
        }
        if self.by < 0 && i64::from(place) < i64::from(self.at) - self.by {
            return None;
        }
        u32::try_from(i64::from(place) + self.by).ok().filter(|place| *place < if self.rows { MOST_ROWS } else { MOST_COLUMNS })
    }

    /// The first and the last of some afterwards.
    pub fn both(&self, from: u32, to: u32) -> Option<(u32, u32)> {
        let end = |place: u32, last: bool| {
            self.one(place).or_else(|| if self.by > 0 { Some(if self.rows { MOST_ROWS } else { MOST_COLUMNS } - 1) } else if last { self.at.checked_sub(1) } else { Some(self.at) })
        };
        let (from, to) = (end(from, false)?, end(to, true)?);
        (from <= to).then_some((from, to))
    }

    pub fn area(&self, [top, left, bottom, right]: [u32; 4]) -> Option<[u32; 4]> {
        if self.rows { self.both(top, bottom).map(|(top, bottom)| [top, left, bottom, right]) } else { self.both(left, right).map(|(left, right)| [top, left, bottom, right]) }
    }
}

/// The same sum after rows or columns of a sheet have moved. `own` is whether
/// the sum is on that sheet.
pub fn shifted(text: &str, shift: Shift, sheet: &str, own: bool) -> Option<String> {
    with_boxes(text, &mut |boxes| {
        let here = boxes.sheet.as_ref().map_or(own, |name| name.eq_ignore_ascii_case(sheet));
        if !here || if shift.rows { boxes.all_rows } else { boxes.all_columns } {
            return Some(boxes.clone());
        }
        let mut new = boxes.clone();
        let place = |spot: &mut Spot, to: u32| if shift.rows { spot.row = to } else { spot.column = to };
        let of = |spot: &Spot| if shift.rows { spot.row } else { spot.column };
        match &mut new.to {
            None => {
                let to = shift.one(of(&new.from))?;
                place(&mut new.from, to);
            }
            Some(last) => {
                let turned = of(last) < of(&new.from);
                let (from, to) = shift.both(of(&new.from).min(of(last)), of(&new.from).max(of(last)))?;
                let (from, to) = if turned { (to, from) } else { (from, to) };
                place(&mut new.from, from);
                place(last, to);
            }
        }
        Some(new)
    })
}

/// The same sum after a sheet has a new name, or none at all when it is gone.
pub fn renamed(text: &str, old: &str, new: Option<&str>) -> Option<String> {
    with_boxes(text, &mut |boxes| match &boxes.sheet {
        Some(name) if name.eq_ignore_ascii_case(old) => new.map(|new| Boxes { sheet: Some(new.into()), ..boxes.clone() }),
        _ => Some(boxes.clone()),
    })
}

/// A sum the way it is shown: without the marks that files need.
pub fn shown(text: &str) -> String {
    text.replace("_xlfn._xlws.", "").replace("_xlfn.", "")
}

/// A sum somebody typed, the way files have it. Nothing if it can't be read.
pub fn tidy(text: &str) -> Option<String> {
    // The last brackets are easy to forget.
    let mut open = 0_i32;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => open += 1,
            ')' if !quoted => open -= 1,
            _ => {}
        }
    }
    let text = format!("{}{}", text.trim_end(), ")".repeat(open.clamp(0, 50) as usize));
    read(&text)?;
    let mut out = String::new();
    for (token, written) in pieces(&text)? {
        match &token {
            Token::Call(name) => {
                if NEWER.contains(&&**name) || NEWER_TOO.contains(&&**name) {
                    out.push_str("_xlfn.");
                }
                if matches!(&**name, "FILTER" | "SORT") {
                    out.push_str("_xlws.");
                }
                out.push_str(name);
                out.push('(');
            }
            Token::Boxes(boxes) => boxes.write(&mut out),
            Token::Sign(c) => out.push(*c),
            _ => out.push_str(written.trim_end()),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_have_names() {
        assert_eq!([0, 25, 26, 701, 702, 16_383].map(column_name), ["A", "Z", "AA", "ZZ", "AAA", "XFD"]);
        assert_eq!(read_spot("$xfd$1048576"), Some(Spot { row: MOST_ROWS - 1, column: MOST_COLUMNS - 1, row_stays: true, column_stays: true }));
        assert!(["A0", "XFE1", "A1048577", "1A", "A", "LOG10X"].iter().all(|name| read_spot(name).is_none()));
        assert_eq!(read_area("B9:A2"), Some([1, 0, 8, 1]));
        assert_eq!(read_area("B:C"), Some([0, 1, MOST_ROWS - 1, 2]));
    }

    #[test]
    fn sums_move_with_what_they_use() {
        assert_eq!(copied("SUM(A1:$B$2)*C3 + LOG10(D1)&\"A1\"", 2, 1), "SUM(B3:$B$2)*D5 + LOG10(E3)&\"A1\"");
        assert_eq!(copied("A1", -1, 0), "#REF!");
        assert_eq!(copied("SUM(A:A)+'My sheet'!B2", 1, 1), "SUM(B:B)+'My sheet'!C3");
        let put_in = Shift { rows: true, at: 2, by: 1 };
        assert_eq!(shifted("SUM(A1:A5)+A2+Other!A9", put_in, "Sheet1", true).as_deref(), Some("SUM(A1:A6)+A2+Other!A9"));
        assert_eq!(shifted("A1", put_in, "Sheet1", true), None);
        let taken = Shift { rows: true, at: 1, by: -2 };
        assert_eq!(shifted("SUM(A1:A5)+A2+SUM(A2:A3)", taken, "S", true).as_deref(), Some("SUM(A1:A3)+#REF!+SUM(#REF!)"));
        assert_eq!(renamed("Old!A1+B2", "old", Some("New one")).as_deref(), Some("'New one'!A1+B2"));
        assert_eq!(renamed("Old!A1+B2", "Old", None).as_deref(), Some("#REF!+B2"));
    }

    #[test]
    fn what_people_type_is_tidied() {
        assert_eq!(tidy("sum(a1:a3").as_deref(), Some("SUM(A1:A3)"));
        assert_eq!(tidy("ifs(a1>2, \"yes\")").as_deref(), Some("_xlfn.IFS(A1>2,\"yes\")"));
        assert_eq!(tidy("a1×2").as_deref(), Some("A1*2"));
        assert_eq!(["a1+", "1 2", "\"open", "sum(+"].map(tidy), [None, None, None, None]);
        // Nothing to add up is still a sum.
        assert_eq!(tidy("sum(").as_deref(), Some("SUM()"));
    }
}
