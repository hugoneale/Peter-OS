//! Word files from 1997 to 2003.

use super::{
    plain::{self, Cell, Lines, Mark, Paper, Part, Piece},
    pots::{self, Pots, four, narrow, part, two, wide},
};
use crate::{
    canvas::{BLACK, Colour, WHITE},
    pack::{Pack, Trouble},
    text::{Align, Edge, Look, PAGE, Shape, Spacing, Stop, Tab},
};
use std::{collections::HashMap, rc::Rc};

/// The sixteen colours that Word had by number. The first is for whatever is usual.
const COLOURS: [Colour; 17] = [BLACK, BLACK, [0, 0, 255], [0, 255, 255], [0, 255, 0], [255, 0, 255], [255, 0, 0], [255, 255, 0], WHITE, [0, 0, 128], [0, 128, 128], [0, 128, 0], [128, 0, 128], [128, 0, 0], [128, 128, 0], [128, 128, 128], [192, 192, 192]];

fn numbered(ico: u8) -> Option<Colour> {
    (ico > 0).then(|| COLOURS.get(usize::from(ico)).copied()).flatten()
}

fn signed(bytes: &[u8], at: usize) -> i16 {
    two(bytes, at) as i16
}

fn twips(bytes: &[u8]) -> f64 {
    f64::from(signed(bytes, 0)) / 20.0
}

/// Colours are red, green and blue, and then whether it is only the usual one.
fn colour(bytes: &[u8], at: usize) -> Option<Colour> {
    let own = part(bytes, at, 4);
    (own.len() == 4 && own[3] != 0xff).then(|| [own[0], own[1], own[2]])
}

/// Each change to the looks, by its number.
fn changes(list: &[u8]) -> Vec<(u16, &[u8])> {
    let mut all = Vec::new();
    let mut at = 0;
    while at + 2 < list.len() {
        let code = two(list, at);
        at += 2;
        let length = match code >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ if code == 0xd608 => {
                at += 1;
                usize::from(two(list, at - 1)).saturating_sub(1)
            }
            _ => {
                let length = usize::from(list[at]);
                if code == 0xc615 && length == 255 {
                    return all;
                }
                length
            }
        };
        if code >> 13 == 6 {
            at += 1;
        }
        all.push((code, part(list, at, length)));
        at += length;
    }
    all
}

struct Style {
    base: usize,
    para: Vec<u8>,
    look: Vec<u8>,
    name: String,
}

struct Run {
    from: u32,
    to: u32,
    style: usize,
    list: Rc<[u8]>,
}

fn run_at(runs: &[Run], at: u32) -> Option<&Run> {
    let index = runs.partition_point(|run| run.from <= at);
    runs.get(index.checked_sub(1)?).filter(|run| at < run.to)
}

struct Level {
    kind: u8,
    start: u32,
    text: String,
    para: Vec<u8>,
}

#[derive(Clone, Default)]
struct Column {
    right: f64,
    across: bool,
    under: bool,
    over: bool,
    edges: [Option<Edge>; 4],
    behind: Option<Colour>,
}

/// How a paragraph is, with what only Word says.
#[derive(Clone, Default)]
struct Around {
    shape: Shape,
    in_table: bool,
    ends_row: bool,
    deep: u32,
    list: u16,
    level: u8,
    left: f64,
    columns: Vec<Column>,
}

/// Letters that are special: what they stand for is somewhere else.
#[derive(Clone, Default)]
struct Special {
    is: bool,
    picture: Option<u32>,
    symbol: Option<(u16, u16)>,
    gone: bool,
}

struct Reader<'a> {
    main: &'a [u8],
    table: &'a [u8],
    data: &'a [u8],
    /// The pieces of the text: the first letter, where it is, and whether letters are one byte.
    pieces: Vec<(u32, u32, u32, bool)>,
    letters: Vec<Run>,
    paras: Vec<Run>,
    styles: Vec<Style>,
    fonts: Vec<(Rc<str>, bool)>,
    lists: HashMap<u32, Vec<Level>>,
    uses: Vec<u32>,
    /// Drawings by where they are in the text, with the size.
    drawings: HashMap<u32, (u32, (f64, f64))>,
    shapes: HashMap<u32, (Option<u32>, Option<u32>)>,
    pictures: Vec<Option<Vec<u8>>>,
    boxes: (u32, Vec<u32>),
    notes: HashMap<u32, usize>,
}

