//! A spreadsheet that is open: the boxes on the screen, and all that can be done
//! with them.

use crate::{
    book::{Book, Cell, Restyle, Sheet, Style as Looks},
    calc::{Spot, work_out},
    canvas::{Area, BLACK, Canvas, Colour, Paper, Picture, Screen, WHITE},
    chart,
    editor::{Editor, Told},
    formula::{self, MOST_COLUMNS, MOST_ROWS, Node, Shift, Value, area_name, column_name, spot_name},
    numbers,
    pack::{Pack, Trouble},
    rules::Rules,
    sums::{self, Known},
    text::{self, Align, LINE, Letter, Look, Row, Shape, Style},
    xml::Element,
};
use companion_core::office::{Act, Move, Now, Show, Side, Sum};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

const GRID: Colour = [212, 212, 212];
/// Between the edge of a box and what is in it.
const ROOM: f64 = 2.5;

/// Where columns or rows start.
#[derive(Clone, Default)]
struct Axis {
    /// One more than there are of them, so the last is where they end.
    starts: Vec<f64>,
    usual: f64,
}

impl Axis {
    fn new(sizes: impl Iterator<Item = f64>, usual: f64) -> Self {
        let mut starts = vec![0.0];
        let mut at = 0.0;
        starts.extend(sizes.map(|size| {
            at += size;
            at
        }));
        Self { starts, usual }
    }

    fn start(&self, index: u32) -> f64 {
        let last = self.starts.len() - 1;
        self.starts.get(index as usize).copied().unwrap_or_else(|| self.starts[last] + (index as usize - last) as f64 * self.usual)
    }

    fn size(&self, index: u32) -> f64 {
        self.start(index + 1) - self.start(index)
    }

    fn at(&self, place: f64, most: u32) -> u32 {
        let last = self.starts.len() - 1;
        let index = if place >= self.starts[last] { last + ((place - self.starts[last]) / self.usual.max(1.0)) as usize } else { self.starts.partition_point(|start| *start <= place).saturating_sub(1) };
        (index as u32).min(most - 1)
    }

    /// Sizes, each with the last that has it.
    fn runs(&self, most: u32) -> Vec<(f64, u32)> {
        let mut runs: Vec<(f64, u32)> = Vec::new();
        for (index, pair) in self.starts.windows(2).enumerate() {
            let size = pair[1] - pair[0];
            match runs.last_mut() {
                Some((same, last)) if (*same - size).abs() < 0.01 => *last = index as u32,
                _ => runs.push((size, index as u32)),
            }
        }
        runs.push((self.usual, most - 1));
        runs
    }
}

/// What is being typed in a box, before it is put there.
#[derive(Clone)]
struct Typing {
    text: Vec<char>,
    at: usize,
    /// The arrows go along the letters, and not to the next box.
    inside: bool,
    /// Where the place starts that was put in by pointing at a box.
    pointed: Option<(usize, (u32, u32))>,
}

struct Kept {
    sheets: Vec<Rc<Sheet>>,
    root: Rc<Element>,
    at: usize,
    head: (u32, u32),
}

/// What was copied, so that sums can be put in somewhere else too.
struct Clip {
    text: String,
    from: (u32, u32),
    cells: Vec<Vec<Cell>>,
}

pub struct Sheets {
    book: Book,
    at: usize,
    head: (u32, u32),
    tail: (u32, u32),
    typing: Option<Typing>,
    /// The column where Tab was first pressed, which Enter goes back to.
    tab_from: Option<u32>,
    before: Vec<Kept>,
    after: Vec<Kept>,
    columns: Axis,
    rows: Axis,
    rules: Rules,
    clip: RefCell<Option<Clip>>,
    /// What to say about the last thing that was done.
    said: String,
    pictures: RefCell<HashMap<(Rc<str>, String), Option<Rc<Picture>>>>,
    /// How wide a number is, which columns are measured in.
    digit: f64,
}

fn letters(text: &str, look: &Look) -> Vec<Letter> {
    let style = Rc::new(Style { raw: Element::default(), inside: None, look: look.clone(), thing: None });
    text.chars().map(|c| Letter { c, style: style.clone() }).collect()
}

fn lines(text: &str, look: &Look, wide: f64, align: Align) -> (Vec<Letter>, Shape, Vec<Row>) {
    let all = letters(text, look);
    let shape = Shape { align, ..Shape::default() };
    let rows = text::rows(&all, look, &shape, &mut |_, _| (0.0, wide));
    (all, shape, rows)
}

impl Sheets {
    pub fn new() -> Self {
        Self::with(Book::new())
    }

    pub fn from_pack(pack: Pack) -> Result<Self, Trouble> {
        Ok(Self::with(Book::read(pack)?))
    }

    fn with(mut book: Book) -> Self {
        // Those that have no answer yet, and those about today.
        work_out(&mut book, Some(&HashSet::new()));
        let at = book.first_shown();
        let look = book.styles.get(0).look.clone();
        let digit = (text::measure("0", &look) / 0.75).round().max(1.0);
        let mut own = Self {
            book,
            at,
            head: (0, 0),
            tail: (0, 0),
            typing: None,
            tab_from: None,
            before: Vec::new(),
            after: Vec::new(),
            columns: Axis::default(),
            rows: Axis::default(),
            rules: Rules::default(),
            clip: RefCell::default(),
            said: String::new(),
            pictures: RefCell::default(),
            digit,
        };
        own.set_out();
        own.make_all_room();
        own
    }

    /// Numbers in columns that nobody gave a width are always seen as numbers.
    fn make_all_room(&mut self) {
        let mut needs: HashMap<u32, f64> = HashMap::new();
        let sheet = self.sheet();
        for (row, line) in sheet.lines.iter().take(3000) {
            for (column, cell) in line.cells.iter().filter(|(_, cell)| matches!(cell.value, Value::Number(_))) {
                if sheet.column(*column).is_some_and(|run| run.width.is_some() || run.hidden) || sheet.merge_at(*row, *column).is_some() {
                    continue;
                }
                let style = self.book.styles.get(cell.style);
                if !style.format.eq_ignore_ascii_case("general") {
                    let need = text::measure(&self.shown(cell, &style).0, &style.look) + ROOM * 2.0 + 1.0;
                    let most = needs.entry(*column).or_default();
                    *most = most.max(need);
                }
            }
        }
        for (column, need) in needs {
            if need > self.columns.size(column) {
                self.widen(column, need);
            }
        }
    }

    fn sheet(&self) -> &Sheet {
        &self.book.sheets[self.at]
    }

    fn sheet_mut(&mut self) -> &mut Sheet {
        Rc::make_mut(&mut self.book.sheets[self.at])
    }

    fn wide(&self, letters: f64) -> f64 {
        ((256.0 * letters + (128.0 / self.digit).trunc()) / 256.0 * self.digit).trunc() * 0.75
    }

    fn axes(&self, sheet: &Sheet) -> (Axis, Axis) {
        let last = sheet.columns.last().map_or(0, |run| if run.to >= MOST_COLUMNS - 1 { run.from + 1 } else { run.to + 1 });
        let usual = sheet.columns.last().filter(|run| run.to >= MOST_COLUMNS - 1).and_then(|run| run.width).unwrap_or(sheet.usual_width);
        let columns = Axis::new((0..last).map(|column| sheet.column(column).map_or(self.wide(sheet.usual_width), |run| if run.hidden { 0.0 } else { self.wide(run.width.unwrap_or(sheet.usual_width)) })), self.wide(usual));
        let last = sheet.lines.keys().next_back().map_or(0, |last| last + 1);
        let rows = Axis::new(
            (0..last).map(|row| match sheet.lines.get(&row) {
                None => sheet.usual_height,
                Some(line) if line.hidden => 0.0,
                Some(line) => line.height.unwrap_or_else(|| self.fitted(sheet, &columns, row)),
            }),
            sheet.usual_height,
        );
        (columns, rows)
    }

    /// Works out where everything is.
    fn set_out(&mut self) {
        (self.columns, self.rows) = self.axes(self.sheet());
        self.rules = Rules::read(&self.sheet().root, &self.book);
    }

    /// How tall a row has to be for what is in it.
    fn fitted(&self, sheet: &Sheet, columns: &Axis, row: u32) -> f64 {
        let mut tall = sheet.usual_height;
        let Some(line) = sheet.lines.get(&row) else { return tall };
        for (column, cell) in &line.cells {
            if cell.is_empty() || sheet.merge_at(row, *column).is_some() {
                continue;
            }
            let style = self.book.styles.get(cell.style);
            let (above, below) = style.look.height();
            let mut need = above + below + 1.5;
            if let Value::Text(said) = &cell.value
                && style.wrap
            {
                need = lines(said, &style.look, (columns.size(*column) - ROOM * 2.0).max(4.0), Align::Left).2.iter().map(|row| row.height).sum::<f64>() + 1.5;
            }
            // Only when it would be cut off.
            if need > tall + 1.5 {
                tall = need;
            }
        }
        tall.min(409.0)
    }

    fn keep(&mut self) {
        self.after.clear();
        self.before.push(self.kept());
        if self.before.len() > 200 {
            self.before.remove(0);
        }
    }

    fn kept(&self) -> Kept {
        Kept { sheets: self.book.sheets.clone(), root: self.book.root.clone(), at: self.at, head: self.head }
    }

    fn put_back(&mut self, kept: Kept) {
        self.book.sheets = kept.sheets;
        self.book.root = kept.root;
        self.at = kept.at.min(self.book.sheets.len() - 1);
        (self.head, self.tail) = (kept.head, kept.head);
        self.set_out();
    }

    /// The first row and column that are marked, and the last.
    fn area(&self) -> [u32; 4] {
        let (a, b) = (self.head, self.tail);
        let mut area = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        // All of every box that was made of several.
        loop {
            let before = area;
            for [top, left, bottom, right] in &self.sheet().merges {
                if *top <= area[2] && area[0] <= *bottom && *left <= area[3] && area[1] <= *right {
                    area = [area[0].min(*top), area[1].min(*left), area[2].max(*bottom), area[3].max(*right)];
                }
            }
            if area == before {
                return area;
            }
        }
    }

    /// Whether more than one box is marked.
    fn several(&self) -> bool {
        let area = self.area();
        (area[0], area[1]) != (area[2], area[3]) && self.sheet().merge_at(self.head.0, self.head.1) != Some(area)
    }

