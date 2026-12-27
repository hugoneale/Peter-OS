//! PowerPoint files from 1997 to 2003.

use super::{
    doc::options,
    plain::{self, Lines, Mark, OneSlide, Piece, Thing, What},
    pots::{self, Pots, four, part, two, wide},
};
use crate::{
    canvas::{Area, BLACK, Colour, WHITE},
    pack::{Pack, Trouble},
    text::{Align, Edge, Look, Shape, Spacing},
};
use std::{collections::HashMap, rc::Rc};

/// One record: its kind, its number, and what is in it.
type Record<'a> = (u16, u16, &'a [u8]);

fn kids(mut bytes: &[u8]) -> Vec<Record<'_>> {
    let mut all = Vec::new();
    while bytes.len() >= 8 {
        let body = part(bytes, 8, four(bytes, 4) as usize);
        all.push((two(bytes, 2), two(bytes, 0) >> 4, body));
        bytes = &bytes[8 + body.len()..];
    }
    all
}

fn kid(bytes: &[u8], kind: u16) -> Option<&[u8]> {
    kids(bytes).into_iter().find(|(own, ..)| *own == kind).map(|(.., body)| body)
}

fn deep<'a>(bytes: &'a [u8], way: &[u16]) -> Option<&'a [u8]> {
    way.iter().try_fold(bytes, |bytes, kind| kid(bytes, *kind))
}

/// Reads numbers one after the other.
struct Next<'a>(&'a [u8]);

impl Next<'_> {
    fn two(&mut self) -> u16 {
        let own = two(self.0, 0);
        self.0 = part(self.0, 2, self.0.len());
        own
    }

    fn four(&mut self) -> u32 {
        let own = four(self.0, 0);
        self.0 = part(self.0, 4, self.0.len());
        own
    }
}

/// How paragraphs and letters are on one level.
#[derive(Clone)]
struct Level {
    shape: Shape,
    look: Look,
    left: f64,
    first: f64,
    dot: bool,
    sign: char,
    /// Its own colour is only known with the colours of the slide.
    colour: u32,
}

impl Default for Level {
    fn default() -> Self {
        Self { shape: Shape::default(), look: Look { size: 18.0, ..Look::default() }, left: 0.0, first: 0.0, dot: false, sign: '•', colour: 0x0100_0000 }
    }
}

/// Distances on slides are in parts of an inch: 576 to each.
fn eighths(value: u16) -> f64 {
    f64::from(value as i16) / 8.0
}

impl Level {
    fn para(&mut self, next: &mut Next) {
        let mask = next.four();
        let has = |bit: u32| mask >> bit & 1 == 1;
        if mask & 0xf != 0 {
            let flags = next.two();
            if has(0) {
                self.dot = flags & 1 != 0;
            }
        }
        if has(7) {
            self.sign = char::from_u32(u32::from(next.two())).filter(|sign| !sign.is_control()).unwrap_or('•');
        }
        if has(4) {
            next.two();
        }
        if has(6) {
            next.two();
        }
        if has(5) {
            next.four();
        }
        if has(11) {
            self.shape.align = match next.two() {
                1 => Align::Middle,
                2 => Align::Right,
                3 => Align::Both,
                _ => Align::Left,
            };
        }
        let mut spacing = |bit: u32| has(bit).then(|| next.two() as i16);
        if let Some(line) = spacing(12) {
            self.shape.spacing = if line >= 0 { Spacing::Times((f64::from(line) / 100.0).clamp(0.2, 10.0)) } else { Spacing::Exactly(f64::from(-line) / 8.0) };
        }
        // Less than nothing until the size of the letters is known.
        let from_letters = |space: i16| if space >= 0 { -f64::from(space) / 100.0 } else { f64::from(-i32::from(space)) / 8.0 };
        if let Some(space) = spacing(13) {
            self.shape.before = from_letters(space);
        }
        if let Some(space) = spacing(14) {
            self.shape.after = from_letters(space);
        }
        if has(8) {
            self.left = eighths(next.two());
        }
        if has(10) {
            self.first = eighths(next.two());
        }
        if has(15) {
            next.two();
        }
        if has(20) {
            for _ in 0..next.two().min(100) {
                next.four();
            }
        }
        if has(16) {
            next.two();
        }
        if mask & 0xe_0000 != 0 {
            next.two();
        }
        if has(21) {
            next.two();
        }
    }

