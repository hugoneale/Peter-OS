//! Writing with its looks, and setting it out in lines.

use crate::{
    canvas::{BLACK, Canvas, Colour, Glyph, Picture},
    fonts::{self, Face},
    xml::Element,
};
use std::rc::Rc;

/// Stands for something in the writing that is not a letter.
pub const THING: char = '\u{fffc}';
/// A new line in the same paragraph, and a new page.
pub const LINE: char = '\n';
pub const PAGE: char = '\u{c}';

/// How letters look, once every style has had its say.
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub font: Rc<str>,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub colour: Colour,
    pub behind: Option<Colour>,
    /// 1 is raised, and -1 is lowered.
    pub raised: i8,
    pub capitals: bool,
    pub small_capitals: bool,
    pub hidden: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { font: "Arial".into(), size: 12.0, bold: false, italic: false, underline: false, strike: false, colour: BLACK, behind: None, raised: 0, capitals: false, small_capitals: false, hidden: false }
    }
}

impl Look {
    pub fn face(&self) -> Rc<Face> {
        fonts::face(&self.font, self.bold, self.italic)
    }

    /// Above the line and below it, with the room a font wants between lines.
    pub fn height(&self) -> (f64, f64) {
        let face = self.face();
        ((face.ascent + face.gap / 2.0) * self.size, (face.descent + face.gap / 2.0) * self.size)
    }

    fn shown_size(&self) -> f64 {
        if self.raised == 0 { self.size } else { self.size * 0.65 }
    }

    fn lifted(&self) -> f64 {
        match self.raised {
            1.. => self.size * 0.35,
            0 => 0.0,
            _ => -self.size * 0.14,
        }
    }
}

