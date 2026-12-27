//! Writing made of paragraphs and tables, and changing it. A letter is one
//! story, and so is each box of words on a slide.

use crate::{
    text::{Align, LINE, Letter, Look, PAGE, Shape, Style, THING, Thing},
    xml::Element,
};
use std::rc::Rc;

#[derive(Clone)]
pub struct Para {
    pub letters: Vec<Letter>,
    /// How the paragraph is set out, in the file's own words.
    pub raw: Element,
    pub shape: Shape,
    /// The looks of the end of the paragraph, which an empty one is typed in.
    pub end: Rc<Style>,
    /// How it came, until something in it is changed.
    pub came: Option<Rc<Element>>,
    /// Pictures and boxes that are beside the words.
    pub beside: Vec<Rc<crate::words::Beside>>,
}

impl Para {
    pub fn text(&self) -> String {
        self.letters.iter().filter(|letter| letter.is_seen()).map(|letter| letter.c).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.iter().all(|letter| !letter.is_seen())
    }

    /// The looks of what is typed at this place.
    pub fn style_at(&self, at: usize) -> Rc<Style> {
        let before = self.letters[..at.min(self.letters.len())].iter().rev().find(|letter| letter.style.thing.is_none());
        let next = || self.letters.iter().skip(at).find(|letter| letter.style.thing.is_none());
        before.or_else(next).map_or_else(|| self.end.clone(), |letter| letter.style.clone())
    }
}

#[derive(Clone)]
pub struct Cell {
    pub raw: Element,
    pub story: Vec<Rc<Block>>,
    /// Columns it goes across, and whether it carries on from the one above.
    pub across: usize,
    pub under: bool,
    pub looks: crate::words::CellLook,
}

#[derive(Clone)]
pub struct TableRow {
    pub raw: Element,
    pub cells: Vec<Cell>,
    pub height: Option<f64>,
    pub exact: bool,
    /// Columns that are left out before the first one.
    pub skip: usize,
}

#[derive(Clone)]
pub struct Table {
    /// The settings and the widths of the columns, in the file's own words.
    pub raw: Vec<Element>,
    pub columns: Vec<f64>,
    pub rows: Vec<TableRow>,
    /// How it came, until something in it is changed.
    pub came: Option<Rc<Element>>,
    pub left: f64,
    pub align: Align,
}

#[derive(Clone)]
pub enum Block {
    Para(Para),
    Table(Table),
    /// Something that is kept and not shown.
    Kept(Element),
}

pub type Story = Vec<Rc<Block>>;

/// A paragraph: its number, or for one in a table the number of the table, the
/// row, the cell and the paragraph in it, and so on inwards.
pub type Path = Vec<usize>;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Place {
    pub path: Path,
    pub at: usize,
}

pub fn block<'a>(story: &'a [Rc<Block>], path: &[usize]) -> Option<&'a Block> {
    match path {
        [index] => story.get(*index).map(Rc::as_ref),
        [index, row, cell, rest @ ..] => match story.get(*index)?.as_ref() {
            Block::Table(table) => block(&table.rows.get(*row)?.cells.get(*cell)?.story, rest),
            _ => None,
        },
        _ => None,
    }
}

pub fn para<'a>(story: &'a [Rc<Block>], path: &[usize]) -> Option<&'a Para> {
    if let Some(Block::Para(para)) = block(story, path) { Some(para) } else { None }
}

/// The list of blocks that this one is in, and its number there.
pub fn list_mut<'a>(story: &'a mut Story, path: &[usize]) -> Option<(&'a mut Story, usize)> {
    match path {
        [index] => Some((story, *index)),
        [index, row, cell, rest @ ..] => match Rc::make_mut(story.get_mut(*index)?) {
            Block::Table(table) => {
                table.came = None;
                list_mut(&mut table.rows.get_mut(*row)?.cells.get_mut(*cell)?.story, rest)
            }
            _ => None,
        },
        _ => None,
    }
}

pub fn para_mut<'a>(story: &'a mut Story, path: &[usize]) -> Option<&'a mut Para> {
    let (list, index) = list_mut(story, path)?;
    match Rc::make_mut(list.get_mut(index)?) {
        Block::Para(para) => {
            para.came = None;
            Some(para)
        }
        _ => None,
    }
}

pub fn table_mut<'a>(story: &'a mut Story, path: &[usize]) -> Option<&'a mut Table> {
    let (list, index) = list_mut(story, path)?;
    match Rc::make_mut(list.get_mut(index)?) {
        Block::Table(table) => {
            table.came = None;
            Some(table)
        }
        _ => None,
    }
}