    fn letters(&mut self, next: &mut Next, fonts: &[Rc<str>]) {
        let mask = next.four();
        let has = |bit: u32| mask >> bit & 1 == 1;
        if mask & 0xffff != 0 {
            let flags = next.two();
            for (bit, slot) in [(0, &mut self.look.bold), (1, &mut self.look.italic), (2, &mut self.look.underline)] {
                if has(bit) {
                    *slot = flags >> bit & 1 == 1;
                }
            }
        }
        if has(16) {
            if let Some(font) = fonts.get(usize::from(next.two())) {
                self.look.font = font.clone();
            }
        }
        for bit in [21, 22, 23] {
            if has(bit) {
                next.two();
            }
        }
        if has(17) {
            self.look.size = f64::from(next.two()).clamp(1.0, 4000.0);
        }
        if has(18) {
            self.colour = next.four();
        }
        if has(19) {
            self.look.raised = (next.two() as i16).signum() as i8;
        }
    }
}

type Levels = Vec<Level>;

struct Master<'a> {
    body: &'a [u8],
    colours: [Colour; 8],
    /// How each kind of words is.
    texts: HashMap<u16, Levels>,
}

struct Reader {
    fonts: Vec<Rc<str>>,
    pictures: Vec<Option<Vec<u8>>>,
    links: HashMap<u32, String>,
    others: Levels,
}

/// A colour of a letter: its own, or one of the eight of the slide.
fn letter_colour(code: u32, colours: &[Colour; 8]) -> Colour {
    match code >> 24 {
        0xfe => [code as u8, (code >> 8) as u8, (code >> 16) as u8],
        index @ 0..=7 => colours[index as usize],
        _ => colours[1],
    }
}

fn shape_colour(code: u32, colours: &[Colour; 8]) -> Option<Colour> {
    match code >> 24 {
        flags if flags & 8 != 0 => colours.get((code & 0xff) as usize).copied(),
        flags if flags & 0x10 != 0 => None,
        _ => Some([code as u8, (code >> 8) as u8, (code >> 16) as u8]),
    }
}

fn colours_of(slide: &[u8]) -> Option<[Colour; 8]> {
    let own = kids(slide).into_iter().find(|(kind, number, _)| (*kind, *number) == (0x07f0, 1))?.2;
    Some(std::array::from_fn(|at| [own.get(at * 4), own.get(at * 4 + 1), own.get(at * 4 + 2)].map(|part| part.copied().unwrap_or(0))))
}

fn shape_name(kind: u16) -> &'static str {
    match kind {
        2 => "roundRect",
        3 => "ellipse",
        4 => "diamond",
        5 => "triangle",
        6 => "rtTriangle",
        7 => "parallelogram",
        8 => "trapezoid",
        9 => "hexagon",
        10 => "octagon",
        11 => "plus",
        12 => "star5",
        13 => "rightArrow",
        15 => "homePlate",
        20 | 32..=40 => "line",
        55 => "chevron",
        56 => "pentagon",
        58 => "star8",
        62 => "wedgeRoundRectCallout",
        66 => "leftArrow",
        67 => "downArrow",
        68 => "upArrow",
        187 => "star4",
        _ => "rect",
    }
}

/// From places in a group to places on the slide.
#[derive(Clone, Copy)]
struct Map {
    x: f64,
    y: f64,
    across: f64,
    down: f64,
}

impl Reader {
    fn levels(&self, bytes: &[u8], kind: u16, base: Option<&Levels>) -> Levels {
        let mut next = Next(bytes);
        let count = next.two().min(5);
        let mut all: Levels = base.cloned().unwrap_or_default();
        for index in 0..usize::from(count) {
            if kind >= 5 {
                next.two();
            }
            if all.len() <= index {
                all.push(all.last().cloned().unwrap_or_default());
            }
            all[index].para(&mut next);
            all[index].letters(&mut next, &self.fonts);
        }
        all
    }