    /// The marked boxes that can have something in them.
    fn used_area(&self) -> [u32; 4] {
        let [top, left, bottom, right] = self.area();
        let (rows, columns) = self.sheet().used();
        [top, left, bottom.min(rows.max(top + 1) - 1), right.min(columns.max(left + 1) - 1)]
    }

    fn place_of(&self, [top, left, bottom, right]: [u32; 4]) -> Area {
        let (x, y) = (self.columns.start(left), self.rows.start(top));
        [x, y, self.columns.start(right + 1) - x, self.rows.start(bottom + 1) - y]
    }

    fn cell_area(&self, (row, column): (u32, u32)) -> Area {
        self.place_of(self.sheet().merge_at(row, column).unwrap_or([row, column, row, column]))
    }

    /// What a box shows, and the colour that it asks for.
    fn shown(&self, cell: &Cell, style: &Looks) -> (String, Option<Colour>) {
        match &cell.value {
            Value::Empty => (String::new(), None),
            Value::Number(number) => {
                let (text, red) = numbers::written(*number, &style.format, self.book.from_1904());
                (text, red.then_some([192, 0, 0]))
            }
            Value::Text(text) => (text.to_string(), None),
            Value::Is(is) => (if *is { "TRUE" } else { "FALSE" }.into(), None),
            Value::Error(wrong) => (wrong.name().into(), None),
        }
    }

    fn shown_at(&self, sheet: usize, row: u32, column: u32) -> String {
        self.book.sheets[sheet].cell(row, column).map(|cell| self.shown(cell, &self.book.styles.get(cell.style)).0).unwrap_or_default()
    }

    /// What is in a box the way that it can be typed again.
    fn holds(&self, row: u32, column: u32) -> String {
        let Some(cell) = self.sheet().cell(row, column) else { return String::new() };
        if let Some(sum) = &cell.sum {
            return format!("={}", formula::shown(&sum.text));
        }
        match &cell.value {
            Value::Number(number) => {
                let format = &self.book.styles.get(cell.style).format;
                if numbers::is_date(format) {
                    let whole = number.fract() == 0.0;
                    let format = if whole { "dd/mm/yyyy" } else if *number < 1.0 { "hh:mm:ss" } else { "dd/mm/yyyy hh:mm" };
                    numbers::written(*number, format, self.book.from_1904()).0
                } else if format.contains('%') {
                    format!("{}%", numbers::plain(number * 100.0))
                } else {
                    numbers::plain(*number)
                }
            }
            // So that it stays words when it is put back.
            Value::Text(text) if numbers::meant(text).is_some() && &*self.book.styles.get(cell.style).format != "@" => format!("'{text}"),
            _ => self.shown(cell, &self.book.styles.get(cell.style)).0,
        }
    }

    /// Puts what was typed in a box, and works out everything that uses it.
    fn put_in(&mut self, (row, column): (u32, u32), typed: &str) {
        if self.sheet().lines.get(&row).and_then(|line| line.cells.get(&column)).and_then(|cell| cell.sum.as_ref()).is_some_and(|sum| sum.spread.is_some_and(|area| (area[0], area[1]) != (area[2], area[3]))) {
            // Its other boxes would stay behind without it.
            let area = self.sheet().cell(row, column).and_then(|cell| cell.sum.as_ref()).and_then(|sum| sum.spread).unwrap_or_default();
            for row in area[0]..=area[2] {
                for column in area[1]..=area[3] {
                    self.sheet_mut().cell_mut(row, column).put(Value::Empty);
                }
            }
        }
        let style = self.sheet().style(row, column);
        let format = self.book.styles.get(style).format.clone();
        let is_plain = format.eq_ignore_ascii_case("general");
        let mut new_format = None;
        let mut sum = None;
        let value = if typed.trim().is_empty() {
            Value::Empty
        } else if let Some(said) = typed.trim_start().strip_prefix('=').filter(|said| !said.trim().is_empty()) {
            match formula::tidy(said) {
                Some(text) => {
                    let made = crate::book::Sum::new(&text);
                    if is_plain {
                        new_format = made.node.as_ref().and_then(|node| self.format_of(node));
                    }
                    sum = Some(Rc::new(made));
                    Value::Empty
                }
                None => {
                    self.said = "I can't read that sum. Please look at it again.".into();
                    Value::Text(typed.into())
                }
            }
        } else if let Some(words) = typed.strip_prefix('\'') {
            Value::Text(words.into())
        } else if &*format == "@" {
            Value::Text(typed.into())
        } else if typed.eq_ignore_ascii_case("true") || typed.eq_ignore_ascii_case("false") {
            Value::Is(typed.eq_ignore_ascii_case("true"))
        } else {
            match numbers::meant(typed) {
                Some((number, None)) if format.contains('%') => Value::Number(number / 100.0),
                Some((number, own)) => {
                    let differs = own.is_some_and(|own| numbers::is_date(own) != numbers::is_date(&format));
                    new_format = own.filter(|_| is_plain || differs).map(str::to_owned);
                    Value::Number(number)
                }
                None => Value::Text(typed.into()),
            }
        };
        let cell = self.sheet_mut().cell_mut(row, column);
        cell.put(value);
        cell.sum = sum;
        if let Some(format) = new_format {
            let style = self.book.styles.with(style, &Restyle::Format(format));
            self.sheet_mut().cell_mut(row, column).style = style;
        }
        self.changed(&[(row, column)]);
        self.make_room((row, column));
    }

    /// A sum looks like the numbers it is made of.
    fn format_of(&self, node: &Node) -> Option<String> {
        let mut found = None;
        let mut counts = false;
        node.each_boxes(&mut |node| match node {
            Node::Boxes(boxes) if found.is_none() => {
                let sheet = boxes.sheet.as_ref().map_or(Some(self.at), |name| self.book.sheet(name));
                let [top, left, bottom, right] = boxes.area();
                let sheet = sheet.and_then(|sheet| self.book.sheets.get(sheet));
                found = sheet.and_then(|sheet| {
                    let cell = sheet.lines.range(top..=bottom.min(top + 200)).find_map(|(_, line)| line.cells.range(left..=right).map(|(_, cell)| cell).find(|cell| matches!(cell.value, Value::Number(_))))?;
                    let format = self.book.styles.get(cell.style).format.clone();
                    (!format.eq_ignore_ascii_case("general")).then(|| format.to_string())
                });
            }
            Node::Call(name, _) => counts |= matches!(&**name, "COUNT" | "COUNTA" | "COUNTIF" | "COUNTIFS" | "COUNTBLANK" | "YEAR" | "MONTH" | "DAY" | "DATEDIF" | "DAYS" | "WEEKDAY" | "TEXT" | "ROW" | "COLUMN" | "MATCH" | "IF" | "IFS" | "TODAY" | "DATE"),
            // One date from another is a number of days.
            Node::Two(formula::Sign::Take, _, right) => right.each_boxes(&mut |node| counts |= matches!(node, Node::Boxes(_))),
            Node::Two(..) => counts |= matches!(node, Node::Two(formula::Sign::Divide | formula::Sign::Same | formula::Sign::Less | formula::Sign::More | formula::Sign::Join, ..)),
            _ => {}
        });
        found.filter(|format: &String| !counts || !numbers::is_date(format) && matches!(node, Node::Two(formula::Sign::Take, ..)))
    }

    /// After some boxes have something else in them.
    fn changed(&mut self, spots: &[(u32, u32)]) {
        let changed: HashSet<Spot> = spots.iter().map(|(row, column)| (self.at, *row, *column)).collect();
        work_out(&mut self.book, Some(&changed));
        let rows: HashSet<u32> = spots.iter().map(|(row, _)| *row).collect();
        for row in rows {
            self.fit_row(row);
        }
        self.set_out();
    }

    fn fit_row(&mut self, row: u32) {
        let sheet = self.sheet();
        let Some(line) = sheet.lines.get(&row).filter(|line| !line.fixed && !line.hidden) else { return };
        let tall = self.fitted(sheet, &self.columns, row);
        let new = (tall > sheet.usual_height).then_some(tall);
        if line.height != new && (new.is_some() || line.height.is_some_and(|old| old > sheet.usual_height)) {
            self.sheet_mut().line_mut(row).height = new;
        }
    }

    /// A number that does not fit would only show as marks, and words are cut off
    /// when there is something beside them.
    fn make_room(&mut self, (row, column): (u32, u32)) {
        for column in column.saturating_sub(1)..=column {
            let sheet = self.sheet();
            let full = |column: u32| sheet.cell(row, column).is_some_and(|cell| !cell.is_empty());
            let own_width = sheet.column(column).is_some_and(|run| run.width.is_some_and(|width| (width - sheet.usual_width).abs() > 0.01) || run.hidden);
            let Some(cell) = sheet.cell(row, column).filter(|cell| matches!(cell.value, Value::Text(_)) && full(column + 1) && !own_width) else { continue };
            let style = self.book.styles.get(cell.style);
            let need = text::measure(&self.shown(cell, &style).0, &style.look) + ROOM * 2.0 + 2.0;
            if !style.wrap && need > self.columns.size(column) && sheet.merge_at(row, column).is_none() {
                self.widen(column, need.min(260.0));
            }
        }
        let sheet = self.sheet();
        let Some(cell) = sheet.cell(row, column).filter(|cell| matches!(cell.value, Value::Number(_))) else { return };
        if sheet.merge_at(row, column).is_some() {
            return;
        }
        let style = self.book.styles.get(cell.style);
        let need = text::measure(&self.shown(cell, &style).0, &style.look) + ROOM * 2.0 + 1.0;
        if need > self.columns.size(column) && self.columns.size(column) > 0.0 && !style.wrap {
            self.widen(column, need);
        }
    }

    fn widen(&mut self, column: u32, points: f64) {
        let letters = ((points / 0.75).ceil() / self.digit * 100.0).ceil() / 100.0;
        self.sheet_mut().change_column(column, |run| {
            run.width = Some(letters.clamp(1.0, 200.0));
            run.hidden = false;
        });
        self.set_out();
    }

    fn fit_column(&mut self, column: u32) {
        let mut wide: f64 = 0.0;
        for (row, line) in &self.sheet().lines {
            let Some(cell) = line.cells.get(&column).filter(|cell| !cell.is_empty()) else { continue };
            if self.sheet().merge_at(*row, column).is_some() {
                continue;
            }
            let style = self.book.styles.get(cell.style);
            if !style.wrap {
                let said = self.shown(cell, &style).0;
                wide = said.split('\n').map(|line| text::measure(line, &style.look)).fold(wide, f64::max);
            }
        }
        let usual = self.wide(self.sheet().usual_width);
        self.widen(column, if wide > 0.0 { (wide + ROOM * 2.0 + 3.0).clamp(24.0, 420.0) } else { usual });
    }