/// Every paragraph, in the order they are read.
pub fn paths(story: &[Rc<Block>]) -> Vec<Path> {
    fn gather(story: &[Rc<Block>], before: &mut Path, all: &mut Vec<Path>) {
        for (index, block) in story.iter().enumerate() {
            before.push(index);
            match block.as_ref() {
                Block::Para(_) => all.push(before.clone()),
                Block::Table(table) => {
                    for (row, own) in table.rows.iter().enumerate() {
                        for (cell, own) in own.cells.iter().enumerate().filter(|(_, cell)| !cell.under) {
                            before.extend([row, cell]);
                            gather(&own.story, before, all);
                            before.truncate(before.len() - 2);
                        }
                    }
                }
                Block::Kept(_) => {}
            }
            before.pop();
        }
    }
    let mut all = Vec::new();
    gather(story, &mut Vec::new(), &mut all);
    all
}

/// All that it says, one paragraph on each line.
pub fn words(story: &[Rc<Block>]) -> String {
    let mut all = String::new();
    for path in paths(story) {
        if let Some(para) = para(story, &path) {
            if let Some((label, _)) = &para.shape.label {
                all.push_str(label);
                all.push(' ');
            }
            all.push_str(&para.text().replace([LINE, PAGE], "\n").replace(THING, ""));
            all.push('\n');
        }
    }
    all
}

/// What can be done to the looks of letters.
#[derive(Clone, PartialEq, Debug)]
pub enum Change {
    Bold(bool),
    Italic(bool),
    Underline(bool),
    Size(f64),
    Font(String),
    Colour([u8; 3]),
}

/// How a kind of file says the looks of letters.
pub trait Dialect {
    /// The same style with something changed, in its own words and worked out.
    fn changed(&self, para: &Para, style: &Style, change: &Change) -> Style;
    /// A new style with the looks that ordinary letters have in this paragraph.
    fn plain(&self, para: &Para, like: &Style) -> Style;
}

/// A story that is being written in.
#[derive(Clone, Default)]
pub struct Pen {
    pub head: Place,
    /// Where marking began. The same as `head` when nothing is marked.
    pub tail: Place,
    /// Looks that were chosen before typing.
    pub next: Option<Rc<Style>>,
}

impl Pen {
    pub fn at(place: Place) -> Self {
        Self { tail: place.clone(), head: place, next: None }
    }

    pub fn go(&mut self, place: Place, marking: bool) {
        self.head = place;
        if !marking {
            self.tail = self.head.clone();
        }
        self.next = None;
    }

    pub fn marked(&self) -> Option<(Place, Place)> {
        (self.head != self.tail).then(|| (self.head.clone().min(self.tail.clone()), self.head.clone().max(self.tail.clone())))
    }

    /// The parts of paragraphs that are marked.
    pub fn parts(&self, story: &[Rc<Block>]) -> Vec<(Path, usize, usize)> {
        let Some((from, to)) = self.marked() else { return Vec::new() };
        let mut parts = Vec::new();
        for path in paths(story) {
            if path < from.path || path > to.path {
                continue;
            }
            let length = para(story, &path).map_or(0, |para| para.letters.len());
            let start = if path == from.path { from.at.min(length) } else { 0 };
            let end = if path == to.path { to.at.min(length) } else { length };
            parts.push((path, start, end));
        }
        parts
    }

    pub fn style(&self, story: &[Rc<Block>]) -> Option<Rc<Style>> {
        if let Some(next) = &self.next {
            return Some(next.clone());
        }
        let place = self.marked().map_or_else(|| self.head.clone(), |(from, _)| Place { at: from.at + 1, ..from });
        para(story, &place.path).map(|para| para.style_at(place.at))
    }

    pub fn look(&self, story: &[Rc<Block>]) -> Look {
        self.style(story).map(|style| style.look.clone()).unwrap_or_default()
    }

    pub fn type_in(&mut self, story: &mut Story, text: &str) {
        self.remove_marked(story);
        let Some(style) = self.style(story) else { return };
        let Some(own) = para(story, &self.head.path) else { return };
        // Never inside a link when it is added to the end of one.
        let at = self.head.at.min(own.letters.len());
        let ends_link = style.inside.is_some() && own.letters.get(at).is_none_or(|next| next.style.inside != style.inside);
        let style = if ends_link { Rc::new(Style { inside: None, ..own.end.as_ref().clone() }) } else { style };
        let Some(own) = para_mut(story, &self.head.path) else { return };
        let new: Vec<Letter> = text.chars().filter(|c| !c.is_control() || matches!(*c, '\t' | LINE | PAGE)).filter(|c| *c != THING).map(|c| Letter { c, style: style.clone() }).collect();
        let count = new.len();
        own.letters.splice(at..at, new);
        self.head.at = at + count;
        self.tail = self.head.clone();
        self.next = None;
    }