    /// Words with their looks, as the records that are next to each other have them.
    fn lines(&self, records: &[Record], levels: &Levels, colours: &[Colour; 8], number: u32) -> Vec<Lines> {
        let mut text: Vec<char> = Vec::new();
        let mut looks: &[u8] = &[];
        let mut numbers = Vec::new();
        let mut links: Vec<(u32, u32, String)> = Vec::new();
        let mut waiting = None;
        for (kind, _, own) in records {
            match kind {
                0x0fa0 => text = wide(own).chars().collect(),
                0x0fa8 => text = own.iter().map(|byte| char::from(*byte)).collect(),
                0x0fa1 => looks = own,
                0x0fd8 => numbers.push(four(own, 0)),
                0x0ff2 => waiting = kid(own, 0x0ff3).and_then(|about| self.links.get(&four(about, 4))),
                0x0fdf => {
                    if let Some(link) = waiting.take() {
                        links.push((four(own, 0), four(own, 4), link.clone()));
                    }
                }
                _ => {}
            }
        }
        let usual = levels.first().cloned().unwrap_or_default();
        let level_of = |level: usize| levels.get(level).or(levels.last()).cloned().unwrap_or_default();
        let count = text.len() + 1;
        let mut next = Next(looks);
        // Each paragraph and then each letter, with how it is.
        let mut paras: Vec<(usize, usize, Level)> = Vec::new();
        let mut at = 0;
        while at < count && !next.0.is_empty() {
            let length = (next.four() as usize).clamp(1, count);
            let level = usize::from(next.two().min(4));
            let mut own = level_of(level);
            own.para(&mut next);
            at += length;
            paras.push((at, level, own));
        }
        let mut runs: Vec<(usize, &[u8])> = Vec::new();
        at = 0;
        while at < count && !next.0.is_empty() {
            let length = (next.four() as usize).clamp(1, count);
            runs.push((at, next.0));
            Level::default().letters(&mut next, &self.fonts);
            at += length;
        }
        let mut all = Vec::new();
        let mut lines = Lines::default();
        for at in 0..count {
            let (level, para) = paras.iter().find(|(end, ..)| at < *end).map_or((0, &usual), |(_, level, own)| (*level, own));
            let mut own = para.clone();
            if let Some((_, looks)) = runs.iter().rev().find(|(from, _)| *from <= at) {
                own.letters(&mut Next(looks), &self.fonts);
            }
            own.look.colour = letter_colour(own.colour, colours);
            match text.get(at) {
                None | Some('\r') => {
                    let mut own_lines = std::mem::take(&mut lines);
                    let size = own_lines.pieces.iter().filter_map(|piece| if let Piece::Words { look, .. } = piece { Some(look.size) } else { None }).fold(0.0, f64::max);
                    let size = if size > 0.0 { size } else { own.look.size };
                    let mut shape = own.shape.clone();
                    for space in [&mut shape.before, &mut shape.after] {
                        if *space < 0.0 {
                            *space *= -size * 1.2;
                        }
                    }
                    (shape.left, shape.first) = (own.left, own.first - own.left);
                    if own.dot && !own_lines.is_empty() {
                        own_lines.mark = Some(Mark { text: crate::fonts::plain_symbol(own.sign).into(), ..Mark::dot() });
                        shape.list = Some((1, level as u8));
                    } else if !own.dot && shape.first < 0.0 {
                        shape.first = 0.0;
                    }
                    own_lines.end = own.look;
                    own_lines.shape = shape;
                    all.push(own_lines);
                }
                Some('*') if numbers.contains(&(at as u32)) => lines.pieces.push(if number > 0 { Piece::PageNumber(own.look) } else { Piece::Words { look: own.look, text: "*".into(), link: None } }),
                Some('\u{b}') => lines.say(&own.look, "\n", None),
                Some(letter) => {
                    let link = links.iter().find(|(from, to, _)| (*from as usize..*to as usize).contains(&at)).map(|(.., link)| link.as_str());
                    if link.is_some() {
                        (own.look.underline, own.look.colour) = (true, colours[6]);
                    }
                    let signs = (0xf000..0xf100).contains(&(*letter as u32));
                    lines.say(&own.look, &if signs { crate::fonts::plain_symbol(*letter) } else { *letter }.to_string(), link);
                }
            }
        }
        all
    }