    /// Ends what is being typed and puts it in its box.
    fn finish(&mut self) -> bool {
        let Some(typing) = self.typing.take() else { return false };
        let text: String = typing.text.into_iter().collect();
        let head = self.sheet().merge_at(self.head.0, self.head.1).map_or(self.head, |area| (area[0], area[1]));
        if text == self.holds(head.0, head.1) {
            return false;
        }
        self.keep();
        self.put_in(head, &text);
        true
    }

    fn go_to(&mut self, (row, column): (u32, u32), marking: bool) {
        let (row, column) = (row.min(MOST_ROWS - 1), column.min(MOST_COLUMNS - 1));
        self.head = if marking { (row, column) } else { self.sheet().merge_at(row, column).map_or((row, column), |area| (area[0], area[1])) };
        if !marking {
            self.tail = self.head;
        }
    }

    /// The next box that way which can be seen.
    fn step(&self, (row, column): (u32, u32), down: i64, across: i64) -> (u32, u32) {
        let area = self.sheet().merge_at(row, column).unwrap_or([row, column, row, column]);
        let (mut row, mut column) = (row, column);
        loop {
            let next = if down != 0 {
                let from = if down > 0 { area[2].max(row) } else { area[0].min(row) };
                (u32::try_from(i64::from(from) + down).ok(), Some(column))
            } else {
                let from = if across > 0 { area[3].max(column) } else { area[1].min(column) };
                (Some(row), u32::try_from(i64::from(from) + across).ok())
            };
            let (Some(new_row), Some(new_column)) = next else { return self.head };
            if new_row >= MOST_ROWS || new_column >= MOST_COLUMNS {
                return self.head;
            }
            (row, column) = (new_row, new_column);
            if self.rows.size(row) > 0.0 && self.columns.size(column) > 0.0 {
                return (row, column);
            }
        }
    }

    /// To the end of what is filled in, or to where something starts again.
    fn jump(&self, down: i64, across: i64) -> (u32, u32) {
        let sheet = self.sheet();
        let is_full = |(row, column): (u32, u32)| sheet.cell(row, column).is_some_and(|cell| !cell.is_empty());
        let (rows, columns) = sheet.used();
        let end = |(row, column): (u32, u32)| (down > 0 && row + 1 >= rows) || (down < 0 && row == 0) || (across > 0 && column + 1 >= columns) || (across < 0 && column == 0);
        let next = |(row, column): (u32, u32)| ((i64::from(row) + down).max(0) as u32, (i64::from(column) + across).max(0) as u32);
        let mut at = self.head;
        if end(at) {
            return at;
        }
        let along = is_full(at) && is_full(next(at));
        loop {
            let to = next(at);
            if along && !is_full(to) {
                return at;
            }
            at = to;
            if end(at) || !along && is_full(at) {
                return at;
            }
        }
    }

    /// The boxes around this one that have something in them.
    fn block(&self, (row, column): (u32, u32)) -> [u32; 4] {
        let sheet = self.sheet();
        let any = |[top, left, bottom, right]: [u32; 4]| sheet.lines.range(top..=bottom).any(|(_, line)| line.cells.range(left..=right).any(|(_, cell)| !cell.is_empty()));
        let mut area = [row, column, row, column];
        loop {
            let before = area;
            let [top, left, bottom, right] = area;
            let wide = [left.saturating_sub(1), right + 1];
            if top > 0 && any([top - 1, wide[0], top - 1, wide[1]]) {
                area[0] -= 1;
            }
            if any([bottom + 1, wide[0], bottom + 1, wide[1]]) {
                area[2] += 1;
            }
            if left > 0 && any([area[0], left - 1, area[2], left - 1]) {
                area[1] -= 1;
            }
            if any([area[0], right + 1, area[2], right + 1]) {
                area[3] += 1;
            }
            if area == before {
                return area;
            }
        }
    }

    /// The words at the top of its column and at the start of its row.
    fn names(&self, (row, column): (u32, u32)) -> (String, String) {
        let sheet = self.sheet();
        let words = |row: u32, column: u32| match sheet.cell(row, column).filter(|cell| cell.sum.is_none()).map(|cell| &cell.value) {
            Some(Value::Text(text)) if !text.trim().is_empty() => Some(text.trim().replace('\n', " ")),
            _ => None,
        };
        let full = |row: u32, column: u32| sheet.cell(row, column).is_some_and(|cell| !cell.is_empty());
        let mut top = String::new();
        // Up to the first empty box, past the numbers.
        for above in (row.saturating_sub(2000)..row).rev() {
            if let Some(said) = words(above, column) {
                top = said;
                if above == 0 || !full(above - 1, column) {
                    break;
                }
            } else if !full(above, column) && !top.is_empty() {
                break;
            } else if !full(above, column) && !full(above, 0) && !full(above, column.saturating_sub(1)) {
                break;
            }
        }
        // A column with nothing in it ends the table that this is in.
        let lines: Vec<_> = sheet.lines.range(row.saturating_sub(30)..=row + 30).map(|(_, line)| line).collect();
        let first = (0..column).rev().take_while(|before| lines.iter().any(|line| line.cells.get(before).is_some_and(|cell| !cell.is_empty()))).last().unwrap_or(column);
        let side = (first..column).find_map(|before| words(row, before)).unwrap_or_default();
        (side, top)
    }

    /// A box in words.
    fn describe(&self, spot: (u32, u32)) -> String {
        let (row, column) = spot;
        let (side, top) = self.names(spot);
        let mut say = format!("{}. ", spot_name(row, column));
        let names: Vec<&str> = [side.as_str(), top.as_str()].into_iter().filter(|name| !name.is_empty()).collect();
        let cell = self.sheet().cell(row, column).filter(|cell| !cell.is_empty());
        let Some(cell) = cell else {
            if !names.is_empty() {
                say.push_str(&format!("{}. ", names.join(", ")));
            }
            return format!("{say}Empty");
        };
        // What is words itself needs no other words around it.
        if !names.is_empty() && !matches!(cell.value, Value::Text(_)) {
            say.push_str(&format!("{}: ", names.join(", ")));
        }
        if let Value::Error(wrong) = &cell.value {
            return format!("{say}{}", wrong.meaning());
        }
        say.push_str(&self.shown(cell, &self.book.styles.get(cell.style)).0);
        if cell.sum.is_some() {
            say.push_str(", worked out by a sum");
        }
        say
    }

    /// The marked boxes in words.
    fn describe_area(&self) -> String {
        let [top, left, bottom, right] = self.area();
        let name = if bottom == MOST_ROWS - 1 {
            if left == right { format!("Column {}", column_name(left)) } else { format!("Columns {} to {}", column_name(left), column_name(right)) }
        } else if right == MOST_COLUMNS - 1 {
            if top == bottom { format!("Row {}", top + 1) } else { format!("Rows {} to {}", top + 1, bottom + 1) }
        } else {
            format!("{} to {}", spot_name(top, left), spot_name(bottom, right))
        };
        let [top, left, bottom, right] = self.used_area();
        let mut numbers = Vec::new();
        let mut format = None;
        for (_, line) in self.sheet().lines.range(top..=bottom.max(top)) {
            for (_, cell) in line.cells.range(left..=right.max(left)) {
                if let Value::Number(number) = cell.value {
                    numbers.push(number);
                    format = format.or_else(|| Some(self.book.styles.get(cell.style).format.clone()));
                }
            }
        }
        match format {
            Some(format) if numbers.len() > 1 && !numbers::is_date(&format) => format!("{name}, {} numbers that add up to {}", numbers.len(), numbers::written(numbers.iter().sum(), &format, false).0),
            _ => name,
        }
    }

    fn restyle(&mut self, changes: &[Restyle]) {
        self.keep();
        let [top, left, bottom, right] = self.area();
        let mut styled = self.sheet().clone();
        let styles = &mut self.book.styles;
        let mut new = |style: u32| changes.iter().fold(style, |style, change| styles.with(style, change));
        if bottom == MOST_ROWS - 1 {
            for column in left..=right.min(left + 2000) {
                let style = new(styled.column(column).and_then(|run| run.style).unwrap_or(0));
                let usual = styled.usual_width;
                styled.change_column(column, |run| {
                    run.style = Some(style);
                    run.width = run.width.or(Some(usual));
                });
            }
            let rows: Vec<u32> = styled.lines.iter().filter(|(_, line)| line.style.is_some() || line.cells.range(left..=right).next().is_some()).map(|(row, _)| *row).collect();
            for row in rows {
                for cell in styled.line_mut(row).cells.range_mut(left..=right) {
                    cell.1.style = new(cell.1.style);
                }
            }
        } else if right == MOST_COLUMNS - 1 {
            for row in top..=bottom {
                let line = styled.line_mut(row);
                line.style = Some(new(line.style.unwrap_or(0)));
                line.cells.values_mut().for_each(|cell| cell.style = new(cell.style));
            }
        } else {
            for row in top..=bottom {
                for column in left..=right {
                    let cell = styled.cell_mut(row, column);
                    cell.style = new(cell.style);
                }
            }
        }
        self.book.sheets[self.at] = Rc::new(styled);
        for row in top..=bottom.min(top + 2000) {
            self.fit_row(row);
        }
        self.set_out();
        for row in top..=bottom.min(top + 2000).min(self.sheet().used().0) {
            for column in left..=right.min(left + 200) {
                self.make_room((row, column));
            }
        }
    }

    /// Takes away what is in the marked boxes, but not how they look.
    fn clear(&mut self) {
        let [top, left, bottom, right] = self.used_area();
        let mut spots = Vec::new();
        for row in top..=bottom.max(top) {
            for column in left..=right.max(left) {
                if self.sheet().cell(row, column).is_some_and(|cell| !cell.is_empty()) {
                    spots.push((row, column));
                }
            }
        }
        if spots.is_empty() {
            return;
        }
        self.keep();
        for (row, column) in &spots {
            self.sheet_mut().cell_mut(*row, *column).put(Value::Empty);
        }
        self.changed(&spots);
    }