    pub fn put_thing(&mut self, story: &mut Story, style: Style) {
        self.remove_marked(story);
        if let Some(own) = para_mut(story, &self.head.path) {
            let at = self.head.at.min(own.letters.len());
            own.letters.insert(at, Letter { c: THING, style: Rc::new(style) });
            self.head.at = at + 1;
            self.tail = self.head.clone();
        }
    }

    /// Takes out what is marked. Returns whether there was anything.
    pub fn remove_marked(&mut self, story: &mut Story) -> bool {
        let Some((from, to)) = self.marked() else { return false };
        let keep = self.next.clone().or_else(|| self.style(story));
        self.remove(story, from, to);
        self.next = keep;
        true
    }

    fn remove(&mut self, story: &mut Story, from: Place, to: Place) {
        if from.path == to.path {
            if let Some(para) = para_mut(story, &from.path) {
                cut(&mut para.letters, from.at, to.at);
            }
        } else {
            let one_list = from.path.len() == to.path.len() && from.path[..from.path.len() - 1] == to.path[..to.path.len() - 1];
            if one_list {
                // The end of the last goes on the first, and all between them goes.
                let mut rest = para(story, &to.path).map(|para| para.letters.clone()).unwrap_or_default();
                cut(&mut rest, 0, to.at);
                if let Some(para) = para_mut(story, &from.path) {
                    let length = para.letters.len();
                    cut(&mut para.letters, from.at, length);
                    para.letters.append(&mut rest);
                }
                if let Some((list, first)) = list_mut(story, &from.path) {
                    let last = *to.path.last().unwrap_or(&0);
                    let mut kept: Vec<Rc<Block>> = list[first + 1..=last].iter().filter(|block| matches!(block.as_ref(), Block::Kept(_))).cloned().collect();
                    let tail = list.split_off(last + 1);
                    list.truncate(first + 1);
                    list.append(&mut kept);
                    list.extend(tail);
                }
            } else {
                // Partly in a table: the boxes stay, and what they say goes.
                let parts = Pen { head: from.clone(), tail: to, next: None }.parts(story);
                for (path, start, end) in parts {
                    if let Some(para) = para_mut(story, &path) {
                        cut(&mut para.letters, start, end);
                    }
                }
            }
        }
        *self = Self::at(from);
    }

    /// A new paragraph from here on.
    pub fn split(&mut self, story: &mut Story) {
        self.remove_marked(story);
        let style = self.style(story);
        let at = self.head.at;
        let Some((list, index)) = list_mut(story, &self.head.path) else { return };
        let Some(Block::Para(para)) = list.get_mut(index).map(Rc::make_mut) else { return };
        let at = at.min(para.letters.len());
        para.came = None;
        let mut next = para.clone();
        next.letters = para.letters.split_off(at);
        next.beside = Vec::new();
        next.shape.page_before = false;
        next.raw.remove("w:pageBreakBefore");
        // The end of a section belongs to the last of the two.
        para.raw.remove("w:sectPr");
        if next.letters.is_empty()
            && let Some(style) = style.filter(|style| style.thing.is_none())
        {
            next.end = Rc::new(Style { inside: None, ..style.as_ref().clone() });
        }
        list.insert(index + 1, Rc::new(Block::Para(next)));
        *self.head.path.last_mut().expect("a path is never empty") += 1;
        self.head.at = 0;
        let next = self.next.take();
        self.tail = self.head.clone();
        self.next = next;
    }

    /// Takes out the letter before or after, or joins two paragraphs.
    pub fn erase(&mut self, story: &mut Story, before: bool) {
        if self.remove_marked(story) {
            return;
        }
        let here = self.head.clone();
        let Some(there) = (if before { left(story, &here) } else { right(story, &here) }) else { return };
        // Not out of a box of a table, where it would do something surprising.
        if here.path != there.path && here.path[..here.path.len() - 1] != there.path[..there.path.len() - 1] {
            return;
        }
        let (from, to) = if before { (there, here) } else { (here, there) };
        // An empty paragraph goes away and leaves the looks of the next alone.
        if from.path != to.path && para(story, &from.path).is_some_and(|para| para.letters.is_empty() && para.beside.is_empty()) {
            if let Some((list, index)) = list_mut(story, &from.path) {
                list.remove(index);
            }
            *self = Self::at(Place { path: from.path, at: to.at });
            return;
        }
        let beside = if from.path != to.path { para(story, &to.path).map(|para| para.beside.clone()).unwrap_or_default() } else { Vec::new() };
        self.remove(story, from.clone(), to);
        if let Some(para) = (!beside.is_empty()).then(|| para_mut(story, &from.path)).flatten() {
            para.beside.extend(beside);
        }
    }