#[derive(Clone)]
pub enum Thing {
    /// A picture on the line, with its size.
    Picture { picture: Option<Rc<Picture>>, size: (f64, f64), crop: [f64; 4] },
    /// Kept for saving, and not seen: a bookmark, a comment, or part of a field.
    Kept,
    /// Words that the program works out, such as the number of the page.
    Worked(Worked),
    /// The number of a note at the end.
    Note(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Worked {
    Page,
    Pages,
}

/// What letters next to each other share. `raw` is the file's own way to say it.
#[derive(Clone)]
pub struct Style {
    pub raw: Element,
    /// What the letters are inside, such as a link.
    pub inside: Option<Rc<Element>>,
    pub look: Look,
    pub thing: Option<Thing>,
}

impl Style {
    pub fn is_seen(&self) -> bool {
        !self.look.hidden && !matches!(self.thing, Some(Thing::Kept))
    }
}

#[derive(Clone)]
pub struct Letter {
    pub c: char,
    pub style: Rc<Style>,
}

impl Letter {
    pub fn is_seen(&self) -> bool {
        self.c != THING || self.style.is_seen()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Middle,
    Right,
    Both,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spacing {
    /// Compared with what the letters need.
    Times(f64),
    Exactly(f64),
    AtLeast(f64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    Left,
    Middle,
    Right,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tab {
    pub at: f64,
    pub stop: Stop,
    /// What fills the space, such as dots.
    pub fill: Option<char>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Edge {
    pub width: f64,
    pub colour: Colour,
    pub dash: bool,
}

/// How a paragraph is set out.
#[derive(Clone, PartialEq, Debug)]
pub struct Shape {
    pub align: Align,
    pub left: f64,
    pub right: f64,
    /// How much further in the first line starts.
    pub first: f64,
    pub before: f64,
    pub after: f64,
    pub spacing: Spacing,
    pub tabs: Vec<Tab>,
    pub keep_next: bool,
    pub page_before: bool,
    /// No space between paragraphs of the same style.
    pub close: bool,
    pub style: Rc<str>,
    /// 1 for the most important heading, and 0 for ordinary writing.
    pub heading: u8,
    /// The number or dot at the start.
    pub label: Option<(Rc<str>, Look)>,
    /// The list that it is in, and how deep.
    pub list: Option<(u32, u8)>,
    pub numbered: bool,
    /// Top, bottom, left and right.
    pub edges: [Option<Edge>; 4],
    pub behind: Option<Colour>,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            align: Align::Left,
            left: 0.0,
            right: 0.0,
            first: 0.0,
            before: 0.0,
            after: 0.0,
            spacing: Spacing::Times(1.0),
            tabs: Vec::new(),
            keep_next: false,
            page_before: false,
            close: false,
            style: "".into(),
            heading: 0,
            label: None,
            list: None,
            numbered: false,
            edges: Default::default(),
            behind: None,
        }
    }
}

/// One line of a paragraph. Places are from its own left side.
#[derive(Clone, Debug)]
pub struct Row {
    pub from: usize,
    pub to: usize,
    pub x: f64,
    pub top: f64,
    pub height: f64,
    /// From the top to where the letters stand.
    pub base: f64,
    /// Where each letter starts, and where the last one ends.
    pub xs: Vec<f32>,
    /// The number or dot before the first line, at this place.
    pub label: Option<f64>,
}

impl Row {
    pub fn at(&self, letter: usize) -> f64 {
        self.x + f64::from(self.xs[letter.clamp(self.from, self.to) - self.from])
    }

    /// The place between letters that is nearest.
    pub fn nearest(&self, x: f64, letters: &[Letter]) -> usize {
        let x = (x - self.x) as f32;
        let mut best = (f32::MAX, self.from);
        for (index, at) in self.xs.iter().enumerate() {
            let place = self.from + index;
            // Never after the space or the break that ends a line.
            if index > 0 && place == self.to && place > self.from && (letters.get(place).is_some() || matches!(letters.get(place - 1), Some(Letter { c: LINE | PAGE, .. }))) {
                break;
            }
            if (at - x).abs() < best.0 {
                best = ((at - x).abs(), place);
            }
        }
        best.1
    }
}

/// The letter that is drawn, which can be a capital for a small one.
fn shown(letter: &Letter) -> (char, f64) {
    let look = &letter.style.look;
    let size = look.shown_size();
    if (look.capitals || look.small_capitals) && letter.c.is_lowercase() {
        let mut large = letter.c.to_uppercase();
        if let (Some(first), None) = (large.next(), large.next()) {
            return (first, if look.capitals { size } else { size * 0.8 });
        }
    }
    (letter.c, size)
}

/// How wide a letter is, or a picture.
pub fn width(letter: &Letter) -> f64 {
    if !letter.is_seen() || letter.style.look.hidden {
        return 0.0;
    }
    match letter.c {
        THING => match &letter.style.thing {
            Some(Thing::Picture { size, .. }) => size.0,
            Some(Thing::Worked(_)) => letter.style.look.size * 0.56,
            Some(Thing::Note(number)) => letter.style.look.size * 0.37 * number.to_string().len() as f64,
            _ => 0.0,
        },
        LINE | PAGE | '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{feff}' => 0.0,
        _ => {
            let (c, size) = shown(letter);
            let c = plain(c);
            let face = letter.style.look.face();
            face.glyph(c).or_else(|| fonts::spare(c)?.glyph(c)).map_or(0.6, |(_, wide)| wide) * size
        }
    }
}

/// Letters that are drawn as another.
fn plain(c: char) -> char {
    match c {
        '\u{a0}' | '\u{2002}'..='\u{200a}' | '\u{202f}' => ' ',
        '\u{2011}' => '-',
        '\u{f000}'..='\u{f0ff}' => fonts::plain_symbol(c),
        c => c,
    }
}

/// Whether a line may end between these two.
fn may_break(before: char, after: char) -> bool {
    let wide = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}');
    if after == ' ' {
        return false;
    }
    match before {
        ' ' | '\t' | '\u{200b}' | '\u{ad}' | '\u{2002}'..='\u{2006}' | '\u{2008}'..='\u{200a}' => true,
        '-' | '\u{2010}' | '\u{2013}' | '\u{2014}' => after.is_alphabetic() || wide(after),
        _ => (wide(before) || wide(after)) && !matches!(after, '、' | '。' | '，' | '）' | '」' | '！' | '？' | '.' | ',' | ')'),
    }
}

/// Sets a paragraph out in lines. `room` says where a line that starts this far
/// down, and is this tall, may be: its left side and how wide it can be.
pub fn rows(letters: &[Letter], end: &Look, shape: &Shape, room: &mut dyn FnMut(f64, f64) -> (f64, f64)) -> Vec<Row> {
    let widths: Vec<f64> = letters.iter().map(width).collect();
    let mut rows = Vec::new();
    let (mut from, mut top) = (0, 0.0);
    loop {
        let first = rows.is_empty();
        let tall = letters.get(from).map_or(end, |letter| &letter.style.look).size * 1.2;
        let (left, wide) = room(top, tall);
        let indent = shape.left + if first { shape.first } else { 0.0 };
        let mut start = indent;
        let mut label = None;
        if let Some((text, look)) = shape.label.as_ref().filter(|_| first) {
            label = Some(left + indent);
            let used = indent + measure(text, look);
            // The words start at the usual place, or after a long number.
            start = if shape.first < 0.0 && used <= shape.left { shape.left } else { used + look.size * 0.4 };
        }
        let mut limit = (wide - shape.right).max(start + 8.0);
        let mut xs = vec![0.0_f32];
        let mut x = start;
        let mut at = from;
        let mut can_end = None;
        let mut forced = false;
        while at < letters.len() {
            let c = letters[at].c;
            let mut wide = widths[at];
            if c == '\t' {
                wide = tab(x, letters, &widths, at, shape).unwrap_or(0.0);
                // One that somebody has put past the edge is meant.
                if let Some(past) = shape.tabs.iter().find(|tab| tab.at > x + 0.5 && tab.at > limit) {
                    limit = past.at;
                }
            }
            // Spaces may go past the edge, where nobody sees them.
            if x + wide > limit + 0.01 && c != ' ' && !matches!(c, LINE | PAGE) && at > from {
                if let Some((place, _)) = can_end {
                    at = place;
                }
                break;
            }
            x += wide;
            xs.push((x - start) as f32);
            at += 1;
            if matches!(c, LINE | PAGE) {
                forced = true;
                break;
            }
            if letters.get(at).is_some_and(|next| may_break(c, next.c)) {
                can_end = Some((at, x));
            }
        }
        xs.truncate(at - from + 1);
        let last = at >= letters.len() && !forced;
        let (base, height) = height(&letters[from..at], end, shape, shape.label.as_ref().filter(|_| first).map(|(_, look)| look));
        // Without the spaces that hang over the edge.
        let seen = letters[from..at].iter().rposition(|letter| !matches!(letter.c, ' ' | LINE | PAGE)).map_or(0, |place| place + 1);
        let used = start + f64::from(xs[seen]);
        let spare = (limit - used).max(0.0);
        let mut move_by = 0.0;
        match shape.align {
            Align::Left => {}
            Align::Middle => move_by = spare / 2.0,
            Align::Right => move_by = spare,
            Align::Both => {
                let after_tab = letters[from..from + seen].iter().rposition(|letter| letter.c == '\t').map_or(0, |place| place + 1);
                let gaps = letters[from + after_tab..from + seen].iter().filter(|letter| letter.c == ' ').count();
                if !last && !forced && gaps > 0 {
                    let each = (spare / gaps as f64) as f32;
                    let mut more = 0.0;
                    for (index, x) in xs.iter_mut().enumerate().skip(after_tab + 1) {
                        if letters[from + index - 1].c == ' ' && index <= seen {
                            more += each;
                        }
                        *x += more;
                    }
                }
            }
        }
        if let Some(label) = &mut label {
            *label += move_by;
        }
        rows.push(Row { from, to: at, x: left + start + move_by, top, height, base, xs, label });
        top += height;
        from = at;
        if last || rows.len() > 20_000 {
            return rows;
        }
        // A break at the very end has an empty line after it.
        if from == letters.len() && !(forced && letters[from - 1].c == LINE) {
            return rows;
        }
    }
}

/// How far a tab goes.
fn tab(x: f64, letters: &[Letter], widths: &[f64], at: usize, shape: &Shape) -> Option<f64> {
    const USUAL: f64 = 36.0;
    let own = shape.tabs.iter().find(|tab| tab.at > x + 0.5);
    // A hanging start is a place to stop as well.
    if shape.first < 0.0 && x < shape.left - 0.5 && own.is_none_or(|tab| tab.at > shape.left) {
        return Some(shape.left - x);
    }
    let Some(own) = own else { return Some(((x / USUAL + 0.01).floor() + 1.0) * USUAL - x) };
    let after: f64 = letters[at + 1..].iter().zip(&widths[at + 1..]).take_while(|(letter, _)| !matches!(letter.c, '\t' | LINE | PAGE)).map(|(_, wide)| wide).sum();
    let to = match own.stop {
        Stop::Left => own.at,
        Stop::Middle => own.at - after / 2.0,
        Stop::Right => own.at - after,
    };
    Some((to - x).max(1.0))
}

/// From the top of a line to its letters, and its whole height.
fn height(letters: &[Letter], end: &Look, shape: &Shape, label: Option<&Look>) -> (f64, f64) {
    let (mut above, mut below) = (0.0_f64, 0.0_f64);
    let mut last: Option<&Rc<Style>> = None;
    for letter in letters.iter().filter(|letter| letter.is_seen()) {
        if let Some(Thing::Picture { size, .. }) = &letter.style.thing {
            above = above.max(size.1);
            continue;
        }
        if last.is_none_or(|last| !Rc::ptr_eq(last, &letter.style)) {
            let (up, down) = letter.style.look.height();
            (above, below) = (above.max(up), below.max(down));
            last = Some(&letter.style);
        }
    }
    if above == 0.0 {
        (above, below) = end.height();
    } else if below == 0.0 {
        below = end.height().1.min(4.0);
    }
    if let Some(label) = label {
        let (up, down) = label.height();
        (above, below) = (above.max(up), below.max(down));
    }
    let own = above + below;
    match shape.spacing {
        // The extra room goes above, where Word puts it.
        Spacing::Times(times) => (above + own * (times - 1.0).max(-0.4), own * times.max(0.6)),
        Spacing::Exactly(tall) => (above + (tall - own) * 0.8, tall.max(1.0)),
        Spacing::AtLeast(tall) => (above + (tall - own).max(0.0), own.max(tall)),
    }
}

pub fn measure(text: &str, look: &Look) -> f64 {
    let face = look.face();
    text.chars().map(|c| face.glyph(c).or_else(|| fonts::spare(c)?.glyph(c)).map_or(0.6, |(_, wide)| wide) * look.size).sum()
}

/// Writes plain words at a place.
pub fn write(canvas: &mut dyn Canvas, text: &str, look: &Look, x: f64, y: f64) {
    let face = look.face();
    let mut at = x;
    let mut ready: Vec<Glyph> = Vec::new();
    let mut spare: Vec<(Rc<Face>, Glyph)> = Vec::new();
    for c in text.chars() {
        if let Some((glyph, wide)) = face.glyph(c) {
            ready.push((glyph, at, c));
            at += wide * look.size;
        } else if let Some((other, (glyph, wide))) = fonts::spare(c).and_then(|face| face.glyph(c).map(|glyph| (face.clone(), glyph))) {
            spare.push((other, (glyph, at, c)));
            at += wide * look.size;
        } else {
            at += look.size * 0.6;
        }
    }
    canvas.letters(&face, look.size, &ready, y, look.colour);
    for (face, glyph) in spare {
        canvas.letters(&face, look.size, &[glyph], y, look.colour);
    }
}

/// Draws one line of a paragraph with its top left corner here. `page` is the
/// number of this page and of the last one.
pub fn draw_row(canvas: &mut dyn Canvas, letters: &[Letter], shape: &Shape, row: &Row, (left, top): (f64, f64), page: (usize, usize)) {
    let base = top + row.base;
    if let (Some(at), Some((text, look))) = (row.label, &shape.label) {
        write(canvas, text, look, left + at, base);
    }
    let mut from = row.from;
    while from < row.to {
        let style = letters[from].style.clone();
        let mut to = from + 1;
        while to < row.to && Rc::ptr_eq(&letters[to].style, &style) {
            to += 1;
        }
        let (start, end) = (left + row.at(from), left + row.at(to));
        let look = &style.look;
        if look.hidden {
            from = to;
            continue;
        }
        if let Some(behind) = look.behind {
            canvas.rect([start, top, end - start, row.height], behind);
        }
        let line = base - look.lifted();
        match &style.thing {
            Some(Thing::Picture { picture, size, crop }) => {
                let area = [start, base - size.1, size.0, size.1];
                match picture {
                    Some(picture) => canvas.picture(picture, area, *crop),
                    None => missing(canvas, area, "A drawing I can’t show"),
                }
            }
            Some(Thing::Worked(worked)) => {
                let number = if *worked == Worked::Page { page.0 } else { page.1 };
                write(canvas, &number.to_string(), look, start, line);
            }
            Some(Thing::Note(number)) => write(canvas, &number.to_string(), &Look { size: look.size * 0.65, ..look.clone() }, start, base - look.size * 0.35),
            Some(Thing::Kept) => {}
            None => {
                let face = look.face();
                let mut ready: Vec<Glyph> = Vec::new();
                let mut size_now = look.shown_size();
                for index in from..to {
                    let (c, size) = shown(&letters[index]);
                    if matches!(c, LINE | PAGE | '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{feff}') {
                        continue;
                    }
                    let x = left + row.at(index);
                    if c == '\t' {
                        if let Some(fill) = shape.tabs.iter().filter(|tab| tab.at > row.at(index) - row.x + 0.5).find_map(|tab| tab.fill) {
                            let wide = face.glyph(fill).map_or(0.3, |(_, wide)| wide) * size;
                            let end = left + row.at(index + 1);
                            // At the same places on every line, so that they line up.
                            let mut at = (x / wide).ceil() * wide;
                            while at + wide < end {
                                if let Some((glyph, _)) = face.glyph(fill) {
                                    ready.push((glyph, at, fill));
                                }
                                at += wide;
                            }
                        }
                        continue;
                    }
                    if size != size_now {
                        canvas.letters(&face, size_now, &std::mem::take(&mut ready), line, look.colour);
                        size_now = size;
                    }
                    let c = plain(c);
                    if let Some((glyph, _)) = face.glyph(c) {
                        ready.push((glyph, x, c));
                    } else if let Some(other) = fonts::spare(c)
                        && let Some((glyph, _)) = other.glyph(c)
                    {
                        canvas.letters(&other, size, &[(glyph, x, c)], line, look.colour);
                    }
                }
                canvas.letters(&face, size_now, &ready, line, look.colour);
            }
        }
        let thick = (look.size / 16.0).max(0.6);
        if look.underline && !matches!(style.thing, Some(Thing::Kept)) {
            canvas.rect([start, line + look.size * 0.1, end - start, thick], look.colour);
        }
        if look.strike {
            canvas.rect([start, line - look.size * 0.28, end - start, thick], look.colour);
        }
        from = to;
    }
}

/// A plain box in place of something that can't be drawn.
pub fn missing(canvas: &mut dyn Canvas, [x, y, w, h]: [f64; 4], words: &str) {
    const GREY: Colour = [110, 110, 110];
    canvas.rect([x, y, w, h], [238, 238, 238]);
    for (from, to) in [((x, y), (x + w, y)), ((x, y + h), (x + w, y + h)), ((x, y), (x, y + h)), ((x + w, y), (x + w, y + h))] {
        canvas.line(from, to, 0.75, GREY, None);
    }
    let look = Look { colour: GREY, size: (w / 14.0).clamp(7.0, 14.0), ..Look::default() };
    let wide = measure(words, &look);
    if wide < w && h > look.size * 1.4 {
        write(canvas, words, &look, x + (w - wide) / 2.0, y + h / 2.0 + look.size / 3.0);
    }
}

/// The number for a list in letters: a, b, c, then aa.
pub fn in_letters(number: u32) -> String {
    if number == 0 {
        return String::new();
    }
    let letter = char::from(b'a' + ((number - 1) % 26) as u8);
    std::iter::repeat_n(letter, ((number - 1) / 26 + 1).min(20) as usize).collect()
}

pub fn in_roman(mut number: u32) -> String {
    const PARTS: [(u32, &str); 13] = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut text = String::new();
    number = number.min(4999);
    for (size, name) in PARTS {
        while number >= size {
            text.push_str(name);
            number -= size;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn letters(text: &str) -> Vec<Letter> {
        let style = Rc::new(Style { raw: Element::default(), inside: None, look: Look::default(), thing: None });
        text.chars().map(|c| Letter { c, style: style.clone() }).collect()
    }

    fn lines(text: &str, shape: &Shape, wide: f64) -> Vec<String> {
        let all = letters(text);
        rows(&all, &Look::default(), shape, &mut |_, _| (0.0, wide)).iter().map(|row| all[row.from..row.to].iter().map(|letter| letter.c).collect()).collect()
    }

    #[test]
    fn lines_end_between_words() {
        let shape = Shape::default();
        assert_eq!(lines("Bring your own garden gloves", &shape, 80.0), ["Bring your ", "own garden ", "gloves"]);
        // A word that is too long is still shown, all of it.
        assert_eq!(lines("Llanfairpwllgwyngyll", &shape, 60.0).concat(), "Llanfairpwllgwyngyll");
        assert_eq!(lines("one\ntwo\n", &shape, 200.0), ["one\n", "two\n", ""]);
        assert_eq!(lines("", &shape, 200.0), [""]);
    }

    #[test]
    fn lines_go_where_they_are_asked_to() {
        let text = letters("Tea and cake at four");
        let line = |align| rows(&text, &Look::default(), &Shape { align, ..Shape::default() }, &mut |_, _| (0.0, 60.0));
        let right = line(Align::Right);
        assert!((right[0].at(right[0].to - 1) - 60.0).abs() < 0.1, "{right:?}");
        let both = line(Align::Both);
        assert!((both[0].at(both[0].to - 1) - 60.0).abs() < 0.1, "{both:?}");
        assert!(line(Align::Middle)[0].x > 1.0);
    }

    #[test]
    fn numbers_for_lists() {
        assert_eq!((in_letters(1), in_letters(28), in_roman(14)), ("a".into(), "bb".into(), "xiv".into()));
    }
}