    fn shift(&mut self, rows: bool, at: u32, by: i64) {
        self.keep();
        match self.book.shift(self.at, Shift { rows, at, by }) {
            Ok(()) => {
                work_out(&mut self.book, None);
                self.set_out();
                let place = |place: u32| place.min(at.max(if by > 0 { at } else { 0 }));
                let (row, column) = self.head;
                self.go_to(if rows { (if by > 0 { at } else { place(row) }, column) } else { (row, if by > 0 { at } else { place(column) }) }, false);
                let count = by.unsigned_abs();
                let name = if rows { "row" } else { "column" };
                let many = if count == 1 { format!("A {}{name}", if by > 0 { "new " } else { "" }) } else { format!("{count} {name}s") };
                self.said = format!("{many} {}. {}", if by > 0 { "put in" } else { "taken out" }, self.describe(self.head));
            }
            Err(why) => {
                if let Some(kept) = self.before.pop() {
                    self.put_back(kept);
                }
                self.said = why.into();
            }
        }
    }

    /// Puts in a sum of the numbers that are marked, above, or beside.
    fn sum(&mut self, kind: Sum) {
        let sheet = self.sheet();
        let is_number = |row: u32, column: u32| matches!(sheet.value(row, column), Value::Number(_));
        let is_empty = |row: u32, column: u32| sheet.cell(row, column).is_none_or(Cell::is_empty);
        let (mut target, mut found) = (None, None);
        if self.several() {
            let [top, left, bottom, right] = self.used_area();
            let bottom = bottom.max(top);
            let right = right.max(left);
            // The answer goes in the last box that is marked if that is empty.
            if left == right && bottom > top && is_empty(bottom, left) {
                (found, target) = (Some([top, left, bottom - 1, left]), Some((bottom, left)));
            } else if top == bottom && right > left && is_empty(top, right) {
                (found, target) = (Some([top, left, top, right - 1]), Some((top, right)));
            } else if left == right || top != bottom {
                found = Some([top, left, bottom, right]);
                target = (bottom + 1..MOST_ROWS).find(|row| is_empty(*row, right)).map(|row| (row, right));
            } else {
                found = Some([top, left, bottom, right]);
                target = (right + 1..MOST_COLUMNS).find(|column| is_empty(top, *column)).map(|column| (top, column));
            }
        } else {
            let (mut row, column) = self.head;
            // On one of the numbers, the answer goes under the last of them.
            if is_number(row, column) && (row == 0 || is_number(row - 1, column) || is_number(row + 1, column)) {
                while !is_empty(row, column) {
                    row += 1;
                }
            }
            // One empty box between the numbers and the answer is not a reason to give up.
            let last = (row.saturating_sub(2)..row).rev().find(|above| is_number(*above, column));
            if let Some(last) = last {
                let first = (0..=last).rev().take_while(|above| is_number(*above, column)).last().unwrap_or(last);
                (found, target) = (Some([first, column, last, column]), Some((row, column)));
            } else if let Some(last) = column.checked_sub(1).filter(|before| is_number(row, *before)) {
                let first = (0..=last).rev().take_while(|before| is_number(row, *before)).last().unwrap_or(last);
                (found, target) = (Some([row, first, row, last]), Some((row, column)));
            }
        }
        let (Some(area), Some(target)) = (found, target) else {
            self.said = "There are no numbers above this box or beside it.".into();
            return;
        };
        let (name, word) = match kind {
            Sum::Total => ("SUM", "Total"),
            Sum::Average => ("AVERAGE", "Average"),
            Sum::Largest => ("MAX", "Largest"),
            Sum::Smallest => ("MIN", "Smallest"),
            Sum::Count => ("COUNT", "How many numbers"),
        };
        self.keep();
        self.go_to(target, false);
        self.put_in(target, &format!("={name}({})", area_name(area)));
        self.said = format!("{word}, from {} to {}: {}. It is in {}", spot_name(area[0], area[1]), spot_name(area[2], area[3]), self.shown_at(self.at, target.0, target.1), spot_name(target.0, target.1));
    }