    /// Changes the looks of what is marked, or of what is typed next.
    pub fn change(&mut self, story: &mut Story, dialect: &dyn Dialect, change: &Change) {
        let parts = self.parts(story);
        if parts.is_empty() {
            let (Some(style), Some(own)) = (self.style(story), para(story, &self.head.path)) else { return };
            let next = Rc::new(Style { inside: None, thing: None, ..dialect.changed(own, &style, change) });
            if own.letters.is_empty()
                && let Some(own) = para_mut(story, &self.head.path)
            {
                own.end = next.clone();
            }
            self.next = Some(next);
            return;
        }
        for (path, from, to) in parts {
            let Some(own) = para_mut(story, &path) else { continue };
            let copy = Para { letters: Vec::new(), beside: Vec::new(), ..own.clone() };
            let mut last: Option<(Rc<Style>, Rc<Style>)> = None;
            for letter in &mut own.letters[from..to] {
                let new = match &last {
                    Some((old, new)) if Rc::ptr_eq(old, &letter.style) => new.clone(),
                    _ => Rc::new(dialect.changed(&copy, &letter.style, change)),
                };
                last = Some((letter.style.clone(), new.clone()));
                letter.style = new;
            }
            if to == own.letters.len() {
                own.end = Rc::new(dialect.changed(&copy, &own.end, change));
            }
        }
    }

    /// What is marked, as plain words.
    pub fn copied(&self, story: &[Rc<Block>]) -> String {
        let mut all = String::new();
        let parts = self.parts(story);
        for (index, (path, from, to)) in parts.iter().enumerate() {
            let Some(para) = para(story, path) else { continue };
            all.extend(para.letters[*from..*to].iter().filter(|letter| letter.c != THING).map(|letter| if letter.c == PAGE { LINE } else { letter.c }));
            if let Some((next, ..)) = parts.get(index + 1) {
                // Boxes in a row go in the columns of a spreadsheet when put there.
                let same_row = path.len() > 1 && next.len() == path.len() && next[..next.len() - 2] == path[..path.len() - 2] && next[next.len() - 2] != path[path.len() - 2];
                all.push(if same_row { '\t' } else { '\n' });
            }
        }
        all
    }

    /// Words with several lines become several paragraphs.
    pub fn paste(&mut self, story: &mut Story, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.split(story);
            }
            self.type_in(story, line);
        }
    }

    /// The next place that says this, from here on and then from the start.
    pub fn find(&mut self, story: &[Rc<Block>], wanted: &str, whole_words: bool) -> bool {
        let wanted: Vec<char> = wanted.chars().map(simple).collect();
        if wanted.is_empty() {
            return false;
        }
        let all = paths(story);
        let here = self.marked().map_or_else(|| self.head.clone(), |(from, _)| Place { at: from.at + 1, ..from });
        let start = all.iter().position(|path| *path >= here.path).unwrap_or(0);
        for step in 0..=all.len() {
            let Some(path) = all.get((start + step) % all.len().max(1)) else { return false };
            let Some(own) = para(story, path) else { continue };
            let from = if step == 0 && *path == here.path { here.at } else { 0 };
            let is_word = |at: Option<&Letter>| at.is_some_and(|letter| letter.c.is_alphanumeric());
            let found = (from..own.letters.len()).find(|at| {
                own.letters[*at..].iter().map(|letter| simple(letter.c)).take(wanted.len()).eq(wanted.iter().copied())
                    && (!whole_words || !is_word(at.checked_sub(1).and_then(|at| own.letters.get(at))) && !is_word(own.letters.get(at + wanted.len())))
            });
            if let Some(at) = found {
                self.tail = Place { path: path.clone(), at };
                self.head = Place { path: path.clone(), at: at + wanted.len() };
                self.next = None;
                return true;
            }
        }
        false
    }
}

