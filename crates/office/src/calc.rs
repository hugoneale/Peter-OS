//! Works out the sums again that need it, each after those that it uses.

use crate::{
    book::{Book, Sum},
    formula::{Node, Value, Wrong},
    sums::{Grid, Known, Span, Sums, Unknown, is_restless},
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
};

/// The sheet, the row and the column of a box.
pub type Spot = (usize, u32, u32);

/// Boxes by column and then by row, so that those in an area are found quickly.
#[derive(Default)]
struct Places(HashMap<usize, BTreeSet<(u32, u32)>>);

impl Places {
    fn insert(&mut self, (sheet, row, column): Spot) {
        self.0.entry(sheet).or_default().insert((column, row));
    }

    fn within(&self, span: &Span, what: &mut dyn FnMut(Spot) -> bool) {
        let Some(all) = self.0.get(&span.sheet) else { return };
        let [top, left, bottom, right] = span.area;
        // From one column that has something to the next.
        let mut from = (left, top);
        while let Some((column, row)) = all.range(from..).next().copied() {
            if column > right {
                return;
            }
            if row < top {
                from = (column, top);
                continue;
            }
            if row <= bottom {
                for (column, row) in all.range((column, top)..=(column, bottom)) {
                    if !what((span.sheet, *row, *column)) {
                        return;
                    }
                }
            }
            from = (column + 1, top);
        }
    }

    fn any(&self, span: &Span) -> bool {
        let mut any = false;
        self.within(span, &mut |_| {
            any = true;
            false
        });
        any
    }
}

struct Worked {
    sum: Rc<Sum>,
    uses: Vec<Span>,
}

/// Every place that a sum uses.
fn uses(book: &Book, node: &Node, here: Spot, deep: usize, all: &mut Vec<Span>) {
    node.each_boxes(&mut |node| match node {
        Node::Boxes(boxes) => {
            let sheet = boxes.sheet.as_ref().map_or(Some(here.0), |name| book.sheet(name));
            all.extend(sheet.map(|sheet| Span { sheet, area: boxes.area() }));
        }
        Node::Name(name) if deep < 8 => {
            if let Some(node) = book.name(name, here.0) {
                uses(book, &node, here, deep + 1, all);
            }
        }
        Node::Part(table, part) => all.extend(book.part(table, part, here)),
        _ => {}
    });
}