    fn sort(&mut self, up: bool) {
        let column = self.head.1;
        let mut area = if self.several() && self.used_area()[2] > self.used_area()[0] { self.used_area() } else { self.block(self.head) };
        let sheet = self.sheet();
        let value = |row: u32, column: u32| sheet.value(row, column);
        let row_has = |row: u32, what: &dyn Fn(&Cell) -> bool| sheet.lines.get(&row).is_some_and(|line| line.cells.range(area[1]..=area[3]).any(|(_, cell)| what(cell)));
        // Names at the top stay there, and so does the total at the bottom.
        let is_words = |value: &Value| matches!(value, Value::Text(_) | Value::Empty);
        let headed = (area[1]..=area[3]).all(|column| is_words(&value(area[0], column)))
            && ((area[1]..=area[3]).any(|column| !is_words(&value(area[0] + 1, column))) || sheet.cell(area[0], column).is_some_and(|cell| self.book.styles.get(cell.style).look.bold));
        let totals = area[2] > area[0]
            && row_has(area[2], &|cell| cell.sum.as_ref().is_some_and(|sum| {
                let mut above = false;
                if let Some(node) = &sum.node {
                    node.each_boxes(&mut |node| above |= matches!(node, Node::Boxes(boxes) if boxes.to.is_some() && boxes.area()[0] < area[2] && boxes.area()[2] > boxes.area()[0]));
                }
                above
            }));
        area[0] += u32::from(headed);
        area[2] -= u32::from(totals);
        if area[2] <= area[0] {
            self.said = "There is nothing here to sort.".into();
            return;
        }
        if sheet.merges.iter().any(|merge| merge[0] <= area[2] && merge[2] >= area[0] && merge[1] <= area[3] && merge[3] >= area[1]) {
            self.said = "Some of these boxes are joined together, so I can't sort them.".into();
            return;
        }
        self.keep();
        let mut rows: Vec<(u32, Vec<(u32, Cell)>)> = (area[0]..=area[2]).map(|row| (row, self.sheet().lines.get(&row).map(|line| line.cells.range(area[1]..=area[3]).map(|(column, cell)| (*column, cell.clone())).collect()).unwrap_or_default())).collect();
        let key = |cells: &[(u32, Cell)]| cells.iter().find(|(own, _)| *own == column).map(|(_, cell)| cell.value.clone()).unwrap_or_default();
        rows.sort_by(|(_, a), (_, b)| {
            let (a, b) = (key(a), key(b));
            // Empty ones are always last.
            match (a == Value::Empty, b == Value::Empty) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                _ if up => a.order(&b),
                _ => b.order(&a),
            }
        });
        let sheet = self.sheet_mut();
        for (at, (from, cells)) in rows.into_iter().enumerate() {
            let row = area[0] + at as u32;
            let line = sheet.line_mut(row);
            line.cells.retain(|column, _| *column < area[1] || *column > area[3]);
            for (column, mut cell) in cells {
                if let Some(sum) = &cell.sum {
                    let moved = formula::copied(&sum.text, i64::from(row) - i64::from(from), 0);
                    cell.sum = Some(Rc::new(sum.saying(&moved)));
                }
                line.cells.insert(column, cell);
            }
        }
        work_out(&mut self.book, None);
        self.set_out();
        let name = self.names((area[0] + 1, column)).1;
        let by = if name.is_empty() { format!("column {}", column_name(column)) } else { name };
        self.said = format!("{} rows sorted by {by}, {}", area[2] - area[0] + 1, if up { "smallest or A first" } else { "largest or Z first" });
    }

    /// Fills the other marked boxes from the first row, or from the first column.
    fn copy_down(&mut self) {
        let [top, left, bottom, right] = self.area();
        if !self.several() || bottom == MOST_ROWS - 1 || right == MOST_COLUMNS - 1 {
            self.said = "First mark the box to copy and the boxes under it.".into();
            return;
        }
        self.keep();
        let down = bottom > top;
        let mut spots = Vec::new();
        for row in top..=bottom {
            for column in left..=right {
                let from = if down { (top, column) } else { (row, left) };
                if (row, column) == from {
                    continue;
                }
                let mut cell = self.sheet().cell(from.0, from.1).cloned().unwrap_or_default();
                if let Some(sum) = &cell.sum {
                    let moved = formula::copied(&sum.text, i64::from(row - from.0), i64::from(column - from.1));
                    cell.sum = Some(Rc::new(crate::book::Sum::new(&moved)));
                    cell.value = Value::Empty;
                }
                *self.sheet_mut().cell_mut(row, column) = cell;
                spots.push((row, column));
            }
        }
        self.changed(&spots);
        self.said = format!("Copied to {} boxes", spots.len());
    }

    /// A name that a sheet can have.
    fn sheet_named(&self, name: &str) -> String {
        let name: String = name.trim().trim_matches('\'').chars().filter(|c| !"[]:*?/\\".contains(*c) && !c.is_control()).take(28).collect();
        let name = if name.is_empty() { "Sheet".to_owned() } else { name };
        let taken = |name: &str| self.book.sheets.iter().enumerate().any(|(at, sheet)| at != self.at && sheet.name.to_lowercase() == name.to_lowercase());
        if !taken(&name) { name } else { (2..).map(|number| format!("{name} {number}")).find(|name| !taken(name)).unwrap_or(name) }
    }

    fn show_sheet(&mut self, at: usize) {
        self.at = at;
        self.tab_from = None;
        let place = self.sheet().root.at("sheetViews/sheetView/selection").and_then(|place| place.attr("activeCell")).and_then(formula::read_spot);
        self.go_to(place.map_or((0, 0), |spot| (spot.row, spot.column)), false);
        self.set_out();
        self.make_all_room();
    }

    /// The sheets that can be seen.
    fn seen(&self) -> Vec<usize> {
        (0..self.book.sheets.len()).filter(|at| !self.book.sheets[*at].hidden).collect()
    }

    /// Puts the name of a box in the sum that is being typed.
    fn point(&mut self, spot: (u32, u32), on: bool) -> bool {
        let Some(typing) = &mut self.typing else { return false };
        if typing.text.first() != Some(&'=') {
            return false;
        }
        let (from, first) = match typing.pointed {
            Some((from, first)) if on => (from, first),
            Some((from, _)) => (from, spot),
            None if on => return false,
            None => {
                let before = typing.text[..typing.at].iter().rev().find(|c| !c.is_whitespace());
                if !before.is_some_and(|c| "=+-*/^&(,<>:×÷".contains(*c)) {
                    return false;
                }
                (typing.at, spot)
            }
        };
        let area = [first.0.min(spot.0), first.1.min(spot.1), first.0.max(spot.0), first.1.max(spot.1)];
        let name: Vec<char> = area_name(area).chars().collect();
        typing.text.splice(from..typing.at, name.iter().copied());
        typing.at = from + name.len();
        typing.pointed = Some((from, first));
        true
    }

    fn typing(&mut self) -> &mut Typing {
        if self.typing.is_none() {
            let text: Vec<char> = self.holds(self.head.0, self.head.1).chars().collect();
            self.tail = self.head;
            self.typing = Some(Typing { at: text.len(), text, inside: true, pointed: None });
        }
        self.typing.as_mut().unwrap_or_else(|| unreachable!("it was just made"))
    }

    /// The letters being typed as they are set out, and where.
    fn typed(&self) -> Option<(Area, Vec<Letter>, Shape, Vec<Row>)> {
        let typing = self.typing.as_ref()?;
        let area = self.cell_area(self.head);
        let style = self.book.styles.get(self.sheet().style(self.head.0, self.head.1));
        let look = Look { colour: BLACK, ..style.look.clone() };
        let said: String = typing.text.iter().collect();
        let wide = area[2].max(420.0);
        let (letters, shape, rows) = lines(&said, &look, wide - ROOM * 2.0, Align::Left);
        let need = rows.iter().map(|row| row.at(row.to)).fold(0.0, f64::max) + ROOM * 2.0 + 6.0;
        let tall = rows.iter().map(|row| row.height).sum::<f64>() + 2.0;
        Some(([area[0], area[1], area[2].max(need), area[3].max(tall)], letters, shape, rows))
    }

    fn caret(&self) -> Option<Area> {
        let typing = self.typing.as_ref()?;
        let (area, _, _, rows) = self.typed()?;
        let row = rows.iter().find(|row| typing.at < row.to).or(rows.last())?;
        Some([area[0] + ROOM + row.at(typing.at), area[1] + 1.0 + row.top, 0.0, row.height])
    }

    fn picture_of(&self, drawing: &Rc<str>, id: &str) -> Option<Rc<Picture>> {
        self.pictures.borrow_mut().entry((drawing.clone(), id.to_owned())).or_insert_with(|| self.book.picture(drawing, id).and_then(Picture::read).map(Rc::new)).clone()
    }

    /// Pictures and charts that lie over the boxes, and where they are.
    fn beside(&self, sheet: &Sheet, columns: &Axis, rows: &Axis) -> Vec<(Rc<str>, Element, Area)> {
        let mut all = Vec::new();
        for (part, root) in sheet.others.iter().filter(|(_, root)| root.name.ends_with(":wsDr")) {
            for anchor in root.elements() {
                let number = |path: &str| anchor.at(path).and_then(|element| element.text().trim().parse::<f64>().ok()).unwrap_or(0.0);
                let corner = |name: &str| {
                    let across = columns.start(number(&format!("{name}/xdr:col")).max(0.0) as u32) + number(&format!("{name}/xdr:colOff")) / 12_700.0;
                    (across, rows.start(number(&format!("{name}/xdr:row")).max(0.0) as u32) + number(&format!("{name}/xdr:rowOff")) / 12_700.0)
                };
                let size = |path: &str, name: &str| anchor.at(path).and_then(|size| size.number(name)).unwrap_or(0.0) / 12_700.0;
                let area = match anchor.name.as_str() {
                    "xdr:twoCellAnchor" => {
                        let ((x, y), (right, bottom)) = (corner("xdr:from"), corner("xdr:to"));
                        [x, y, right - x, bottom - y]
                    }
                    "xdr:oneCellAnchor" => {
                        let (x, y) = corner("xdr:from");
                        [x, y, size("xdr:ext", "cx"), size("xdr:ext", "cy")]
                    }
                    _ => [size("xdr:pos", "x"), size("xdr:pos", "y"), size("xdr:ext", "cx"), size("xdr:ext", "cy")],
                };
                if area[2] > 0.5 && area[3] > 0.5 {
                    all.push((part.clone(), anchor.clone(), area));
                }
            }
        }
        all
    }

    /// Draws some of a sheet, with this place at the corner.
    fn draw(&self, canvas: &mut dyn Canvas, at: usize, (columns, rows): (&Axis, &Axis), rules: &Rules, [ox, oy, w, h]: Area, paper: bool) {
        let sheet = &self.book.sheets[at];
        let (first_row, last_row) = (rows.at(oy, MOST_ROWS), rows.at(oy + h - 0.01, MOST_ROWS));
        let (first, last) = (columns.at(ox, MOST_COLUMNS), columns.at(ox + w - 0.01, MOST_COLUMNS));
        let place = |[top, left, bottom, right]: [u32; 4]| {
            let (x, y) = (columns.start(left), rows.start(top));
            [x - ox, y - oy, columns.start(right + 1) - x, rows.start(bottom + 1) - y]
        };
        let merges: Vec<[u32; 4]> = sheet.merges.iter().copied().filter(|[top, left, bottom, right]| *top <= last_row && *bottom >= first_row && *left <= last && *right >= first).collect();
        let merged = |row: u32, column: u32| merges.iter().copied().find(|[top, left, bottom, right]| (*top..=*bottom).contains(&row) && (*left..=*right).contains(&column));
        let mut boxes = Vec::new();
        for row in first_row..=last_row {
            if rows.size(row) <= 0.0 {
                continue;
            }
            for column in first..=last {
                if columns.size(column) > 0.0 && merged(row, column).is_none() {
                    boxes.push((row, column, [row, column, row, column]));
                }
            }
        }
        boxes.extend(merges.iter().map(|merge| (merge[0], merge[1], *merge)));
        let mut touches = HashMap::new();
        for (row, column, area) in &boxes {
            let style = self.book.styles.get(sheet.style(*row, *column));
            let mut touch = rules.touch(&self.book, at, *row, *column);
            // What the box says itself comes before the style of its table.
            if let Some(table) = sheet.table_touch(*row, *column, &self.book.theme) {
                touch.fill = touch.fill.or(if style.fill.is_none() { table.fill } else { None });
                touch.colour = touch.colour.or(if style.fill.is_none() && style.look.colour == BLACK { table.colour } else { None });
                touch.bold = touch.bold.or(table.bold);
            }
            let own = place(*area);
            if let Some(fill) = touch.fill.or(style.fill) {
                canvas.rect(own, fill);
            } else if sheet.grid {
                let [x, y, w, h] = own;
                canvas.line((x + w, y), (x + w, y + h), 0.5, GRID, None);
                canvas.line((x, y + h), (x + w, y + h), 0.5, GRID, None);
                if *column == 0 && paper {
                    canvas.line((x, y), (x, y + h), 0.5, GRID, None);
                }
                if *row == 0 && paper {
                    canvas.line((x, y), (x + w, y), 0.5, GRID, None);
                }
            }
            touches.insert((*row, *column), touch);
        }
        for row in first_row..=last_row {
            for column in first..=last {
                if rows.size(row) <= 0.0 || columns.size(column) <= 0.0 {
                    continue;
                }
                let style = self.book.styles.get(sheet.style(row, column));
                if style.edges.iter().all(Option::is_none) {
                    continue;
                }
                let area = merged(row, column).unwrap_or([row, column, row, column]);
                let [x, y, w, h] = place([row, column, row, column]);
                // Only round the outside of boxes that are joined.
                let sides = [(row == area[0], (x, y), (x + w, y)), (row == area[2], (x, y + h), (x + w, y + h)), (column == area[1], (x, y), (x, y + h)), (column == area[3], (x + w, y), (x + w, y + h))];
                for (edge, (outside, from, to)) in style.edges.iter().zip(sides) {
                    if let Some(edge) = edge.as_ref().filter(|_| outside) {
                        canvas.line(from, to, edge.width, edge.colour, edge.dash.then_some([3.0, 2.0]));
                    }
                }
            }
        }
        for row in first_row..=last_row {
            let Some(line) = sheet.lines.get(&row).filter(|_| rows.size(row) > 0.0) else { continue };
            // Words may start before what is seen and go on into it.
            for (column, cell) in line.cells.range(first.saturating_sub(40)..=last.saturating_add(20)) {
                if cell.value == Value::Empty || columns.size(*column) <= 0.0 || merged(row, *column).is_some() {
                    continue;
                }
                let touch = touches.get(&(row, *column)).cloned().unwrap_or_default();
                self.write(canvas, sheet, cell, (row, *column), place([row, *column, row, *column]), columns, &touch, false);
            }
        }
        for merge in &merges {
            if let Some(cell) = sheet.cell(merge[0], merge[1]) {
                let touch = touches.get(&(merge[0], merge[1])).cloned().unwrap_or_default();
                self.write(canvas, sheet, cell, (merge[0], merge[1]), place(*merge), columns, &touch, true);
            }
        }
        for (part, anchor, [x, y, wide, tall]) in self.beside(sheet, columns, rows) {
            let area = [x - ox, y - oy, wide, tall];
            if area[0] > w || area[1] > h || area[0] + wide < 0.0 || area[1] + tall < 0.0 {
                continue;
            }
            if let Some(picture) = anchor.child("xdr:pic").and_then(|picture| picture.find("a:blip")).and_then(|blip| blip.attr("r:embed")).and_then(|id| self.picture_of(&part, id)) {
                let crop = anchor.find("a:srcRect").map_or([0.0; 4], |crop| ["l", "t", "r", "b"].map(|side| crop.number(side).unwrap_or(0.0) / 100_000.0));
                canvas.picture(&picture, area, crop);
            } else if let Some(chart) = anchor.find("c:chart").and_then(|chart| chart.attr("r:id")).and_then(|id| self.book.linked(&part, id)).and_then(|part| sheet.others.iter().find(|(own, _)| **own == *part)) {
                chart::draw(canvas, area, &chart.1, &self.book.theme, &|says| self.points(says, at));
            } else {
                text::missing(canvas, area, "A drawing");
            }
        }
    }

    /// The boxes that a chart is about.
    fn points(&self, says: &str, at: usize) -> Option<Vec<chart::Point>> {
        let mut all = Vec::new();
        let node = formula::read(says)?;
        let node = match &node {
            Node::Name(name) => self.book.name(name, at)?.as_ref().clone(),
            _ => node,
        };
        let Node::Boxes(boxes) = node else { return None };
        let sheet = boxes.sheet.as_ref().map_or(Some(at), |name| self.book.sheet(name))?;
        let [top, left, bottom, right] = boxes.area();
        let (rows, columns) = self.book.used(sheet);
        for row in top..=bottom.min(rows) {
            for column in left..=right.min(columns) {
                all.push((self.shown_at(sheet, row, column), match self.book.value(sheet, row, column) {
                    Value::Number(number) => Some(number),
                    _ => None,
                }));
            }
        }
        Some(all)
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&self, canvas: &mut dyn Canvas, sheet: &Sheet, cell: &Cell, (row, column): (u32, u32), [x, y, w, h]: Area, columns: &Axis, touch: &crate::book::Touch, joined: bool) {
        let style = self.book.styles.get(cell.style);
        let (mut said, red) = self.shown(cell, &style);
        if said.is_empty() {
            return;
        }
        let mut look = style.look.clone();
        look.colour = touch.colour.or(red).unwrap_or(look.colour);
        look.bold = touch.bold.unwrap_or(look.bold);
        let is_number = matches!(cell.value, Value::Number(_));
        let align = style.align.unwrap_or(match cell.value {
            Value::Number(_) => Align::Right,
            Value::Is(_) | Value::Error(_) => Align::Middle,
            _ => Align::Left,
        });
        let inner = (w - ROOM * 2.0 - style.indent).max(1.0);
        if style.turn != 0.0 {
            let middle = (x + w / 2.0, y + h / 2.0);
            canvas.within(Some([x, y, w, h]));
            canvas.turn(style.turn, middle, false, false);
            text::write(canvas, &said, &look, middle.0 - text::measure(&said, &look) / 2.0, middle.1 + look.size * 0.35);
            canvas.back();
            canvas.within(None);
            return;
        }
        let down = |tall: f64| match style.down {
            Align::Left => y + 1.0,
            Align::Middle => y + (h - tall) / 2.0,
            _ => y + h - tall - 0.5,
        };
        if style.wrap && !is_number || said.contains('\n') {
            let (letters, shape, rows) = lines(&said, &look, if style.wrap { inner } else { 4000.0 }, if style.wrap { align } else { Align::Left });
            let tall: f64 = rows.iter().map(|row| row.height).sum();
            let top = down(tall).max(y);
            canvas.within(Some([x, y, w, h]));
            for row in &rows {
                text::draw_row(canvas, &letters, &shape, row, (x + ROOM + if align == Align::Right { 0.0 } else { style.indent }, top + row.top), (0, 0));
            }
            canvas.within(None);
            return;
        }
        let mut wide = text::measure(&said, &look);
        if is_number && wide > w - 1.0 {
            // Fewer decimal places are still right, but fewer digits are not.
            if let (Value::Number(number), true) = (&cell.value, style.format.eq_ignore_ascii_case("general")) {
                for places in (0..9).rev() {
                    let shorter = numbers::plain((number * 10_f64.powi(places)).round() / 10_f64.powi(places));
                    if text::measure(&shorter, &look) <= w - 1.0 {
                        said = shorter;
                        break;
                    }
                }
                wide = text::measure(&said, &look);
            }
            if wide > w - 1.0 {
                let mark = text::measure("#", &look);
                said = "#".repeat(((w - 1.0) / mark).max(1.0) as usize);
                wide = text::measure(&said, &look);
            }
        }
        let (above, below) = look.height();
        let base = down(above + below) + above;
        let start = match align {
            Align::Middle => x + (w - wide) / 2.0,
            Align::Right => x + w - ROOM - style.indent - wide,
            _ => x + ROOM + style.indent,
        };
        // Over the empty boxes beside it, but never over full ones.
        let (mut from, mut to) = (x, x + w);
        if !is_number && !joined && wide > inner {
            let free = |column: u32| sheet.cell(row, column).is_none_or(Cell::is_empty) && sheet.merge_at(row, column).is_none();
            let mut next = column + 1;
            while to < start + wide && next < MOST_COLUMNS && free(next) {
                to += columns.size(next);
                next += 1;
            }
            let mut before = column;
            while from > start && before > 0 && free(before - 1) {
                before -= 1;
                from -= columns.size(before);
            }
        }
        let clip = wide > to - from || start < from || start + wide > to;
        if clip {
            canvas.within(Some([from, y, to - from, h]));
        }
        text::write(canvas, &said, &look, start, base);
        if look.underline || look.strike {
            let thick = (look.size / 14.0).max(0.5);
            for (on, at) in [(look.underline, base + look.size * 0.12), (look.strike, base - look.size * 0.28)] {
                if on {
                    canvas.line((start, at), (start + wide, at), thick, look.colour, None);
                }
            }
        }
        if clip {
            canvas.within(None);
        }
    }

    /// The part of a sheet that is printed.
    fn printed(&self, at: usize, columns: &Axis, rows: &Axis) -> Option<[u32; 4]> {
        if let Some(Node::Boxes(boxes)) = self.book.name("_xlnm.Print_Area", at).as_deref() {
            return Some(boxes.area());
        }
        let sheet = &self.book.sheets[at];
        let (mut down, mut across) = sheet.used();
        for (_, _, [x, y, w, h]) in self.beside(sheet, columns, rows) {
            down = down.max(rows.at(y + h, MOST_ROWS) + 1);
            across = across.max(columns.at(x + w, MOST_COLUMNS) + 1);
        }
        (down > 0 && across > 0).then(|| [0, 0, down - 1, across - 1])
    }
}