/// So that a search for "cafe" or a straight quote finds the others too.
fn simple(c: char) -> char {
    match c {
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        '\u{a0}' => ' ',
        'É' | 'é' | 'è' | 'ê' | 'ë' => 'e',
        'á' | 'à' | 'â' | 'ä' => 'a',
        'ö' | 'ó' | 'ô' => 'o',
        'ü' | 'ú' | 'û' => 'u',
        'ç' => 'c',
        'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Takes letters out, but leaves the unseen parts that others depend on.
fn cut(letters: &mut Vec<Letter>, from: usize, to: usize) {
    let (from, to) = (from.min(letters.len()), to.min(letters.len()));
    let kept: Vec<Letter> = letters[from..to].iter().filter(|letter| matches!(letter.style.thing, Some(Thing::Kept))).cloned().collect();
    let count = |name: &str, kind: Option<&str>| {
        let mut count = 0;
        for letter in &kept {
            letter.style.raw.each(&mut |element| count += usize::from(element.name == name && (kind.is_none() || element.attr("w:fldCharType") == kind)));
        }
        count
    };
    let whole = count("w:fldChar", Some("begin")) == count("w:fldChar", Some("end")) && count("w:bookmarkStart", None) == count("w:bookmarkEnd", None) && count("w:commentRangeStart", None) == count("w:commentRangeEnd", None);
    letters.splice(from..to, if whole { Vec::new() } else { kept });
}

fn length(story: &[Rc<Block>], path: &[usize]) -> usize {
    para(story, path).map_or(0, |para| para.letters.len())
}

fn near(story: &[Rc<Block>], path: &Path, by: isize) -> Option<Path> {
    let all = paths(story);
    let index = all.iter().position(|own| own == path)?;
    all.get(index.checked_add_signed(by)?).cloned()
}

/// One letter back, past anything that is not seen.
pub fn left(story: &[Rc<Block>], place: &Place) -> Option<Place> {
    let own = para(story, &place.path)?;
    let at = own.letters[..place.at.min(own.letters.len())].iter().rposition(joins_nothing);
    if let Some(at) = at {
        return Some(Place { path: place.path.clone(), at });
    }
    let path = near(story, &place.path, -1)?;
    Some(Place { at: length(story, &path), path })
}

pub fn right(story: &[Rc<Block>], place: &Place) -> Option<Place> {
    let own = para(story, &place.path)?;
    let seen = own.letters.iter().enumerate().skip(place.at).find(|(_, letter)| letter.is_seen()).map(|(at, _)| at + 1);
    if let Some(mut at) = seen {
        while own.letters.get(at).is_some_and(|letter| !joins_nothing(letter) && letter.c != THING) {
            at += 1;
        }
        return Some(Place { path: place.path.clone(), at });
    }
    Some(Place { path: near(story, &place.path, 1)?, at: 0 })
}

/// Accents and joined pictures belong to the letter before them.
fn joins_nothing(letter: &Letter) -> bool {
    letter.is_seen() && !matches!(letter.c, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

pub fn word_left(story: &[Rc<Block>], place: &Place) -> Option<Place> {
    let own = para(story, &place.path)?;
    if place.at == 0 {
        return left(story, place);
    }
    let mut at = place.at.min(own.letters.len());
    while at > 0 && !own.letters[at - 1].c.is_alphanumeric() {
        at -= 1;
    }
    while at > 0 && is_word(own.letters[at - 1].c) {
        at -= 1;
    }
    Some(Place { path: place.path.clone(), at })
}

pub fn word_right(story: &[Rc<Block>], place: &Place) -> Option<Place> {
    let own = para(story, &place.path)?;
    let mut at = place.at;
    if at >= own.letters.len() {
        return right(story, place);
    }
    while at < own.letters.len() && is_word(own.letters[at].c) {
        at += 1;
    }
    while at < own.letters.len() && !own.letters[at].c.is_alphanumeric() {
        at += 1;
    }
    Some(Place { path: place.path.clone(), at })
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\'' | '’')
}

/// The word that this place is in.
pub fn word_at(para: &Para, at: usize) -> (usize, usize) {
    let letters = &para.letters;
    let mut from = at.min(letters.len());
    let mut to = from;
    while from > 0 && is_word(letters[from - 1].c) {
        from -= 1;
    }
    while to < letters.len() && is_word(letters[to].c) {
        to += 1;
    }
    (from, to)
}

pub fn first(story: &[Rc<Block>]) -> Place {
    Place { path: paths(story).into_iter().next().unwrap_or_else(|| vec![0]), at: 0 }
}

pub fn last(story: &[Rc<Block>]) -> Place {
    let path = paths(story).pop().unwrap_or_else(|| vec![0]);
    Place { at: length(story, &path), path }
}