fn brc(bytes: &[u8], is_old: bool) -> Option<Edge> {
    let (width, kind, colour_of) = if is_old { (*bytes.first()?, *bytes.get(1)?, numbered(*bytes.get(2)?)) } else { (*bytes.get(4)?, *bytes.get(5)?, colour(bytes, 0)) };
    (!matches!(kind, 0 | 0xff)).then(|| Edge { width: (f64::from(width) / 8.0).clamp(0.25, 12.0), colour: colour_of.unwrap_or(BLACK), dash: matches!(kind, 6..=9 | 22) })
}

fn shade(bytes: &[u8]) -> Option<Colour> {
    // A pattern of this many parts in a hundred of the front colour.
    let (front, back) = (colour(bytes, 0).unwrap_or(BLACK), colour(bytes, 4));
    match two(bytes, 8) {
        0 => back,
        1 => Some(front),
        kind @ 2..=13 => Some(crate::colours::mixed(back.unwrap_or(WHITE), front, [0.05, 0.1, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.7, 0.75, 0.8, 0.9][usize::from(kind) - 2])),
        _ => back,
    }
}

impl<'a> Reader<'a> {
    fn table(&self, index: usize) -> &'a [u8] {
        let at = 0x9a + index * 8;
        part(self.table, four(self.main, at) as usize, four(self.main, at + 4) as usize)
    }

    /// Lists where each run of the file says its own looks.
    fn runs(&self, index: usize, is_para: bool) -> Vec<Run> {
        let list = self.table(index);
        let count = list.len().saturating_sub(4) / 8;
        let mut all = Vec::new();
        for page in 0..count {
            let number = four(list, (count + 1) * 4 + page * 4) & 0x3f_ffff;
            let page = part(self.main, number as usize * 512, 512);
            let Some(runs) = page.get(511).map(|count| usize::from(*count)) else { continue };
            for run in 0..runs {
                let (from, to) = (four(page, run * 4), four(page, run * 4 + 4));
                let start = (runs + 1) * 4 + run * if is_para { 13 } else { 1 };
                let at = usize::from(page.get(start).copied().unwrap_or(0)) * 2;
                let (mut style, mut own) = (0, &[][..]);
                if at > 0 && at < 511 {
                    let length = usize::from(page[at]);
                    if is_para {
                        let (from, length) = if length == 0 { (at + 2, usize::from(page[at + 1]) * 2) } else { (at + 1, length * 2 - 1) };
                        let whole = part(page, from, length);
                        style = usize::from(two(whole, 0));
                        own = part(whole, 2, whole.len());
                    } else {
                        own = part(page, at + 1, length);
                    }
                }
                all.push(Run { from, to, style, list: own.into() });
            }
        }
        all.sort_by_key(|run| run.from);
        all
    }

    fn read_styles(&mut self) {
        let list = self.table(1);
        let count = usize::from(two(list, 2));
        let base = usize::from(two(list, 4)).max(10);
        let mut at = 2 + usize::from(two(list, 0));
        for _ in 0..count {
            let length = usize::from(two(list, at));
            let own = part(list, at + 2, length);
            at += 2 + length;
            let mut style = Style { base: usize::from(two(own, 2) >> 4), para: Vec::new(), look: Vec::new(), name: String::new() };
            if own.len() > base {
                let letters = usize::from(two(own, base));
                style.name = wide(part(own, base + 2, letters * 2));
                let mut from = base + 2 + letters * 2 + 2;
                let kind = two(own, 2) & 0xf;
                for index in 0..usize::from(two(own, 4) & 0xf) {
                    let length = usize::from(two(own, from));
                    let list = part(own, from + 2, length);
                    match (kind, index) {
                        (1, 0) => style.para = part(list, 2, list.len()).to_vec(),
                        (1, 1) | (2, 0) => style.look = list.to_vec(),
                        _ => {}
                    }
                    from += 2 + length + length % 2;
                }
            }
            self.styles.push(style);
        }
    }

    fn line(&self, style: usize) -> Vec<&Style> {
        let mut all = Vec::new();
        let mut next = self.styles.get(style);
        while let Some(style) = next.filter(|_| all.len() < 20) {
            all.push(style);
            next = self.styles.get(style.base);
        }
        all.reverse();
        all
    }

    fn read_fonts(&mut self) {
        let list = self.table(15);
        let mut at = 4;
        while at < list.len() {
            let own = part(list, at, usize::from(list[at]) + 1);
            let name = wide(part(own, 40, own.len()));
            self.fonts.push((name.split('\0').next().unwrap_or("Arial").into(), own.get(4) == Some(&2)));
            at += own.len();
        }
    }

    fn read_lists(&mut self) {
        let list = self.table(73);
        let from = four(self.main, 0x9a + 73 * 8) as usize + list.len();
        let mut rest = part(self.table, from, self.table.len());
        for index in 0..usize::from(two(list, 0)) {
            let own = part(list, 2 + index * 28, 28);
            if own.len() < 28 || rest.len() < 28 {
                break;
            }
            let mut levels = Vec::new();
            for _ in 0..if own[26] & 1 == 1 { 1 } else { 9 } {
                if rest.len() < 30 {
                    break;
                }
                let (looks, para) = (usize::from(rest[24]), usize::from(rest[25]));
                let text = 28 + para + looks;
                let letters = usize::from(two(rest, text));
                levels.push(Level { kind: rest[4], start: four(rest, 0), text: wide(part(rest, text + 2, letters * 2)), para: part(rest, 28, para).to_vec() });
                rest = part(rest, text + 2 + letters * 2, rest.len());
            }
            self.lists.insert(four(own, 0), levels);
        }
        let list = self.table(74);
        self.uses = (0..four(list, 0).min(5000) as usize).map(|index| four(list, 4 + index * 16)).collect();
    }

    fn read_drawings(&mut self) {
        let list = self.table(40);
        let count = list.len().saturating_sub(4) / 30;
        for index in 0..count {
            let own = part(list, (count + 1) * 4 + index * 26, 26);
            let side = |at: usize| f64::from(four(own, at) as i32) / 20.0;
            self.drawings.insert(four(list, index * 4), (four(own, 0), ((side(12) - side(4)).max(5.0), (side(16) - side(8)).max(5.0))));
        }
        let list = self.table(50);
        let main = self.main;
        let (mut pictures, mut shapes) = (Vec::new(), HashMap::new());
        let mut at = 0;
        while at + 8 <= list.len() {
            let length = four(list, at + 4) as usize;
            let body = part(list, at + 8, length);
            records(body, &mut |kind, _, own, whole| match kind {
                0xf007 => pictures.push(pots::picture(whole).or_else(|| pots::picture(part(main, four(own, 28) as usize, main.len())))),
                0xf004 => {
                    let (mut id, mut picture, mut words) = (0, None, None);
                    records(own, &mut |kind, count, own, _| {
                        if kind == 0xf00a {
                            id = four(own, 0);
                        }
                        for (name, value) in options(kind, count, own) {
                            match name {
                                0x104 => picture = Some(value),
                                0x80 => words = Some(value >> 16),
                                _ => {}
                            }
                        }
                    });
                    shapes.insert(id, (picture, words));
                }
                _ => {}
            });
            // There is one byte between what is for all, and each of the drawings.
            at += 8 + length + 1;
        }
        (self.pictures, self.shapes) = (pictures, shapes);
        let list = self.table(56);
        let count = list.len().saturating_sub(4) / 26;
        self.boxes.1 = (0..=count).map(|at| four(list, at * 4)).collect();
    }

    fn para_changes(&self, around: &mut Around, list: &[u8], depth: usize) {
        let shape = &mut around.shape;
        for (code, own) in changes(list) {
            let on = own.first().is_some_and(|on| *on != 0);
            let byte = own.first().copied().unwrap_or(0);
            match code {
                0x2403 | 0x2461 => {
                    shape.align = match byte {
                        1 => Align::Middle,
                        2 => Align::Right,
                        3 | 5 => Align::Both,
                        _ => Align::Left,
                    }
                }
                0x840f | 0x845e => shape.left = twips(own),
                0x840e | 0x845d => shape.right = twips(own),
                0x8411 | 0x8460 => shape.first = twips(own),
                0xa413 => shape.before = twips(own),
                0xa414 => shape.after = twips(own),
                0x6412 => {
                    let line = f64::from(signed(own, 0));
                    shape.spacing = if signed(own, 2) != 0 { Spacing::Times((line / 240.0).clamp(0.2, 10.0)) } else if line < 0.0 { Spacing::Exactly(-line / 20.0) } else if line == 0.0 { Spacing::Times(1.0) } else { Spacing::AtLeast(line / 20.0) };
                }
                0x2406 => shape.keep_next = on,
                0x2407 => shape.page_before = on,
                0x246d => shape.close = on,
                0x2640 => shape.heading = if byte < 9 { byte + 1 } else { 0 },
                0xc60d | 0xc615 => {
                    let gone = usize::from(byte);
                    let from = 1 + gone * if code == 0xc615 { 4 } else { 2 };
                    let new = usize::from(own.get(from).copied().unwrap_or(0));
                    let removed: Vec<i16> = (0..gone).map(|at| signed(own, 1 + at * 2)).collect();
                    shape.tabs.retain(|tab| !removed.iter().any(|gone| (f64::from(*gone) / 20.0 - tab.at).abs() < 1.0));
                    for index in 0..new {
                        let kind = own.get(from + 1 + new * 2 + index).copied().unwrap_or(0);
                        shape.tabs.push(Tab { at: f64::from(signed(own, from + 1 + index * 2)) / 20.0, stop: match kind & 7 { 1 => Stop::Middle, 2 | 3 => Stop::Right, _ => Stop::Left }, fill: (kind >> 3 & 7 != 0).then_some('.') });
                    }
                    shape.tabs.sort_by(|a, b| a.at.total_cmp(&b.at));
                }
                0x6424..=0x6427 | 0xc64e..=0xc651 => {
                    let is_old = code < 0x7000;
                    let side = [0, 2, 1, 3][usize::from(code - if is_old { 0x6424 } else { 0xc64e })];
                    shape.edges[side] = brc(own, is_old);
                }
                0xc64d => shape.behind = shade(own),
                0x2416 => around.in_table = on,
                0x2417 => around.ends_row = on,
                0x6649 => around.deep = four(own, 0),
                0x244c => around.ends_row = around.ends_row || on && around.deep == 1,
                0x260a => around.level = byte.min(8),
                0x460b => around.list = two(own, 0),
                0x646b | 0x6646 if depth == 0 => {
                    let at = four(own, 0) as usize;
                    let list = part(self.data, at + 2, usize::from(two(self.data, at)));
                    return self.para_changes(around, list, 1);
                }
                0xd608 => {
                    let count = usize::from(byte);
                    around.left = f64::from(signed(own, 1)) / 20.0;
                    around.columns = (0..count)
                        .map(|index| {
                            let about = part(own, 1 + (count + 1) * 2 + index * 20, 20);
                            let flags = two(about, 0);
                            let edge = |at: usize| brc(part(about, at, 4), true);
                            Column { right: f64::from(signed(own, 3 + index * 2)) / 20.0, across: flags & 2 != 0, under: flags & 0x60 == 0x20, over: flags & 0x40 != 0, edges: [edge(4), edge(12), edge(8), edge(16)], behind: None }
                        })
                        .collect();
                }
                0xd609 => {
                    for (column, own) in around.columns.iter_mut().zip(own.chunks_exact(2)) {
                        let shading = two(own, 0);
                        column.behind = numbered((shading >> if shading >> 10 == 1 { 0 } else { 5 } & 31) as u8);
                    }
                }
                0xd612 | 0xd616 | 0xd60c => {
                    let first = match code {
                        0xd616 => 22,
                        0xd60c => 44,
                        _ => 0,
                    };
                    for (column, own) in around.columns.iter_mut().skip(first).zip(own.chunks_exact(10)) {
                        column.behind = shade(own).or(column.behind);
                    }
                }
                // Lines for every box that has none of its own.
                0xd605 | 0xd613 => {
                    let size = if code == 0xd605 { 4 } else { 8 };
                    let edge = |at: usize| brc(part(own, at * size, size), size == 4);
                    let [top, left, bottom, right, across, down] = std::array::from_fn(edge);
                    let count = around.columns.len();
                    for (index, column) in around.columns.iter_mut().enumerate() {
                        let usual = [across.clone().or(top.clone()), across.clone().or(bottom.clone()), if index == 0 { left.clone() } else { down.clone() }, if index + 1 == count { right.clone() } else { down.clone() }];
                        for (slot, usual) in column.edges.iter_mut().zip(usual) {
                            *slot = slot.take().or(usual);
                        }
                    }
                }
                // The real colour of a line on one side of each box.
                0xd61a..=0xd61d => {
                    let side = [0, 2, 1, 3][usize::from(code - 0xd61a)];
                    for (index, column) in around.columns.iter_mut().enumerate() {
                        if let (Some(edge), Some(colour)) = (&mut column.edges[side], colour(own, index * 4)) {
                            edge.colour = colour;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn around(&self, run: Option<&Run>) -> (Around, usize) {
        let mut around = Around::default();
        let Some(run) = run else { return (around, 0) };
        for style in self.line(run.style) {
            self.para_changes(&mut around, &style.para, 0);
        }
        // The built-in headings are the first styles that there are.
        if (1..=9).contains(&run.style) {
            around.shape.heading = run.style as u8;
        } else if self.styles.get(run.style).is_some_and(|style| style.name == "Title") {
            around.shape.heading = 0;
        }
        // How far in a list is can be said by the paragraph after that.
        let mut own = around.clone();
        self.para_changes(&mut own, &run.list, 0);
        if own.list > 0
            && let Some(level) = self.level(own.list, own.level)
        {
            self.para_changes(&mut around, &level.para, 0);
            self.para_changes(&mut around, &run.list, 0);
            own = around;
        }
        if !own.in_table {
            own.deep = 0;
        }
        (own, run.style)
    }

    fn level(&self, list: u16, level: u8) -> Option<&Level> {
        self.lists.get(self.uses.get(usize::from(list).checked_sub(1)?)?)?.get(usize::from(level))
    }

    fn look_changes(&self, look: &mut Look, special: &mut Special, list: &[u8], usual: &Look) {
        for (code, own) in changes(list) {
            let byte = own.first().copied().unwrap_or(0);
            let switch = |usual: bool| match byte {
                0x80 => usual,
                0x81 => !usual,
                on => on != 0,
            };
            match code {
                0x0835 => look.bold = switch(usual.bold),
                0x0836 => look.italic = switch(usual.italic),
                0x0837 => look.strike = switch(usual.strike),
                0x083a => look.small_capitals = switch(usual.small_capitals),
                0x083b => look.capitals = switch(usual.capitals),
                0x083c => look.hidden = switch(usual.hidden),
                0x2a3e => look.underline = byte != 0,
                0x2a42 => look.colour = numbered(byte).unwrap_or(BLACK),
                0x6870 => look.colour = colour(own, 0).unwrap_or(BLACK),
                0x4a43 => look.size = (f64::from(two(own, 0)) / 2.0).clamp(1.0, 1000.0),
                0x4a4f => {
                    if let Some((name, _)) = self.fonts.get(usize::from(two(own, 0))) {
                        look.font = name.clone();
                    }
                }
                0x2a48 => look.raised = [0, 1, -1][usize::from(byte.min(2))],
                0x2a0c => look.behind = numbered(byte),
                0xca71 => look.behind = shade(own),
                0x4a30 => {
                    for style in self.line(usize::from(two(own, 0))).into_iter().filter(|style| style.para.is_empty()) {
                        self.look_changes(look, &mut Special::default(), &style.look, usual);
                    }
                }
                0x0855 => special.is = byte != 0,
                0x6a03 => (special.picture, special.is) = (Some(four(own, 0)), true),
                0x6a09 => (special.symbol, special.is) = (Some((two(own, 0), two(own, 2))), true),
                0x0800 => special.gone = byte != 0,
                _ => {}
            }
        }
    }

    fn style_look(&self, style: usize) -> Look {
        let mut look = Look { font: self.fonts.first().map_or_else(|| "Times New Roman".into(), |(name, _)| name.clone()), size: 10.0, ..Look::default() };
        for style in self.line(style) {
            let usual = look.clone();
            self.look_changes(&mut look, &mut Special::default(), &style.look, &usual);
        }
        look
    }

    fn inline_picture(&self, at: u32) -> Option<Piece> {
        let whole = part(self.data, at as usize, four(self.data, at as usize) as usize);
        let head = usize::from(two(whole, 4));
        let size = |goal: usize, scale: usize| f64::from(two(whole, goal)) / 20.0 * f64::from(two(whole, scale)) / 1000.0;
        let size = (size(0x1c, 0x20), size(0x1e, 0x22));
        let name = if two(whole, 6) == 0x66 { 1 + usize::from(*whole.get(head)?) } else { 0 };
        let mut found = None;
        records(part(whole, head + name, whole.len()), &mut |_, _, _, whole| found = found.take().or_else(|| pots::picture(whole)));
        Some(Piece::Picture { bytes: found?, size: if size.0 > 1.0 && size.1 > 1.0 { size } else { (150.0, 100.0) }, words: String::new() })
    }

    /// Everything from one letter to another.
    fn read(&self, from: u32, to: u32, note: Option<usize>, depth: usize) -> Vec<Part> {
        let mut all: Vec<Part> = Vec::new();
        let mut lines = Lines::default();
        let mut after: Vec<Part> = Vec::new();
        let mut cell: Vec<Part> = Vec::new();
        let mut row: Vec<Vec<Part>> = Vec::new();
        let mut rows: Vec<(f64, Vec<Column>, Vec<Vec<Part>>)> = Vec::new();
        // Fields: what each is for, and whether that is still being said.
        let mut fields: Vec<(String, bool)> = Vec::new();
        let mut known: Option<(u32, u32, Look, Special)> = None;
        for (start, end, place, is_narrow) in &self.pieces {
            for at in (*start).max(from)..(*end).min(to) {
                let step = if *is_narrow { 1 } else { 2 };
                let place = place + (at - start) * step;
                let letter = if *is_narrow { u32::from(two(self.main, place as usize) & 0xff) } else { u32::from(two(self.main, place as usize)) };
                if !known.as_ref().is_some_and(|(from, to, ..)| (*from..*to).contains(&place)) {
                    let para = run_at(&self.paras, place);
                    let mut look = self.style_look(para.map_or(0, |run| run.style));
                    let mut special = Special::default();
                    let run = run_at(&self.letters, place);
                    if let Some(run) = run {
                        let usual = look.clone();
                        self.look_changes(&mut look, &mut special, &run.list, &usual);
                    }
                    let edge = |run: Option<&Run>| run.map_or((place, place + step), |run| (run.from, run.to));
                    let ((a, b), (c, d)) = (edge(para), edge(run));
                    known = Some((a.max(c), b.min(d), look, special));
                }
                let Some((.., look, special)) = &known else { continue };
                if special.gone {
                    continue;
                }
                let (hides, link) = {
                    let link = fields.iter().rev().find_map(|(said, _)| said.trim().strip_prefix("HYPERLINK").map(|rest| rest.split('"').nth(1).unwrap_or_else(|| rest.trim()).to_owned())).filter(|to| to.contains(':'));
                    (fields.iter().any(|(said, saying)| *saying || matches!(said.split_whitespace().next(), Some("PAGE" | "NUMPAGES"))), link)
                };
                match letter {
                    0x13 => fields.push((String::new(), true)),
                    0x14 => {
                        if let Some((said, saying)) = fields.last_mut() {
                            *saying = false;
                            match said.split_whitespace().next() {
                                Some("PAGE") => lines.pieces.push(Piece::PageNumber(look.clone())),
                                Some("NUMPAGES") => lines.pieces.push(Piece::PageCount(look.clone())),
                                _ => {}
                            }
                        }
                    }
                    0x15 => {
                        fields.pop();
                    }
                    // The end of a paragraph, or of a box in a table.
                    0x0d | 0x07 => {
                        let (around, style) = self.around(run_at(&self.paras, place));
                        let mut own = std::mem::take(&mut lines);
                        own.shape = around.shape.clone();
                        own.end = known.as_ref().map_or_else(|| self.style_look(style), |(.., look, _)| look.clone());
                        if let Some(level) = self.level(around.list, around.level) {
                            own.mark = mark_of(level, around.level);
                            own.shape.list = own.mark.as_ref().map(|_| (u32::from(around.list), around.level));
                        }
                        let in_table = around.in_table || around.deep > 0;
                        if !in_table && !rows.is_empty() {
                            all.push(table_of(std::mem::take(&mut rows)));
                        }
                        if around.ends_row && around.deep <= 1 {
                            if !around.columns.is_empty() {
                                rows.push((around.left, around.columns, std::mem::take(&mut row)));
                            }
                            (cell, after) = (Vec::new(), Vec::new());
                            continue;
                        }
                        let to = if in_table { &mut cell } else { &mut all };
                        to.push(Part::Lines(own));
                        to.append(&mut after);
                        if letter == 0x07 && around.deep <= 1 {
                            row.push(std::mem::take(&mut cell));
                        }
                    }
                    _ if fields.last().is_some_and(|(_, saying)| *saying) => {
                        if let (Some((said, _)), Some(letter)) = (fields.last_mut(), char::from_u32(letter)) {
                            said.push(letter);
                        }
                    }
                    _ if hides => {}
                    0x01 if special.is => lines.pieces.extend(special.picture.and_then(|at| self.inline_picture(at))),
                    0x02 if special.is => {
                        let number = note.or_else(|| self.notes.get(&at).copied());
                        if let Some(number) = number {
                            lines.say(&Look { raised: 1, ..look.clone() }, &number.to_string(), None);
                        }
                    }
                    0x08 if special.is => {
                        let Some((id, size)) = self.drawings.get(&(at - from)).filter(|_| from == 0) else { continue };
                        let Some((picture, words)) = self.shapes.get(id) else { continue };
                        if let Some(bytes) = picture.and_then(|number| self.pictures.get(number.checked_sub(1)? as usize)?.clone()) {
                            lines.pieces.push(Piece::Picture { bytes, size: *size, words: String::new() });
                        }
                        // Words in a box beside the others come after this paragraph.
                        if let Some(number) = words.and_then(|number| number.checked_sub(1)).filter(|_| depth == 0) {
                            let (start, places) = &self.boxes;
                            if let [first, next, ..] = places.get(number as usize..).unwrap_or_default() {
                                after.extend(self.read(start + first, start + next, None, 1));
                            }
                        }
                    }
                    0x28 if special.is && special.symbol.is_some() => {
                        let (font, letter) = special.symbol.unwrap_or_default();
                        let signs = self.fonts.get(usize::from(font)).is_some_and(|(_, signs)| *signs);
                        let letter = char::from_u32(u32::from(letter)).unwrap_or('•');
                        let letter = if signs { crate::fonts::plain_symbol(letter) } else { letter };
                        lines.say(&Look { font: "Arial".into(), ..look.clone() }, &letter.to_string(), link.as_deref());
                    }
                    0x0b => lines.say(look, "\n", None),
                    0x0c => lines.say(look, &PAGE.to_string(), None),
                    0x1e => lines.say(look, "\u{1e}", None),
                    0x09 => lines.say(look, "\t", link.as_deref()),
                    0..=0x1f => {}
                    0xd800..=0xdbff if !is_narrow => {
                        let pair = part(self.main, place as usize, 4);
                        lines.say(look, &wide(pair), link.as_deref());
                    }
                    0xdc00..=0xdfff => {}
                    letter => {
                        let said = if *is_narrow { narrow(&[letter as u8]) } else { char::from_u32(letter).map(String::from).unwrap_or_default() };
                        let signs = (0xf000..0xf100).contains(&letter);
                        let said = if signs { said.chars().map(crate::fonts::plain_symbol).collect() } else { said };
                        lines.say(look, &said, link.as_deref());
                    }
                }
            }
        }
        if !rows.is_empty() {
            all.push(table_of(rows));
        }
        if !lines.is_empty() {
            all.push(Part::Lines(lines));
        }
        all
    }
}

fn mark_of(level: &Level, own: u8) -> Option<Mark> {
    let text: String = level.text.chars().map(|c| if (c as u32) < 9 { format!("%{}", c as u32 + 1) } else { crate::fonts::plain_symbol(c).to_string() }).collect();
    let kind = match level.kind {
        0 | 22 => "decimal",
        1 => "upperRoman",
        2 => "lowerRoman",
        3 => "upperLetter",
        4 => "lowerLetter",
        255 => return None,
        _ => return Some(Mark { text: if text.is_empty() { "•".into() } else { text }, ..Mark::dot() }),
    };
    Some(Mark { text: if text.is_empty() { format!("%{}.", own + 1) } else { text }, kind, start: level.start })
}

/// A table from its rows, each with its own columns.
fn table_of(rows: Vec<(f64, Vec<Column>, Vec<Vec<Part>>)>) -> Part {
    let mut edges: Vec<f64> = rows.iter().flat_map(|(left, columns, _)| std::iter::once(*left).chain(columns.iter().map(|column| column.right))).collect();
    edges.sort_by(f64::total_cmp);
    edges.dedup_by(|a, b| (*a - *b).abs() < 1.5);
    let place = |x: f64| edges.iter().position(|edge| (edge - x).abs() < 1.5).unwrap_or(0);
    let columns = edges.windows(2).map(|two| two[1] - two[0]).collect();
    let rows = rows
        .iter()
        .map(|(left, columns, cells)| {
            let mut own: Vec<Cell> = Vec::new();
            let mut from = place(*left);
            for (index, column) in columns.iter().enumerate() {
                let to = place(column.right);
                let across = to.saturating_sub(from);
                from = to;
                if column.across && let Some(last) = own.last_mut() {
                    last.across += across;
                    continue;
                }
                own.push(Cell { parts: cells.get(index).cloned().unwrap_or_default(), across: across.max(1), under: column.under, over: column.over, behind: column.behind, edges: column.edges.clone() });
            }
            own
        })
        .collect();
    Part::Table { columns, rows }
}

/// Office's own drawings are records in records.
pub fn records<'b>(bytes: &'b [u8], what: &mut dyn FnMut(u16, u16, &'b [u8], &'b [u8])) {
    let mut waiting = vec![bytes];
    let mut count = 0;
    while let Some(bytes) = waiting.pop() {
        count += 1;
        if bytes.len() < 8 || count > 200_000 {
            continue;
        }
        let (own, kind, length) = (two(bytes, 0), two(bytes, 2), four(bytes, 4) as usize);
        let whole = part(bytes, 0, length.saturating_add(8));
        let body = part(bytes, 8, length);
        waiting.push(part(bytes, whole.len(), bytes.len()));
        if own & 0xf == 0xf && kind >= 0xf000 && kind != 0xf004 {
            waiting.push(body);
        }
        what(kind, own >> 4, body, whole);
    }
}

/// What a shape says about itself.
pub fn options(kind: u16, count: u16, own: &[u8]) -> Vec<(u16, u32)> {
    if !matches!(kind, 0xf00b | 0xf121 | 0xf122) {
        return Vec::new();
    }
    (0..usize::from(count)).map(|at| (two(own, at * 6) & 0x3fff, four(own, at * 6 + 2))).collect()
}

pub fn read(pots: &Pots) -> Result<Pack, Trouble> {
    let main = pots.get("WordDocument");
    let flags = two(main, 0x0a);
    if two(main, 0) != 0xa5ec || two(main, 2) < 0x00c1 {
        return Err(Trouble::Other);
    }
    if flags & 0x0100 != 0 {
        return Err(Trouble::Locked);
    }
    let table = pots.get(if flags & 0x0200 != 0 { "1Table" } else { "0Table" });
    let mut reader = Reader { main, table, data: pots.get("Data"), pieces: Vec::new(), letters: Vec::new(), paras: Vec::new(), styles: Vec::new(), fonts: Vec::new(), lists: HashMap::new(), uses: Vec::new(), drawings: HashMap::new(), shapes: HashMap::new(), pictures: Vec::new(), boxes: (0, Vec::new()), notes: HashMap::new() };
    let mut pieces = reader.table(33);
    while pieces.first() == Some(&1) {
        pieces = part(pieces, 3 + usize::from(two(pieces, 1)), pieces.len());
    }
    if pieces.first() != Some(&2) {
        return Err(Trouble::Damaged);
    }
    let list = part(pieces, 5, four(pieces, 1) as usize);
    let count = list.len().saturating_sub(4) / 12;
    for index in 0..count {
        let place = four(list, (count + 1) * 4 + index * 8 + 2);
        let is_narrow = place & 0x4000_0000 != 0;
        let place = place & 0x3fff_ffff;
        reader.pieces.push((four(list, index * 4), four(list, index * 4 + 4), if is_narrow { place / 2 } else { place }, is_narrow));
    }
    reader.letters = reader.runs(12, false);
    reader.paras = reader.runs(13, true);
    reader.read_styles();
    reader.read_fonts();
    reader.read_lists();
    reader.read_drawings();
    let counts: [u32; 7] = std::array::from_fn(|at| four(main, 0x4c + at * 4));
    // No file says more than it has room for.
    if counts.iter().map(|count| u64::from(*count)).sum::<u64>() > main.len() as u64 {
        return Err(Trouble::Damaged);
    }
    let [text, notes, edges, others, comments, ends, _] = counts;
    reader.boxes.0 = text + notes + edges + others + comments + ends;
    let mut number = 0;
    let mut stories = Vec::new();
    for (places, words, start, size) in [(2, 3, text, 2), (46, 47, text + notes + edges + others + comments, 2)] {
        let places = reader.table(places);
        let words = reader.table(words);
        for index in 0..places.len().saturating_sub(4) / (4 + size) {
            number += 1;
            reader.notes.insert(four(places, index * 4), number);
            stories.push((start + four(words, index * 4), start + four(words, index * 4 + 4), number));
        }
    }
    let mut parts = reader.read(0, text, None, 0);
    for (from, to, number) in stories {
        parts.extend(reader.read(from, to, Some(number), 0));
    }
    let mut paper = Paper { size: (612.0, 792.0), margins: [90.0, 72.0, 90.0, 72.0], from_edge: [36.0; 2], ..Paper::default() };
    let sections = reader.table(6);
    let count = sections.len().saturating_sub(4) / 16;
    if count > 0 {
        let at = four(sections, (count + 1) * 4 + 2) as usize;
        for (code, own) in changes(part(main, at.saturating_add(2), usize::from(two(main, at)))) {
            let points = twips(own).abs();
            match code {
                0xb01f => paper.size.0 = points.max(72.0),
                0xb020 => paper.size.1 = points.max(72.0),
                0xb021 => paper.margins[0] = points,
                0x9023 => paper.margins[1] = points,
                0xb022 => paper.margins[2] = points,
                0x9024 => paper.margins[3] = points,
                0xb017 => paper.from_edge[0] = points,
                0xb018 => paper.from_edge[1] = points,
                _ => {}
            }
        }
    }
    let list = reader.table(11);
    let edge = |index: usize| {
        let (from, to) = (four(list, index * 4), four(list, index * 4 + 4));
        let start = text + notes;
        let mut parts = if list.len() >= index * 4 + 8 && to > from { reader.read(start + from, start + to, None, 1) } else { Vec::new() };
        // Each one ends with an empty line that nobody sees.
        if parts.len() > 1 && matches!(parts.last(), Some(Part::Lines(lines)) if lines.is_empty()) {
            parts.pop();
        }
        parts
    };
    (paper.top, paper.bottom) = (edge(7), edge(9));
    plain::letter(&parts, &paper).ok_or(Trouble::Damaged)
}