impl Editor for Sheets {
    fn size(&self) -> (f64, f64) {
        let (rows, columns) = self.sheet().used();
        (self.columns.start(columns.max(self.head.1 + 1)), self.rows.start(rows.max(self.head.0 + 1)))
    }

    fn pages(&self) -> Vec<Area> {
        Vec::new()
    }

    fn paint(&self, screen: &mut Screen, area: Area) {
        // From the corner that shows, because the last rows are further down than
        // the numbers of a drawing can tell.
        let scale = f64::from(screen.pixmap.width()) / area[2];
        let Some(mut own) = Screen::new(screen.pixmap.width(), screen.pixmap.height(), 0.0, 0.0, scale, WHITE) else { return };
        self.draw(&mut own, self.at, (&self.columns, &self.rows), &self.rules, area, false);
        if let Some(([x, y, w, h], letters, shape, rows)) = self.typed() {
            let (x, y) = (x - area[0], y - area[1]);
            own.rect([x, y, w, h], [255, 253, 235]);
            for (from, to) in [((x, y + h), (x + w, y + h)), ((x + w, y), (x + w, y + h))] {
                own.line(from, to, 1.0, [20, 100, 60], None);
            }
            for row in &rows {
                text::draw_row(&mut own, &letters, &shape, row, (x + ROOM, y + 1.0 + row.top), (0, 0));
            }
        }
        screen.pixmap = own.pixmap;
    }

    fn press(&mut self, x: f64, y: f64, count: i32, shift: bool) {
        self.said.clear();
        let spot = (self.rows.at(y, MOST_ROWS), self.columns.at(x, MOST_COLUMNS));
        if let Some(([left, top, w, h], letters, _, rows)) = self.typed()
            && (left..left + w).contains(&x)
            && (top..top + h).contains(&y)
        {
            let row = rows.iter().find(|row| y - top - 1.0 < row.top + row.height).or(rows.last());
            let at = row.map(|row| row.nearest(x - left - ROOM, &letters));
            if let (Some(at), Some(typing)) = (at, &mut self.typing) {
                (typing.at, typing.inside, typing.pointed) = (at, true, None);
            }
            return;
        }
        if self.point(spot, false) {
            return;
        }
        self.finish();
        self.tab_from = None;
        self.go_to(spot, shift);
        if count == 2 && !shift {
            self.typing();
        }
    }

    fn drag(&mut self, x: f64, y: f64) {
        let spot = (self.rows.at(y.max(0.0), MOST_ROWS), self.columns.at(x.max(0.0), MOST_COLUMNS));
        if self.typing.is_some() {
            self.point(spot, true);
        } else if spot != self.head && self.sheet().merge_at(spot.0, spot.1).is_none_or(|area| (area[0], area[1]) != self.head) {
            self.go_to(spot, true);
        }
    }

    fn release(&mut self, _: f64, _: f64) -> bool {
        false
    }

    fn link_at(&self, x: f64, y: f64) -> Option<String> {
        if self.typing.is_some() {
            return None;
        }
        let (row, column) = (self.rows.at(y, MOST_ROWS), self.columns.at(x, MOST_COLUMNS));
        let link = self.sheet().root.child("hyperlinks")?.elements().find(|link| link.attr("ref").and_then(formula::read_area).is_some_and(|[top, left, bottom, right]| (top..=bottom).contains(&row) && (left..=right).contains(&column)))?;
        self.book.link(self.at, link.attr("r:id")?)
    }

    fn go(&mut self, to: Move, marking: bool) {
        self.said.clear();
        if let Some(typing) = self.typing.as_mut().filter(|typing| typing.inside) {
            typing.pointed = None;
            let (at, last) = (typing.at, typing.text.len());
            let is_word = |c: &char| c.is_alphanumeric();
            typing.at = match to {
                Move::Left => at.saturating_sub(1),
                Move::Right => (at + 1).min(last),
                Move::WordLeft => typing.text[..at].iter().rposition(is_word).map_or(0, |end| typing.text[..end].iter().rposition(|c| !is_word(c)).map_or(0, |start| start + 1)),
                Move::WordRight => at + typing.text[at..].iter().skip_while(|c| is_word(c)).take_while(|c| !is_word(c)).count() + typing.text[at..].iter().take_while(|c| is_word(c)).count(),
                Move::LineStart | Move::Start => 0,
                Move::LineEnd | Move::End => last,
                _ => {
                    self.finish();
                    return self.go(to, false);
                }
            };
            return;
        }
        // In a sum, the arrows point at the boxes that it is about.
        if self.typing.is_some() {
            let from = self.typing.as_ref().and_then(|typing| typing.pointed).map(|(_, first)| first).unwrap_or(self.head);
            let next = match to {
                Move::Left => Some(self.step(from, 0, -1)),
                Move::Right => Some(self.step(from, 0, 1)),
                Move::Up => Some(self.step(from, -1, 0)),
                Move::Down => Some(self.step(from, 1, 0)),
                _ => None,
            };
            if let Some(next) = next
                && self.point(next, false)
            {
                self.said = self.describe(next);
                return;
            }
        }
        self.finish();
        self.tab_from = None;
        let (row, column) = self.head;
        let next = match to {
            Move::Left => self.step(self.head, 0, -1),
            Move::Right => self.step(self.head, 0, 1),
            Move::Up => self.step(self.head, -1, 0),
            Move::Down => self.step(self.head, 1, 0),
            Move::WordLeft => self.jump(0, -1),
            Move::WordRight => self.jump(0, 1),
            Move::ParaUp => self.jump(-1, 0),
            Move::ParaDown => self.jump(1, 0),
            Move::PageUp => (row.saturating_sub(20), column),
            Move::PageDown => (row + 20, column),
            Move::LineStart => (row, 0),
            Move::LineEnd => (row, self.sheet().lines.get(&row).and_then(|line| line.cells.iter().rev().find(|(_, cell)| !cell.is_empty())).map_or(0, |(column, _)| *column)),
            Move::Start => (0, 0),
            Move::End => {
                let (rows, columns) = self.sheet().used();
                (rows.max(1) - 1, columns.max(1) - 1)
            }
        };
        self.go_to(next, marking);
    }