/// Works out all the sums that use what has changed. Nothing in `changed` means
/// that every one has to be worked out.
pub fn work_out(book: &mut Book, changed: Option<&HashSet<Spot>>) {
    let mut sums: HashMap<Spot, Worked> = HashMap::new();
    let mut places = Places::default();
    let mut order: Vec<Spot> = Vec::new();
    let mut spreads: Vec<(Span, Spot)> = Vec::new();
    for (sheet, own) in book.sheets.iter().enumerate() {
        for (row, line) in &own.lines {
            for (column, cell) in &line.cells {
                let Some(sum) = &cell.sum else { continue };
                let here = (sheet, *row, *column);
                let mut all = Vec::new();
                if let Some(node) = &sum.node {
                    uses(book, node, here, 0, &mut all);
                }
                if let Some(area) = sum.spread.filter(|area| (area[0], area[1]) != (area[2], area[3])) {
                    spreads.push((Span { sheet, area }, here));
                }
                sums.insert(here, Worked { sum: sum.clone(), uses: all });
                places.insert(here);
                order.push(here);
            }
        }
    }
    if order.is_empty() {
        return;
    }
    // Each after the ones that it uses, without going deeper for every one.
    let mut done: HashMap<Spot, bool> = HashMap::with_capacity(order.len());
    let mut sorted: Vec<Spot> = Vec::with_capacity(order.len());
    let mut circles: HashSet<Spot> = HashSet::new();
    for first in &order {
        if done.contains_key(first) {
            continue;
        }
        let mut open: Vec<(Spot, Vec<Spot>)> = Vec::new();
        let needs = |spot: &Spot| {
            let mut all = Vec::new();
            for span in &sums[spot].uses {
                places.within(span, &mut |other| {
                    all.push(other);
                    true
                });
                all.extend(spreads.iter().filter(|(area, from)| from != spot && area.sheet == span.sheet && meet(area.area, span.area)).map(|(_, from)| *from));
            }
            all
        };
        done.insert(*first, false);
        open.push((*first, needs(first)));
        while let Some((spot, left)) = open.last_mut() {
            match left.pop() {
                Some(next) => match done.get(&next) {
                    Some(true) => {}
                    Some(false) => {
                        // It is being worked out already, so it goes round in a circle.
                        circles.extend(open.iter().map(|(spot, _)| *spot).skip_while(|spot| *spot != next));
                    }
                    None => {
                        done.insert(next, false);
                        let all = needs(&next);
                        open.push((next, all));
                    }
                },
                None => {
                    done.insert(*spot, true);
                    sorted.push(*spot);
                    open.pop();
                }
            }
        }
    }
    let mut fresh = Places::default();
    for spot in changed.into_iter().flatten() {
        fresh.insert(*spot);
    }
    let restless: HashSet<Spot> = sums.iter().filter(|(_, known)| known.sum.node.as_ref().is_some_and(is_restless)).map(|(spot, _)| *spot).collect();
    // Some only know what they use when they are worked out, so they get another turn.
    for turn in 0..if restless.is_empty() { 1 } else { 3 } {
        let mut again = false;
        for spot in &sorted {
            let known = &sums[spot];
            let own = book.sheets[spot.0].cell(spot.1, spot.2);
            let new = own.is_some_and(|cell| cell.value == Value::Empty);
            let needed = turn == 0 && (changed.is_none_or(|changed| changed.contains(spot)) || new) || restless.contains(spot) || known.uses.iter().any(|span| fresh.any(span));
            if !needed {
                continue;
            }
            let answers = if circles.contains(spot) { Ok(vec![(spot.1, spot.2, Value::Error(Wrong::Circle))]) } else { worked(book, &known.sum, *spot) };
            let Ok(answers) = answers else {
                if new {
                    put(book, *spot, Value::Error(Wrong::Name));
                }
                continue;
            };
            for (row, column, value) in answers {
                if book.sheets[spot.0].value(row, column) != value {
                    put(book, (spot.0, row, column), value);
                    fresh.insert((spot.0, row, column));
                    again = true;
                }
            }
        }
        if !again {
            break;
        }
    }
}

fn meet(a: [u32; 4], b: [u32; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn put(book: &mut Book, (sheet, row, column): Spot, value: Value) {
    Rc::make_mut(&mut book.sheets[sheet]).cell_mut(row, column).value = value;
}

fn worked(book: &Book, sum: &Sum, here: Spot) -> Result<Vec<(u32, u32, Value)>, Unknown> {
    let node = sum.node.as_ref().ok_or(Unknown)?;
    let sums = Sums { known: book, here, many: sum.spread.is_some() };
    let Some([top, left, bottom, right]) = sum.spread.filter(|area| (area[0], area[1]) != (area[2], area[3])) else {
        return sums.answer(node).map(|value| vec![(here.1, here.2, value)]);
    };
    let Grid { across, all } = sums.answers(node)?;
    let rows = all.len().checked_div(across).unwrap_or(0);
    let mut found = Vec::new();
    for row in top..=bottom.min(top + 100_000) {
        for column in left..=right {
            let (down, along) = ((row - top) as usize, (column - left) as usize);
            // One row or one column of answers fills all of them.
            let (down, along) = (if rows == 1 { 0 } else { down }, if across == 1 { 0 } else { along });
            let value = if down < rows && along < across { all[down * across + along].clone() } else { Value::Error(Wrong::Missing) };
            found.push((row, column, if value == Value::Empty { Value::Number(0.0) } else { value }));
        }
    }
    Ok(found)
}