    #[allow(clippy::too_many_arguments)]
    fn group(&self, bytes: &[u8], map: Map, master: &Master, colours: &[Colour; 8], outline: &[Vec<Record>], number: u32, on_master: bool, all: &mut Vec<Thing>, depth: usize) {
        let mut map = map;
        for (index, (kind, _, own)) in kids(bytes).into_iter().enumerate() {
            if kind == 0xf003 && depth < 30 {
                self.group(own, map, master, colours, outline, number, on_master, all, depth + 1);
            }
            if kind != 0xf004 {
                continue;
            }
            // The first in a group says where all of the group goes.
            if index == 0 && let Some(inner) = kid(own, 0xf009) {
                let [left, top, right, bottom] = [0, 4, 8, 12].map(|at| f64::from(four(inner, at) as i32));
                if let Some([x, y, w, h]) = area_of(own, map).filter(|_| depth > 0) {
                    let (across, down) = (w / (right - left).max(1.0), h / (bottom - top).max(1.0));
                    map = Map { x: x - left * across, y: y - top * down, across, down };
                }
                continue;
            }
            all.extend(self.thing(own, map, master, colours, outline, number, on_master));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn thing(&self, own: &[u8], map: Map, master: &Master, colours: &[Colour; 8], outline: &[Vec<Record>], number: u32, on_master: bool) -> Option<Thing> {
        let list = kids(own);
        let (_, kind, about) = *list.iter().find(|(kind, ..)| *kind == 0xf00a)?;
        let flags = four(about, 4);
        let place = kid(own, 0xf011).and_then(|data| kid(data, 0x0bc3)).map(|place| place.get(4).copied().unwrap_or(0));
        if flags & 0x400 != 0 || on_master && place.is_some() {
            return None;
        }
        let area = area_of(own, map)?;
        let settings: HashMap<u16, u32> = list.iter().flat_map(|(kind, count, own)| options(*kind, *count, own)).collect();
        let get = |name: u16| settings.get(&name).copied();
        // Whether something is on, when it is said at all.
        let switch = |name: u16, bit: u32, usual: bool| get(name).filter(|value| value >> (bit + 16) & 1 == 1).map_or(usual, |value| value >> bit & 1 == 1);
        let mut turn = f64::from(get(4).unwrap_or(0) as i32) / 65_536.0;
        turn = turn.rem_euclid(360.0);
        let mut area = area;
        // When it lies on its side, the place is said as if it stood up.
        if (45.0..135.0).contains(&turn) || (225.0..315.0).contains(&turn) {
            let [x, y, w, h] = area;
            area = [x + (w - h) / 2.0, y + (h - w) / 2.0, h, w];
        }
        let words = kid(own, 0xf00d);
        let is_box = matches!(kind, 202 | 0) || place.is_some() || kind == 75;
        let is_line = shape_name(kind) == "line";
        let fill = switch(0x1bf, 4, !is_box && !is_line).then(|| shape_colour(get(0x181).unwrap_or(0x0800_0004), colours)).flatten();
        let edge = switch(0x1ff, 3, !is_box).then(|| Edge { width: f64::from(get(0x1cb).unwrap_or(9525)) / 12_700.0, colour: get(0x1c0).map_or(Some(colours[1]), |code| shape_colour(code, colours)).unwrap_or(BLACK), dash: get(0x1ce).is_some_and(|dash| dash > 0) });
        let picture = get(0x104).and_then(|number| self.pictures.get(number.checked_sub(1)? as usize)?.clone());
        let what = match picture {
            Some(bytes) => What::Picture(bytes),
            None if kind == 75 => return Some(Thing::lost("A picture or a chart", area)),
            None => {
                let mut records: Vec<Record> = words.map(kids).unwrap_or_default();
                let mut kind_of = records.iter().find(|(kind, ..)| *kind == 0x0f9f).map_or(4, |(.., own)| four(own, 0) as u16);
                if let Some((.., index)) = records.iter().find(|(kind, ..)| *kind == 0x0f9e) {
                    let own = outline.get(four(index, 0) as usize)?;
                    kind_of = own.first().map_or(kind_of, |(.., own)| four(own, 0) as u16);
                    records = own.iter().chain(&records).copied().collect();
                }
                let levels = master.texts.get(&kind_of).or_else(|| master.texts.get(&match kind_of { 6 => 0, 5 | 7 | 8 => 1, kind => kind })).unwrap_or(&self.others);
                let has_words = records.iter().any(|(kind, _, own)| matches!(kind, 0x0fa0 | 0x0fa8) && !own.is_empty());
                let lines = if has_words { self.lines(&records, levels, colours, number) } else { Vec::new() };
                if lines.is_empty() && fill.is_none() && edge.is_none() && place.is_none() {
                    return None;
                }
                What::Words {
                    lines,
                    shape: shape_name(kind).into(),
                    fill,
                    edge,
                    high: match get(0x87).unwrap_or(match place {
                        Some(0x0d | 0x01) => 1,
                        _ => 0,
                    }) {
                        1 | 4 => Align::Middle,
                        2 | 5 => Align::Right,
                        _ => Align::Left,
                    },
                }
            }
        };
        Some(Thing {
            what,
            area,
            turn,
            flip: (flags & 0x40 != 0, flags & 0x80 != 0),
            name: match place {
                Some(0x0d | 0x0f) => "Title",
                Some(0x10) => "Words under the title",
                Some(_) => "Words",
                None => "Shape",
            }
            .into(),
            place: match place {
                Some(0x0d | 0x0f) => Some("title"),
                Some(0x10) => Some("subTitle"),
                Some(0x0e | 0x13..=0x19) => Some("body"),
                _ => None,
            },
        })
    }
}

fn area_of(shape: &[u8], map: Map) -> Option<Area> {
    let (x, y, right, bottom) = if let Some(own) = kid(shape, 0xf010) {
        let [top, left, right, bottom] = if own.len() >= 16 { [0, 4, 8, 12].map(|at| f64::from(four(own, at) as i32)) } else { [0, 2, 4, 6].map(|at| f64::from(two(own, at) as i16)) };
        return Some([left / 8.0, top / 8.0, (right - left) / 8.0, (bottom - top) / 8.0]);
    } else {
        let own = kid(shape, 0xf00f)?;
        let [left, top, right, bottom] = [0, 4, 8, 12].map(|at| f64::from(four(own, at) as i32));
        (left, top, right, bottom)
    };
    Some([map.x + x * map.across, map.y + y * map.down, (right - x) * map.across, (bottom - y) * map.down])
}

/// The colour or the picture behind a slide.
fn behind(reader: &Reader, slide: &[u8], colours: &[Colour; 8]) -> Option<(Option<Colour>, Option<Vec<u8>>)> {
    let drawing = deep(slide, &[0x040c, 0xf002])?;
    let own = kids(drawing).into_iter().find(|(kind, _, own)| *kind == 0xf004 && kid(own, 0xf00a).is_some_and(|about| four(about, 4) & 0x400 != 0))?.2;
    let settings: HashMap<u16, u32> = kids(own).iter().flat_map(|(kind, count, own)| options(*kind, *count, own)).collect();
    // Kinds 2 and 3 are pictures.
    let picture = settings.get(&0x186).filter(|_| matches!(settings.get(&0x180), Some(2 | 3))).and_then(|number| reader.pictures.get(number.checked_sub(1)? as usize)?.clone());
    Some((settings.get(&0x181).map_or(Some(colours[0]), |code| shape_colour(*code, colours)), picture))
}

pub fn read(pots: &Pots) -> Result<Pack, Trouble> {
    let whole = pots.get("PowerPoint Document");
    let user = pots.get("Current User");
    if four(user, 12) == 0xf3d1_c4df {
        return Err(Trouble::Locked);
    }
    // Where every part is now. The newest is found first.
    let mut places: HashMap<u32, usize> = HashMap::new();
    let mut edit = four(user, 16) as usize;
    let mut main = None;
    for _ in 0..10_000 {
        let own = part(whole, edit.saturating_add(8), 28);
        if two(whole, edit.saturating_add(2)) != 0x0ff5 || own.len() < 20 {
            break;
        }
        main.get_or_insert(four(own, 16));
        let at = four(own, 12) as usize;
        let mut list = Next(part(whole, at.saturating_add(8), four(whole, at.saturating_add(4)) as usize));
        while !list.0.is_empty() {
            let first = list.four();
            for index in 0..first >> 20 {
                let place = list.four() as usize;
                places.entry((first & 0xf_ffff) + index).or_insert(place);
            }
        }
        edit = four(own, 8) as usize;
        if edit == 0 {
            break;
        }
    }
    let get = |id: u32| places.get(&id).map(|at| part(whole, at.saturating_add(8), four(whole, at.saturating_add(4)) as usize));
    let main = main.and_then(get).ok_or(Trouble::Damaged)?;
    let size = kid(main, 0x03e9).map_or((720.0, 540.0), |about| (f64::from(four(about, 0)) / 8.0, f64::from(four(about, 4)) / 8.0));
    let mut reader = Reader { fonts: Vec::new(), pictures: Vec::new(), links: HashMap::new(), others: vec![Level::default()] };
    let around = kid(main, 0x03f2).unwrap_or_default();
    reader.fonts = kid(around, 0x07d5).map(kids).unwrap_or_default().into_iter().filter(|(kind, ..)| *kind == 0x0fb7).map(|(.., own)| wide(part(own, 0, 64)).split('\0').next().unwrap_or("Arial").into()).collect();
    if let Some((.., own)) = kids(around).into_iter().find(|(kind, number, _)| (*kind, *number) == (0x0fa3, 4)) {
        reader.others = reader.levels(own, 4, None);
    }
    let stored = pots.get("Pictures");
    if let Some(list) = deep(main, &[0x040b, 0xf000, 0xf001]) {
        reader.pictures = kids(list).into_iter().map(|(_, _, own)| pots::picture(part(stored, four(own, 28) as usize, stored.len()))).collect();
    }
    for (kind, _, own) in kid(main, 0x0409).map(kids).unwrap_or_default() {
        if kind == 0x0fd7 && let Some(id) = kid(own, 0x0fd3) {
            let to = kids(own).into_iter().filter(|(kind, number, _)| (*kind, *number) == (0x0fba, 1)).map(|(.., own)| wide(own)).find(|to| to.contains(':'));
            reader.links.extend(to.map(|to| (four(id, 0), to)));
        }
    }
    let mut masters: HashMap<u32, Master> = HashMap::new();
    let mut found: Vec<(u32, Vec<Vec<Record>>)> = Vec::new();
    for (kind, number, own) in kids(main) {
        if kind != 0x0ff0 {
            continue;
        }
        for record in kids(own) {
            let (kind, _, own) = record;
            match (number, kind) {
                (1, 0x03f3) => {
                    let Some(body) = get(four(own, 0)) else { continue };
                    let mut texts: HashMap<u16, Levels> = HashMap::new();
                    for (kind, number, own) in kids(body) {
                        if kind == 0x0fa3 {
                            let base = match number {
                                5 | 7 | 8 => texts.get(&1),
                                6 => texts.get(&0),
                                _ => Some(&reader.others),
                            };
                            let levels = reader.levels(own, number, base);
                            texts.insert(number, levels);
                        }
                    }
                    masters.insert(four(own, 12), Master { body, colours: colours_of(body).unwrap_or([WHITE, BLACK, [128; 3], BLACK, [187, 224, 227], [51, 51, 153], [0, 153, 153], [153, 204, 0]]), texts });
                }
                (0, 0x03f3) => found.push((four(own, 0), Vec::new())),
                (0, 0x0f9f) => {
                    if let Some((_, texts)) = found.last_mut() {
                        texts.push(vec![record]);
                    }
                }
                (0, _) => {
                    if let Some(text) = found.last_mut().and_then(|(_, texts)| texts.last_mut()) {
                        text.push(record);
                    }
                }
                _ => {}
            }
        }
    }
    let nothing = Master { body: &[], colours: [WHITE, BLACK, [128; 3], BLACK, [187, 224, 227], [51, 51, 153], [0, 153, 153], [153, 204, 0]], texts: HashMap::new() };
    let mut slides = Vec::new();
    for (index, (id, outline)) in found.iter().enumerate() {
        let Some(body) = get(*id) else { continue };
        let about = kid(body, 0x03ef).unwrap_or_default();
        let flags = two(about, 20);
        let of = four(about, 12);
        // A slide for a title has a master of its own, which has another behind it.
        let master = masters.get(&of).unwrap_or(&nothing);
        let base = kid(master.body, 0x03ef).map(|about| four(about, 12)).and_then(|of| masters.get(&of));
        let looks = if master.texts.is_empty() { base.unwrap_or(master) } else { master };
        let colours = if flags & 2 != 0 { master.colours } else { colours_of(body).unwrap_or(master.colours) };
        let mut slide = OneSlide::default();
        let paper = if flags & 4 != 0 { behind(&reader, master.body, &colours) } else { behind(&reader, body, &colours) };
        (slide.behind, slide.picture) = paper.unwrap_or((Some(colours[0]), None));
        slide.behind = slide.behind.filter(|colour| *colour != WHITE);
        let map = Map { x: 0.0, y: 0.0, across: 0.125, down: 0.125 };
        let number = index as u32 + 1;
        if flags & 1 != 0 && let Some(drawing) = deep(master.body, &[0x040c, 0xf002]) {
            reader.group(drawing, map, looks, &colours, &[], number, true, &mut slide.things, 0);
        }
        if let Some(drawing) = deep(body, &[0x040c, 0xf002]) {
            reader.group(drawing, map, looks, &colours, outline, number, false, &mut slide.things, 0);
        }
        slides.push(slide);
    }
    if slides.is_empty() {
        return Err(Trouble::Damaged);
    }
    plain::slides(&slides, size).ok_or(Trouble::Damaged)
}