    fn type_in(&mut self, text: &str) {
        self.said.clear();
        if self.typing.is_none() {
            self.tail = self.head;
            self.typing = Some(Typing { text: Vec::new(), at: 0, inside: false, pointed: None });
        }
        let typing = self.typing();
        let new: Vec<char> = text.chars().filter(|c| !c.is_control() || *c == LINE).collect();
        typing.text.splice(typing.at..typing.at, new.iter().copied());
        typing.at += new.len();
        typing.pointed = None;
    }

    fn paste(&mut self, text: &str) {
        if self.typing.is_some() && !text.contains('\t') {
            return self.type_in(text.trim_end_matches(['\n', '\r']));
        }
        self.finish();
        let clean = text.replace("\r\n", "\n");
        let clip = self.clip.borrow_mut().take().filter(|clip| clip.text == clean);
        self.keep();
        let area = self.area();
        let (top, left) = (area[0], area[1]);
        let mut spots = Vec::new();
        if let Some(clip) = clip {
            // One copied box fills all that are marked.
            let many = clip.cells.len() == 1 && clip.cells[0].len() == 1 && self.several();
            let area = if many { self.used_area() } else { [top, left, top + clip.cells.len() as u32 - 1, left + clip.cells[0].len() as u32 - 1] };
            for row in top..=area[2].max(area[0]).min(MOST_ROWS - 1) {
                for column in left..=area[3].max(area[1]).min(MOST_COLUMNS - 1) {
                    let (down, across) = if many { (0, 0) } else { ((row - top) as usize, (column - left) as usize) };
                    let mut cell = clip.cells[down][across].clone();
                    if let Some(sum) = &cell.sum {
                        let from = (clip.from.0 + down as u32, clip.from.1 + across as u32);
                        let moved = formula::copied(&sum.text, i64::from(row) - i64::from(from.0), i64::from(column) - i64::from(from.1));
                        cell.sum = Some(Rc::new(crate::book::Sum::new(&moved)));
                        cell.value = Value::Empty;
                    }
                    *self.sheet_mut().cell_mut(row, column) = cell;
                    spots.push((row, column));
                }
            }
            *self.clip.borrow_mut() = Some(clip);
            self.changed(&spots);
        } else {
            for (row, line) in clean.trim_end_matches('\n').split('\n').enumerate() {
                for (column, said) in line.split('\t').enumerate() {
                    let spot = (top + row as u32, left + column as u32);
                    if spot.0 < MOST_ROWS && spot.1 < MOST_COLUMNS {
                        self.put_in(spot, said);
                        spots.push(spot);
                    }
                }
            }
        }
        if let (Some(first), Some(last)) = (spots.first(), spots.last()) {
            (self.tail, self.head) = (*last, *first);
        }
        self.said = if spots.len() == 1 { self.describe(self.head) } else { format!("Put in {} boxes", spots.len()) };
    }

    fn picture(&mut self, _: &[u8]) -> bool {
        false
    }

    fn enter(&mut self, up: bool) {
        self.said.clear();
        let was = self.head;
        self.finish();
        let said = std::mem::take(&mut self.said);
        let from = self.tab_from.take().map_or(was, |column| (was.0, column));
        self.go_to(self.step(from, if up { -1 } else { 1 }, 0), false);
        if !said.is_empty() {
            self.said = format!("{said} {}", self.describe(self.head));
        }
    }

    fn erase(&mut self, before: bool, word: bool) {
        self.said.clear();
        let Some(typing) = &mut self.typing else {
            self.clear();
            return;
        };
        typing.pointed = None;
        let at = typing.at;
        let range = match (before, word) {
            (true, false) => at.saturating_sub(1)..at,
            (true, true) => typing.text[..at].iter().rposition(|c| *c == ' ').unwrap_or(0)..at,
            (false, false) => at..(at + 1).min(typing.text.len()),
            (false, true) => at..typing.text.len(),
        };
        typing.at = range.start;
        typing.text.drain(range);
    }

    fn tab(&mut self, back: bool) -> bool {
        self.said.clear();
        let from = self.head;
        let changed = self.finish();
        if !back && self.tab_from.is_none() {
            self.tab_from = Some(from.1);
        }
        self.go_to(self.step(from, 0, if back { -1 } else { 1 }), false);
        changed
    }

    fn escape(&mut self) {
        self.said.clear();
        if self.typing.take().is_none() {
            self.tail = self.head;
        }
    }

    fn copied(&self) -> String {
        let [top, left, bottom, right] = self.used_area();
        let mut cells = Vec::new();
        let mut text = Vec::new();
        for row in top..=bottom.max(top) {
            let own: Vec<Cell> = (left..=right.max(left)).map(|column| self.sheet().cell(row, column).cloned().unwrap_or_else(|| Cell { style: self.sheet().style(row, column), ..Cell::default() })).collect();
            text.push(own.iter().map(|cell| self.shown(cell, &self.book.styles.get(cell.style)).0.replace(['\n', '\t'], " ")).collect::<Vec<_>>().join("\t"));
            cells.push(own);
        }
        let text = text.join("\n");
        *self.clip.borrow_mut() = Some(Clip { text: text.clone(), from: (top, left), cells });
        text
    }

    fn act(&mut self, act: &Act) {
        self.said.clear();
        if *act == Act::Undo && self.typing.take().is_some() {
            return;
        }
        self.finish();
        let [top, left, bottom, right] = self.area();
        let now = self.book.styles.get(self.sheet().style(self.head.0, self.head.1));
        match act {
            Act::Undo => {
                if let Some(kept) = self.before.pop() {
                    let now = self.kept();
                    self.after.push(now);
                    self.put_back(kept);
                }
            }
            Act::Redo => {
                if let Some(kept) = self.after.pop() {
                    let now = self.kept();
                    self.before.push(now);
                    self.put_back(kept);
                }
            }
            Act::MarkAll => {
                let (rows, columns) = self.sheet().used();
                (self.head, self.tail) = ((0, 0), (rows.max(1) - 1, columns.max(1) - 1));
            }
            Act::Bold => self.restyle(&[Restyle::Bold(!now.look.bold)]),
            Act::Italic => self.restyle(&[Restyle::Italic(!now.look.italic)]),
            Act::Underline => self.restyle(&[Restyle::Underline(!now.look.underline)]),
            Act::Size(size) => self.restyle(&[Restyle::Size(*size)]),
            Act::Font(name) => self.restyle(&[Restyle::Font(name.clone())]),
            Act::Colour(colour) => self.restyle(&[Restyle::Colour(*colour)]),
            Act::Behind(colour) => self.restyle(&[Restyle::Behind((*colour != WHITE).then_some(*colour))]),
            Act::Side(side) => self.restyle(&[Restyle::Align(match side {
                Side::Left => Align::Left,
                Side::Middle => Align::Middle,
                Side::Right => Align::Right,
            })]),
            Act::Show(show) => {
                let format = match show {
                    Show::Ordinary => "General",
                    Show::Pounds => numbers::POUNDS,
                    Show::Percent => numbers::PERCENT,
                    Show::Date => numbers::DATE,
                    Show::TwoPlaces => numbers::TWO_PLACES,
                };
                self.restyle(&[Restyle::Format(format.into())]);
            }
            Act::RowAbove => self.shift(true, top, i64::from((bottom - top + 1).min(1000))),
            Act::RowBelow => self.shift(true, bottom.min(MOST_ROWS - 2) + 1, i64::from((bottom - top + 1).min(1000))),
            Act::ColumnBefore => self.shift(false, left, i64::from((right - left + 1).min(100))),
            Act::ColumnAfter => self.shift(false, right.min(MOST_COLUMNS - 2) + 1, i64::from((right - left + 1).min(100))),
            Act::TakeRow => self.shift(true, top, -i64::from(bottom - top + 1)),
            Act::TakeColumn => self.shift(false, left, -i64::from(right - left + 1)),
            Act::Sum(kind) => self.sum(*kind),
            Act::Sort { up } => self.sort(*up),
            Act::CopyDown => self.copy_down(),
            Act::FitColumn => {
                self.keep();
                for column in left..=right.min(self.sheet().used().1.max(left + 1) - 1) {
                    self.fit_column(column);
                }
            }
            Act::Wider(wider) => {
                self.keep();
                let by = if *wider { 1.25 } else { 0.8 };
                for column in left..=right.min(left + 200) {
                    self.widen(column, (self.columns.size(column) * by).clamp(12.0, 900.0));
                }
            }
            Act::NewSheet(name) => {
                self.keep();
                let at = std::mem::replace(&mut self.at, usize::MAX);
                let name = self.sheet_named(name);
                self.at = at;
                self.book.add_sheet(&name, at);
                self.show_sheet(at + 1);
                self.said = format!("A new sheet, {name}");
            }
            Act::NameSheet(name) => {
                self.keep();
                let name = self.sheet_named(name);
                self.book.name_sheet(self.at, &name);
                self.said = format!("This sheet is called {name} now");
            }
            Act::TakeSheet => {
                if self.seen().len() < 2 {
                    self.said = "This is the only sheet, so it has to stay.".into();
                    return;
                }
                self.keep();
                self.book.take_sheet(self.at);
                work_out(&mut self.book, None);
                let seen = self.seen();
                let next = seen.iter().rev().find(|at| **at < self.at).or(seen.first()).copied().unwrap_or(0);
                self.show_sheet(next);
                self.said = format!("Taken out. You are on {} now", self.sheet().name);
            }
            Act::PickRow(row) => (self.head, self.tail) = ((*row, 0), (*row, MOST_COLUMNS - 1)),
            Act::PickColumn(column) => (self.head, self.tail) = ((0, *column), (MOST_ROWS - 1, *column)),
            Act::GoTo(name) => match sums::place(name, &self.book, self.at) {
                Some(span) => {
                    if span.sheet != self.at {
                        self.show_sheet(span.sheet);
                    }
                    (self.head, self.tail) = ((span.area[0], span.area[1]), (span.area[2], span.area[3]));
                }
                None => self.said = "There is no box with that name. Boxes have names such as B7.".into(),
            },
            Act::PutIn(text) => {
                self.keep();
                self.tail = self.head;
                self.put_in(self.head, text);
            }
            _ => {}
        }
        if self.said.is_empty() {
            self.said = match act {
                Act::Size(size) => format!("Letters of size {size}"),
                Act::Font(name) => name.clone(),
                Act::Side(side) => match side {
                    Side::Left => "On the left".into(),
                    Side::Middle => "In the middle".into(),
                    Side::Right => "On the right".into(),
                },
                Act::Colour(_) | Act::Behind(_) => "The colour is different now".into(),
                Act::Wider(wider) => if *wider { "Wider" } else { "Narrower" }.into(),
                Act::FitColumn => "The column fits now".into(),
                _ => String::new(),
            };
        }
    }

    fn show_part(&mut self, part: usize) {
        self.said.clear();
        self.finish();
        if let Some(at) = self.seen().get(part).copied().filter(|at| *at != self.at) {
            self.show_sheet(at);
            self.said = format!("{}. {}", self.sheet().name, self.describe(self.head));
        }
    }

    fn find(&mut self, words: &str) -> bool {
        self.said.clear();
        self.finish();
        let wanted = words.trim().to_lowercase();
        if wanted.is_empty() {
            return false;
        }
        let seen = self.seen();
        let own = seen.iter().position(|at| *at == self.at).unwrap_or(0);
        // The rest of this sheet, then the others, and then its start.
        for turn in 0..=seen.len() {
            let at = seen[(own + turn) % seen.len()];
            let found = self.book.sheets[at].lines.iter().flat_map(|(row, line)| line.cells.iter().map(move |(column, cell)| ((*row, *column), cell))).filter(|(spot, _)| turn > 0 || *spot > self.head).find(|(_, cell)| {
                !cell.is_empty() && (self.shown(cell, &self.book.styles.get(cell.style)).0.to_lowercase().contains(&wanted) || matches!(cell.value, Value::Number(number) if numbers::plain(number) == wanted))
            });
            if let Some((spot, _)) = found {
                if at != self.at {
                    self.show_sheet(at);
                }
                self.go_to(spot, false);
                return true;
            }
        }
        false
    }

    fn put_right(&mut self, wrong: &str, right: &str) {
        self.finish();
        self.keep();
        for at in 0..self.book.sheets.len() {
            let mut found = Vec::new();
            for (row, line) in &self.book.sheets[at].lines {
                for (column, cell) in &line.cells {
                    if let (Value::Text(text), None) = (&cell.value, &cell.sum) {
                        let new = whole_words(text, wrong, right);
                        if new != **text {
                            found.push((*row, *column, new));
                        }
                    }
                }
            }
            if !found.is_empty() {
                let sheet = Rc::make_mut(&mut self.book.sheets[at]);
                for (row, column, new) in &found {
                    sheet.cell_mut(*row, *column).put(Value::Text(new.as_str().into()));
                }
                let changed = found.iter().map(|(row, column, _)| (at, *row, *column)).collect();
                work_out(&mut self.book, Some(&changed));
            }
        }
        self.set_out();
    }

    fn told(&self) -> Told {
        let seen = self.seen();
        let several = self.several();
        let area = self.area();
        let style = self.book.styles.get(self.sheet().style(self.head.0, self.head.1));
        let (line, at) = self.typing.as_ref().map(|typing| (typing.text.iter().collect(), typing.at)).unwrap_or_default();
        let holds = self.typing.as_ref().map_or_else(|| self.holds(self.head.0, self.head.1), |typing| typing.text.iter().collect());
        // Whole columns end where there is something to see.
        let marked = {
            let [top, left, bottom, right] = area;
            let (rows, columns) = self.sheet().used();
            self.place_of([top, left, if bottom == MOST_ROWS - 1 { rows + 200 } else { bottom }, if right == MOST_COLUMNS - 1 { columns + 60 } else { right }])
        };
        Told {
            cursor: self.caret(),
            marked: if several { vec![marked] } else { Vec::new() },
            object: None,
            line,
            at,
            parts: seen.iter().map(|at| self.book.sheets[*at].name.to_string()).collect(),
            part: seen.iter().position(|at| *at == self.at).unwrap_or(0),
            page: (1, 1),
            now: Now {
                bold: style.look.bold,
                italic: style.look.italic,
                underline: style.look.underline,
                size: style.look.size,
                font: style.look.font.to_string(),
                side: match style.align {
                    Some(Align::Middle) => Side::Middle,
                    Some(Align::Right) => Side::Right,
                    _ => Side::Left,
                },
                undo: !self.before.is_empty() || self.typing.is_some(),
                redo: !self.after.is_empty(),
                ..Now::default()
            },
            cell: Some((self.cell_area(self.head), if several { area_name(area) } else { spot_name(self.head.0, self.head.1) }, holds)),
            columns: self.columns.runs(MOST_COLUMNS),
            rows: self.rows.runs(MOST_ROWS),
            spoken: if !self.said.is_empty() {
                self.said.clone()
            } else if self.typing.is_some() {
                String::new()
            } else if several {
                format!("{} marked", self.describe_area())
            } else {
                self.describe(self.head)
            },
        }
    }

    fn marked_words(&self) -> String {
        if self.several() { self.describe_area() } else { String::new() }
    }

    fn words(&self) -> String {
        let mut all = String::new();
        for at in self.seen() {
            let sheet = &self.book.sheets[at];
            for line in sheet.lines.values() {
                let said: Vec<String> = line.cells.values().filter(|cell| !cell.is_empty()).map(|cell| self.shown(cell, &self.book.styles.get(cell.style)).0).collect();
                if !said.is_empty() {
                    all.push_str(&said.join(", "));
                    all.push('\n');
                }
            }
        }
        all
    }

    fn bytes(&mut self) -> Option<Vec<u8>> {
        // What is still being typed is saved too, but typing it goes on.
        let typing = self.typing.clone().map(|typing| (typing, self.kept(), std::mem::take(&mut self.said)));
        if let Some((typing, ..)) = &typing {
            let text: String = typing.text.iter().collect();
            self.put_in(self.head, &text);
        }
        let seen = self.at;
        let bytes = self.book.bytes(seen);
        if let Some((typing, kept, said)) = typing {
            self.put_back(kept);
            (self.typing, self.said) = (Some(typing), said);
        }
        bytes
    }

    fn print(&self) -> Option<Vec<u8>> {
        const EDGE: f64 = 36.0;
        let mut document = krilla::Document::new();
        let mut any = false;
        for at in self.seen() {
            let sheet = &self.book.sheets[at];
            let (columns, rows) = self.axes(sheet);
            let rules = Rules::read(&sheet.root, &self.book);
            let Some([top, left, bottom, right]) = self.printed(at, &columns, &rows) else { continue };
            let whole = columns.start(right + 1) - columns.start(left);
            // Words that go on past their box need room too.
            let mut wide = whole;
            for (_, line) in sheet.lines.range(top..=bottom) {
                if let Some((column, cell)) = line.cells.range(left..=right).rev().find(|(_, cell)| !cell.is_empty()) {
                    let style = self.book.styles.get(cell.style);
                    if matches!(cell.value, Value::Text(_)) && !style.wrap && style.align.is_none_or(|align| align == Align::Left) {
                        wide = wide.max((columns.start(*column) - columns.start(left) + text::measure(&self.shown(cell, &style).0, &style.look) + 6.0).min(whole + 300.0));
                    }
                }
            }
            let asked = sheet.root.child("pageSetup").and_then(|setup| setup.attr("orientation")) == Some("landscape");
            let (short, long) = (595.3, 841.9);
            // On its side when that saves making it much smaller.
            let across = asked || wide > (short - EDGE * 2.0) * 1.35;
            let (paper_wide, paper_tall) = if across { (long, short) } else { (short, long) };
            let (room, tall) = (paper_wide - EDGE * 2.0, paper_tall - EDGE * 2.0);
            let scale = (room / wide).clamp(0.4, 1.0);
            let split = |axis: &Axis, first: u32, last: u32, room: f64, total: f64| {
                let mut parts = Vec::new();
                let mut from = first;
                while from <= last {
                    let mut to = from;
                    while to < last && axis.start(to + 2) - axis.start(from) <= room {
                        to += 1;
                    }
                    parts.push((from, axis.start(from), if to == last { (axis.start(to + 1)).max(axis.start(first) + total) } else { axis.start(to + 1) }));
                    from = to + 1;
                }
                parts
            };
            for (_, x, end) in split(&columns, left, right, room / scale, wide) {
                for (_, y, last) in split(&rows, top, bottom, tall / scale, 0.0) {
                    any = true;
                    let mut page = document.start_page_with(krilla::page::PageSettings::from_wh(paper_wide as f32, paper_tall as f32)?);
                    let mut surface = page.surface();
                    surface.push_transform(&krilla::geom::Transform::from_row(scale as f32, 0.0, 0.0, scale as f32, EDGE as f32, EDGE as f32));
                    let area = [x, y, (end - x).min(room / scale + 1.0), last - y];
                    self.draw(&mut Paper::new(&mut surface), at, (&columns, &rows), &rules, area, true);
                    surface.pop();
                    surface.finish();
                    page.finish();
                }
            }
        }
        if !any {
            document.start_page_with(krilla::page::PageSettings::from_wh(595.3, 841.9)?).finish();
        }
        document.finish().ok()
    }
}

/// Puts one word in place of another, but not inside longer words.
fn whole_words(text: &str, wrong: &str, right: &str) -> String {
    let mut out = String::new();
    let mut from = 0;
    for (at, found) in text.match_indices(wrong) {
        let end = at + found.len();
        let is_letter = |c: char| c.is_alphanumeric();
        if text[..at].chars().next_back().is_some_and(is_letter) || text[end..].chars().next().is_some_and(is_letter) {
            continue;
        }
        out.push_str(&text[from..at]);
        out.push_str(right);
        from = end;
    }
    out.push_str(&text[from..]);
    out
}
