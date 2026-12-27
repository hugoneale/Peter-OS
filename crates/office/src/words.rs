//! A letter that is open: its pages, and everything that can be done to it.

use crate::{
    canvas::{Area, Canvas, Colour, Paper, Picture, Screen, WHITE},
    docx::{self, Book},
    editor::{Editor, Told},
    flow::{self, Known, Laid, Line, Room, Rooms},
    pack::{Pack, Trouble},
    story::{self, Block, Cell, Change, Para, Path, Pen, Place, Story, Table, TableRow},
    text::{Align, Edge, LINE, Letter, Look, PAGE, Style, THING, Thing},
    xml::{Element, Node},
};
use companion_core::office::{Act, List, Move, Now, Side, Writing};
use std::{collections::HashMap, rc::Rc};

/// What a box in a table looks like.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct CellLook {
    /// Top, bottom, left and right, and the room inside them.
    pub edges: [Option<Edge>; 4],
    pub margins: [f64; 4],
    pub behind: Option<Colour>,
    /// How far down: at the top, in the middle, or at the bottom.
    pub middle: Align,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum From {
    Page,
    Margin,
    Column,
    Para,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Where {
    pub from: From,
    pub offset: f64,
    pub align: Option<Align>,
}

/// What the words do about something beside them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrap {
    None,
    Beside,
    Below,
}

pub enum Inside {
    Picture(Option<Rc<Picture>>, [f64; 4]),
    Words(Story),
    Nothing,
}

/// A picture or a box that has its own place on the page.
pub struct Beside {
    pub raw: Element,
    pub inside: Inside,
    pub size: (f64, f64),
    pub across: Where,
    pub down: Where,
    pub wrap: Wrap,
    pub behind: bool,
    /// How far the words stay from it: above, below, left and right.
    pub room: [f64; 4],
    pub fill: Option<Colour>,
    pub edge: Option<Edge>,
}

/// Between one page and the next on the screen.
pub const GAP: f64 = 14.0;

/// The size of the paper from here on, and what is on every page.
#[derive(Clone)]
struct Section {
    wide: f64,
    tall: f64,
    /// Left, top, right and bottom.
    margins: [f64; 4],
    columns: usize,
    apart: f64,
    /// It carries on down the same page.
    goes_on: bool,
    /// How far from the edge of the paper the words at the top and bottom are.
    from_edge: [f64; 2],
    first_differs: bool,
    /// The parts of the file for the first page and the rest: top, then bottom.
    edges: [[Option<String>; 2]; 2],
}

impl Section {
    fn read(raw: &Element, book: &Book, before: Option<&Self>) -> Self {
        let twips = |path: &str, name: &str| raw.child(path).and_then(|child| child.number(name)).map(|size| size / 20.0);
        let mut edges = before.map(|before| before.edges.clone()).unwrap_or_default();
        for (which, name) in ["w:headerReference", "w:footerReference"].iter().enumerate() {
            for link in raw.all(name) {
                let first = match link.attr("w:type") {
                    Some("first") => 0,
                    Some("even") => continue,
                    _ => 1,
                };
                edges[first][which] = link.attr("r:id").and_then(|id| book.links.get(id)).map(|link| link.to.clone());
            }
        }
        let margin = |name: &str| twips("w:pgMar", name).map_or(72.0, f64::abs).clamp(0.0, 400.0);
        Self {
            wide: twips("w:pgSz", "w:w").unwrap_or(595.3).clamp(100.0, 4000.0),
            tall: twips("w:pgSz", "w:h").unwrap_or(841.9).clamp(100.0, 4000.0),
            margins: [margin("w:left") + twips("w:pgMar", "w:gutter").unwrap_or(0.0), margin("w:top"), margin("w:right"), margin("w:bottom")],
            columns: raw.child("w:cols").and_then(|columns| columns.number("w:num")).map_or(1, |count| (count as usize).clamp(1, 6)),
            apart: twips("w:cols", "w:space").unwrap_or(36.0),
            goes_on: raw.child("w:type").and_then(|kind| kind.attr("w:val")) == Some("continuous"),
            from_edge: [twips("w:pgMar", "w:header").unwrap_or(36.0), twips("w:pgMar", "w:footer").unwrap_or(36.0)],
            first_differs: raw.child("w:titlePg").is_some_and(|on| on.attr("w:val") != Some("0")),
            edges,
        }
    }
}

/// A page as it is set out: which section it is in, and where on the screen.
#[derive(Clone)]
struct Page {
    section: usize,
    first: bool,
    area: Area,
}

struct Pages<'a> {
    sections: &'a [Section],
    /// How much the words at the top and bottom of pages need.
    edges: &'a HashMap<(usize, bool), [f64; 2]>,
    now: usize,
    column: usize,
    pages: Vec<Page>,
    starts: bool,
}

impl Rooms for Pages<'_> {
    fn next(&mut self) -> Room {
        self.column += 1;
        let section = &self.sections[self.now];
        if self.pages.is_empty() || self.column >= section.columns || std::mem::take(&mut self.starts) {
            self.column = 0;
            let top = self.pages.last().map_or(0.0, |page| page.area[1] + page.area[3] + GAP);
            let first = self.pages.last().is_none_or(|page| page.section != self.now);
            self.pages.push(Page { section: self.now, first, area: [0.0, top, section.wide, section.tall] });
        }
        let page = &self.pages[self.pages.len() - 1];
        let mut margins = section.margins;
        if let Some([above, below]) = self.edges.get(&(self.now, page.first && section.first_differs)) {
            margins[1] = margins[1].max(section.from_edge[0] + above);
            margins[3] = margins[3].max(section.from_edge[1] + below);
        }
        let inner = (section.wide - margins[0] - margins[2]).max(40.0);
        let wide = ((inner - section.apart * (section.columns - 1) as f64) / section.columns as f64).max(30.0);
        Room {
            left: page.area[0] + margins[0] + (wide + section.apart) * self.column as f64,
            top: page.area[1] + margins[1],
            wide,
            bottom: (page.area[1] + page.area[3] - margins[3]).max(page.area[1] + margins[1] + 40.0),
            page: self.pages.len() - 1,
            sheet: page.area,
            margins,
        }
    }

    fn section(&mut self, para: &Para) -> bool {
        if para.raw.child("w:sectPr").is_none() || self.now + 1 >= self.sections.len() {
            return false;
        }
        let (old, new) = (&self.sections[self.now], &self.sections[self.now + 1]);
        let same = new.goes_on && old.columns == new.columns && old.wide == new.wide && old.margins == new.margins;
        self.now += 1;
        self.starts = !same;
        !same
    }
}

type Kept = (Story, Place);

pub struct Words {
    pack: Pack,
    main: String,
    root: Element,
    story: Story,
    last_section: Element,
    book: Book,
    pen: Pen,
    before: Vec<Kept>,
    after: Vec<Kept>,
    /// Typing goes on in the same step back until something else is done.
    typing: bool,
    sections: Vec<Section>,
    pages: Vec<Page>,
    laid: Laid,
    known: Known,
    /// What is at the top and the bottom of pages, by its part of the file.
    edges: HashMap<String, (Story, Laid)>,
    notes: Option<Story>,
    /// How far across the cursor was, for going up and down.
    across: Option<f64>,
}

impl Words {
    pub fn new() -> Self {
        Self::from_pack(docx::new()).unwrap_or_else(|_| unreachable!("our own page can be read"))
    }

    pub fn from_pack(pack: Pack) -> Result<Self, Trouble> {
        let read = docx::read(pack)?;
        let mut words = Self {
            pen: Pen::at(story::first(&read.story)),
            pack: read.pack,
            main: read.main,
            root: read.root,
            story: read.story,
            last_section: read.last_section,
            book: read.book,
            before: Vec::new(),
            after: Vec::new(),
            typing: false,
            sections: Vec::new(),
            pages: Vec::new(),
            laid: Laid::default(),
            known: Known::default(),
            edges: HashMap::new(),
            notes: None,
            across: None,
        };
        words.notes = words.read_notes();
        words.set_out();
        Ok(words)
    }

    fn read_notes(&self) -> Option<Story> {
        let mut all = Story::new();
        for kind in ["footnotes", "endnotes"] {
            let Some(link) = self.book.links.values().find(|link| link.kind == kind) else { continue };
            let Some(notes) = self.pack.xml(&link.to) else { continue };
            let mut number = 0;
            for note in notes.elements().filter(|note| note.attr("w:type").is_none_or(|kind| kind == "normal")) {
                number += 1;
                let mut body = Element::new("w:body");
                body.kids.clone_from(&note.kids);
                let mut pack = self.pack.clone();
                pack.put("companion/note.xml", body.write());
                let mut story = self.book.read_edge(&pack, "companion/note.xml").unwrap_or_default();
                if let Some(Block::Para(para)) = story.first_mut().map(Rc::make_mut) {
                    let style = Rc::new(Style { thing: None, inside: None, raw: Element::new("w:rPr"), look: para.end.look.clone() });
                    para.letters.splice(0..0, format!("{number}. ").chars().map(|c| Letter { c, style: style.clone() }));
                }
                all.extend(story);
            }
        }
        (!all.is_empty()).then_some(all)
    }

    /// Works out where everything goes.
    fn set_out(&mut self) {
        self.book.number(&mut self.story);
        self.sections.clear();
        for block in &self.story {
            if let Block::Para(para) = block.as_ref()
                && let Some(raw) = para.raw.child("w:sectPr")
            {
                self.sections.push(Section::read(raw, &self.book, self.sections.last()));
            }
        }
        self.sections.push(Section::read(&self.last_section, &self.book, self.sections.last()));
        let mut tall = HashMap::new();
        for (index, section) in self.sections.iter().enumerate() {
            let wide = section.wide - section.margins[0] - section.margins[2];
            for first in [true, false] {
                let mut sizes = [0.0; 2];
                for (size, part) in sizes.iter_mut().zip(&section.edges[usize::from(!first)]) {
                    let Some(part) = part else { continue };
                    let (_, laid) = self.edges.entry(part.clone()).or_insert_with(|| {
                        let story = self.book.read_edge(&self.pack, part).unwrap_or_default();
                        let laid = flow::flow(&story, &[], &mut flow::Box { left: 0.0, wide }, &mut Known::default());
                        (story, laid)
                    });
                    *size = laid.height;
                }
                tall.insert((index, first), sizes);
            }
        }
        let mut pages = Pages { sections: &self.sections, edges: &tall, now: 0, column: 0, pages: Vec::new(), starts: false };
        self.laid = flow::flow(&self.story, &[], &mut pages, &mut self.known);
        self.pages = pages.pages;
        self.known.tidy();
        self.pen.head = self.mended(&self.pen.head);
        self.pen.tail = self.mended(&self.pen.tail);
    }

    /// A place that is certain to be there.
    fn mended(&self, place: &Place) -> Place {
        if let Some(para) = story::para(&self.story, &place.path) {
            return Place { at: place.at.min(para.letters.len()), path: place.path.clone() };
        }
        let paths = story::paths(&self.story);
        let near = paths.iter().rev().find(|path| **path <= place.path).or(paths.first());
        Place { path: near.cloned().unwrap_or_else(|| vec![0]), at: 0 }
    }

    fn keep(&mut self, typing: bool) {
        self.across = None;
        if typing && self.typing {
            return;
        }
        self.typing = typing;
        self.after.clear();
        self.before.push((self.story.clone(), self.pen.head.clone()));
        if self.before.len() > 300 {
            self.before.remove(0);
        }
    }

    fn line_of(&self, place: &Place) -> Option<&Line> {
        let mut last = None;
        for line in self.laid.lines.iter().filter(|line| *line.path == place.path) {
            if place.at < line.row().to {
                return Some(line);
            }
            last = Some(line);
        }
        last
    }

    fn place_at(&self, x: f64, y: f64) -> Option<Place> {
        // The line at this height, and of those the one that is nearest across.
        let away = |line: &&Line| {
            let row = line.row();
            let down = if y < line.y { line.y - y } else { (y - line.y - row.height).max(0.0) };
            let (from, to) = (line.x + row.x, line.x + row.at(row.to));
            let across = if x < from { from - x } else { (x - to).max(0.0) };
            // Boxes of a table that are side by side are told apart by where they are across.
            (down * 1000.0 + across * if line.path.len() > 1 { 10.0 } else { 0.01 }) as i64
        };
        let line = self.laid.lines.iter().min_by_key(away)?;
        let para = story::para(&self.story, &line.path)?;
        Some(Place { path: line.path.as_ref().clone(), at: line.row().nearest(x - line.x, &para.letters) })
    }

    fn cursor_area(&self, place: &Place) -> Option<Area> {
        let line = self.line_of(place)?;
        let row = line.row();
        Some([line.x + row.at(place.at), line.y, 0.0, row.height])
    }

    fn to_line(&self, down: bool, far: f64) -> Option<Place> {
        let here = self.cursor_area(&self.pen.head)?;
        let x = self.across.unwrap_or(here[0]);
        let line = self.line_of(&self.pen.head)?;
        // The next line that is above or below, and under the same place.
        let in_table = line.path.len();
        let other = self
            .laid
            .lines
            .iter()
            .filter(|other| if down { other.y >= here[1] + here[3] - 1.0 + far } else { other.y + other.row().height <= here[1] + 1.0 - far })
            .min_by_key(|other| {
                let gap = if down { other.y - here[1] } else { here[1] - other.y };
                let row = other.row();
                let across = if x < other.x + row.x { other.x + row.x - x } else { (x - other.x - row.at(row.to)).max(0.0) };
                (gap as i64) * 4 + if other.path.len() > 1 || in_table > 1 { across as i64 * 4 } else { 0 }
            })?;
        let para = story::para(&self.story, &other.path)?;
        Some(Place { path: other.path.as_ref().clone(), at: other.row().nearest(x - other.x, &para.letters) })
    }

    fn move_by(&mut self, to: Move, marking: bool) {
        self.typing = false;
        let here = self.pen.head.clone();
        let story = &self.story;
        let marked = self.pen.marked().filter(|_| !marking);
        let next = match to {
            Move::Left => marked.map(|(from, _)| from).or_else(|| story::left(story, &here)),
            Move::Right => marked.map(|(_, to)| to).or_else(|| story::right(story, &here)),
            Move::WordLeft => story::word_left(story, &here),
            Move::WordRight => story::word_right(story, &here),
            Move::Up | Move::Down | Move::PageUp | Move::PageDown => {
                let down = matches!(to, Move::Down | Move::PageDown);
                let far = if matches!(to, Move::PageUp | Move::PageDown) { 420.0 } else { 0.0 };
                self.across = self.across.or_else(|| self.cursor_area(&here).map(|area| area[0]));
                let place = self.to_line(down, far).or_else(|| (far > 0.0).then(|| if down { story::last(story) } else { story::first(story) }));
                if let Some(place) = place {
                    self.pen.go(place, marking);
                }
                return;
            }
            Move::LineStart => self.line_of(&here).map(|line| Place { path: here.path.clone(), at: line.row().from }),
            Move::LineEnd => self.line_of(&here).map(|line| {
                let row = line.row();
                let hangs = row.to > row.from && (line.index + 1 < line.rows.len() || story::para(story, &here.path).is_some_and(|para| matches!(para.letters[row.to - 1].c, LINE | PAGE)));
                Place { path: here.path.clone(), at: row.to - usize::from(hangs) }
            }),
            Move::Start => Some(story::first(story)),
            Move::End => Some(story::last(story)),
            Move::ParaUp | Move::ParaDown => {
                let paths = story::paths(story);
                let index = paths.iter().position(|path| *path == here.path).unwrap_or(0);
                let to = if to == Move::ParaDown { Some(index + 1) } else if here.at > 0 { Some(index) } else { index.checked_sub(1) };
                to.and_then(|to| paths.get(to)).map(|path| Place { path: path.clone(), at: 0 })
            }
        };
        self.across = None;
        if let Some(next) = next {
            self.pen.go(next, marking);
        }
    }

    /// Every paragraph that is marked, or the one with the cursor.
    fn paragraphs(&self) -> Vec<Path> {
        let parts = self.pen.parts(&self.story);
        if parts.is_empty() {
            return vec![self.pen.head.path.clone()];
        }
        let several = parts.len() > 1;
        // One where only its very start is marked was not meant.
        parts.iter().enumerate().filter(|(index, (_, _, to))| !(several && *index + 1 == parts.len() && *to == 0)).map(|(_, (path, ..))| path.clone()).collect()
    }

    fn each(&mut self, mut change: impl FnMut(&mut Para)) {
        for path in self.paragraphs() {
            if let Some(para) = story::para_mut(&mut self.story, &path) {
                change(para);
                self.book.again(para);
            }
        }
    }

    /// Gives paragraphs a style, which is added if the file does not have it.
    fn style(&mut self, writing: Writing) {
        let name = match writing {
            Writing::Title => "Title",
            Writing::Heading => "Heading 1",
            Writing::Ordinary => "Normal",
        };
        let id = self.book.style_named(name).or_else(|| self.add_style(name));
        let ordinary = writing == Writing::Ordinary;
        self.each(|para| {
            match &id {
                Some(id) if !ordinary => docx::say(para, Element::with("w:pStyle", &[("w:val", id)])),
                _ => docx::unsay(para, "w:pStyle"),
            }
            for name in ["w:jc", "w:spacing", "w:outlineLvl"] {
                docx::unsay(para, name);
            }
            // The style says how large and how dark, not what was said before.
            let plain = |style: &Rc<Style>| {
                let mut raw = style.raw.clone();
                for name in ["w:sz", "w:szCs", "w:b", "w:color"] {
                    raw.remove(name);
                }
                Rc::new(Style { raw, ..style.as_ref().clone() })
            };
            for letter in para.letters.iter_mut().filter(|letter| letter.style.thing.is_none()) {
                letter.style = plain(&letter.style);
            }
            para.end = plain(&para.end);
        });
        self.pen.next = None;
    }

    fn styles_part(&mut self) -> String {
        if let Some(link) = self.book.links.values().find(|link| link.kind == "styles") {
            return link.to.clone();
        }
        let part = "word/styles.xml".to_owned();
        self.pack.put(&part, Element::with("w:styles", &[("xmlns:w", "http://schemas.openxmlformats.org/wordprocessingml/2006/main")]).write());
        self.pack.kind(&part, "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml");
        self.link("styles", &part);
        part
    }

    fn link(&mut self, kind: &str, part: &str) -> String {
        let id = self.pack.link(&self.main, kind, part, false);
        self.book.links = self.pack.links(&self.main).into_iter().map(|link| (link.id.clone(), link)).collect();
        id
    }

    fn add_style(&mut self, name: &str) -> Option<String> {
        let mut style = Element::read(docx::style_xml(name)?.as_bytes())?;
        style.unset("xmlns:w");
        if name != "Normal" && self.book.style_named("Normal").is_none() {
            style.remove("w:basedOn");
        }
        let part = self.styles_part();
        let mut styles = self.pack.xml(&part)?;
        let id = style.attr("w:styleId")?.to_owned();
        styles.push(style);
        self.pack.put(&part, styles.write());
        self.book.read_styles(&styles);
        Some(id)
    }

    /// The number of a list with dots or numbers, which is made if there is none.
    fn list(&mut self, numbers: bool) -> Option<u32> {
        // The one before carries on.
        let here = self.paragraphs().into_iter().next()?;
        let mut before = here.clone();
        if let Some(index) = before.last_mut().filter(|index| **index > 0) {
            *index -= 1;
            if let Some((list, level)) = story::para(&self.story, &before).and_then(|para| para.shape.list)
                && self.book.is_numbered(list, level) == Some(numbers)
            {
                return Some(list);
            }
        }
        let part = match self.book.links.values().find(|link| link.kind == "numbering") {
            Some(link) => link.to.clone(),
            None => {
                let part = "word/numbering.xml".to_owned();
                self.pack.put(&part, Element::with("w:numbering", &[("xmlns:w", "http://schemas.openxmlformats.org/wordprocessingml/2006/main")]).write());
                self.pack.kind(&part, "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml");
                self.link("numbering", &part);
                part
            }
        };
        let mut lists = self.pack.xml(&part)?;
        let next = |name: &str, id: &str, from: u32| lists.all(name).filter_map(|list| list.number(id)).fold(from, |most, id| most.max(id as u32 + 1));
        let (kind, list) = (next("w:abstractNum", "w:abstractNumId", 0), next("w:num", "w:numId", 1));
        let order = ["w:numPicBullet", "w:abstractNum", "w:num", "w:numIdMacAtCleanup"];
        // All the kinds have to come before all the lists.
        let after = lists.kids.iter().rposition(|kid| matches!(kid, Node::Element(kid) if order[..2].contains(&kid.name.as_str()))).map_or(0, |at| at + 1);
        lists.kids.insert(after, Node::Element(docx::list_xml(numbers, kind)));
        let after = lists.kids.iter().rposition(|kid| matches!(kid, Node::Element(kid) if order[..3].contains(&kid.name.as_str()))).map_or(0, |at| at + 1);
        lists.kids.insert(after, Node::Element(Element::with("w:num", &[("w:numId", &list.to_string())]).holding([Element::with("w:abstractNumId", &[("w:val", &kind.to_string())])])));
        self.pack.put(&part, lists.write());
        self.book.read_lists(&lists);
        Some(list)
    }

    fn set_list(&mut self, kind: List) {
        let list = match kind {
            List::None => Some(0),
            kind => self.list(kind == List::Numbers),
        };
        let Some(list) = list else { return };
        self.each(|para| {
            docx::unsay(para, "w:ind");
            if list == 0 && para.raw.child("w:numPr").is_some() {
                docx::unsay(para, "w:numPr");
            } else {
                let one = |name: &str, value: String| Element::with(name, &[("w:val", &value)]);
                docx::say(para, Element::new("w:numPr").holding([one("w:ilvl", "0".into()), one("w:numId", list.to_string())]));
            }
        });
    }

    /// Further in or out, for a list in a list.
    fn deeper(&mut self, deeper: bool) {
        self.each(|para| {
            let Some((list, level)) = para.shape.list else { return };
            let level = if deeper { (level + 1).min(8) } else { level.saturating_sub(1) };
            let one = |name: &str, value: String| Element::with(name, &[("w:val", &value)]);
            docx::say(para, Element::new("w:numPr").holding([one("w:ilvl", level.to_string()), one("w:numId", list.to_string())]));
        });
    }

    fn enter(&mut self) {
        let Some(para) = story::para(&self.story, &self.pen.head.path) else { return };
        // Enter on an empty line of a list is how people say that it has ended.
        if para.shape.list.is_some() && para.is_empty() && self.pen.marked().is_none() {
            return self.set_list(List::None);
        }
        let at_end = self.pen.head.at >= para.letters.len();
        let next = self.book.next_style(&para.shape.style).filter(|_| at_end);
        let was_heading = para.shape.heading > 0;
        self.pen.split(&mut self.story);
        if at_end && (was_heading || next.is_some()) {
            self.pen.next = None;
            let ordinary = next.filter(|next| self.book.style_named("Normal").as_ref() != Some(next));
            self.each(|para| {
                match &ordinary {
                    Some(next) => docx::say(para, Element::with("w:pStyle", &[("w:val", next)])),
                    None => docx::unsay(para, "w:pStyle"),
                }
                docx::unsay(para, "w:jc");
                docx::unsay(para, "w:pBdr");
                para.end = Rc::new(Style { raw: Element::new("w:rPr"), ..para.end.as_ref().clone() });
            });
        }
        // The end of a page is not carried on to the next.
        if at_end {
            let path = self.pen.head.path.clone();
            if story::para(&self.story, &path).is_some_and(|para| para.raw.child("w:pBdr").is_some()) {
                self.each(|para| docx::unsay(para, "w:pBdr"));
            }
        }
    }

    fn back(&mut self) {
        let para = story::para(&self.story, &self.pen.head.path);
        let starts = self.pen.head.at == 0 && self.pen.marked().is_none();
        if starts && para.is_some_and(|para| para.shape.list.is_some()) {
            return self.set_list(List::None);
        }
        self.pen.erase(&mut self.story, true);
    }

    /// The table that the cursor is in: its place, then its row and its box.
    fn in_table(&self) -> Option<(Path, usize, usize)> {
        let path = &self.pen.head.path;
        (path.len() >= 4).then(|| (path[..path.len() - 3].to_vec(), path[path.len() - 3], path[path.len() - 2]))
    }

    /// Tab goes to the next box of a table, and makes a new row after the last.
    fn tab(&mut self, back: bool) -> bool {
        let Some((table, row, cell)) = self.in_table() else { return false };
        let Some(Block::Table(own)) = story::block(&self.story, &table) else { return false };
        let boxes: Vec<(usize, usize)> = own.rows.iter().enumerate().flat_map(|(row, own)| own.cells.iter().enumerate().filter(|(_, cell)| !cell.under).map(move |(cell, _)| (row, cell))).collect();
        let index = boxes.iter().position(|one| *one == (row, cell)).unwrap_or(0);
        let (row, cell) = match (back, boxes.get(index + 1)) {
            (true, _) => boxes[index.saturating_sub(1)],
            (false, Some(next)) => *next,
            (false, None) => {
                self.keep(false);
                self.new_row(&table, own_rows(&self.story, &table) - 1, true);
                (own_rows(&self.story, &table) - 1, 0)
            }
        };
        let mut path = table;
        path.extend([row, cell]);
        let inside = story::block(&self.story, &path[..path.len() - 2]).and_then(|block| if let Block::Table(table) = block { story::paths(&table.rows.get(row)?.cells.get(cell)?.story).into_iter().next() } else { None });
        path.extend(inside.unwrap_or_else(|| vec![0]));
        let end = story::para(&self.story, &path).map_or(0, |para| para.letters.len());
        // What is in it is marked, so that typing takes its place.
        self.pen = Pen { tail: Place { path: path.clone(), at: 0 }, head: Place { path, at: end }, next: None };
        true
    }

    fn new_row(&mut self, table: &[usize], like: usize, below: bool) {
        let book = self.book.clone();
        let Some(own) = story::table_mut(&mut self.story, table) else { return };
        let Some(mut row) = own.rows.get(like).cloned() else { return };
        for cell in &mut row.cells {
            let end = story::paths(&cell.story).first().and_then(|path| story::para(&cell.story, path)).map(|para| (para.raw.clone(), para.end.clone()));
            let (raw, end) = end.unwrap_or_else(|| (Element::new("w:pPr"), book.para_from(Element::new("w:pPr")).end));
            let mut para = book.para_from(raw);
            (para.end, para.came) = (end, None);
            cell.story = vec![Rc::new(Block::Para(para))];
        }
        // A row of names is not repeated.
        if let Some(about) = row.raw.child_mut("w:trPr") {
            about.remove("w:tblHeader");
        }
        own.rows.insert(like + usize::from(below), row);
    }

    fn change_table(&mut self, act: &Act) {
        let Some((table, row, cell)) = self.in_table() else { return };
        self.keep(false);
        let mut to = None;
        match act {
            Act::RowAbove | Act::RowBelow => {
                let below = *act == Act::RowBelow;
                self.new_row(&table, row, below);
                to = Some((row + usize::from(below), cell));
            }
            Act::ColumnBefore | Act::ColumnAfter => {
                let after = usize::from(*act == Act::ColumnAfter);
                let book = self.book.clone();
                if let Some(own) = story::table_mut(&mut self.story, &table) {
                    let wide: f64 = own.columns.iter().sum();
                    for row in &mut own.rows {
                        let Some(mut new) = row.cells.get(cell.min(row.cells.len() - 1)).cloned() else { continue };
                        new.story = vec![Rc::new(Block::Para(book.para_from(Element::new("w:pPr"))))];
                        row.cells.insert((cell + after).min(row.cells.len()), new);
                    }
                    let own_wide = own.columns.get(cell).copied().unwrap_or(72.0);
                    own.columns.insert((cell + after).min(own.columns.len()), own_wide);
                    fit(own, wide);
                }
                to = Some((row, cell + after));
            }
            Act::TakeRow => {
                if own_rows(&self.story, &table) < 2 {
                    return self.take_table(&table);
                }
                if let Some(own) = story::table_mut(&mut self.story, &table) {
                    own.rows.remove(row);
                    to = Some((row.min(own.rows.len() - 1), cell));
                }
            }
            Act::TakeColumn => {
                let alone = |story: &Story| matches!(story::block(story, &table), Some(Block::Table(own)) if own.columns.len() < 2);
                if alone(&self.story) {
                    return self.take_table(&table);
                }
                if let Some(own) = story::table_mut(&mut self.story, &table) {
                    let wide: f64 = own.columns.iter().sum();
                    for row in &mut own.rows {
                        if row.cells.len() > cell && row.cells.len() > 1 {
                            row.cells.remove(cell);
                        }
                    }
                    if cell < own.columns.len() {
                        own.columns.remove(cell);
                    }
                    fit(own, wide);
                    to = Some((row, cell.saturating_sub(1)));
                }
            }
            _ => self.take_table(&table),
        }
        if let Some((row, cell)) = to {
            let mut path = table;
            path.extend([row, cell, 0]);
            self.pen = Pen::at(Place { path, at: 0 });
        }
    }

    fn take_table(&mut self, table: &[usize]) {
        if let Some((list, index)) = story::list_mut(&mut self.story, table) {
            list.remove(index);
            if list.is_empty() {
                list.push(Rc::new(Block::Para(self.book.para_from(Element::new("w:pPr")))));
            }
            self.pen = Pen::at(Place { path: table.to_vec(), at: 0 });
        }
    }

    fn add_table(&mut self, across: usize, down: usize) {
        self.pen.remove_marked(&mut self.story);
        let Some(line) = self.line_of(&self.pen.head) else { return };
        let page = &self.pages[line.page.min(self.pages.len() - 1)];
        let section = &self.sections[page.section];
        let inner = section.wide - section.margins[0] - section.margins[2];
        let wide = if self.pen.head.path.len() > 1 { 240.0 } else { ((inner - section.apart * (section.columns - 1) as f64) / section.columns as f64).max(100.0) };
        let edge = Edge { width: 0.75, colour: [0, 0, 0], dash: false };
        let looks = CellLook { edges: std::array::from_fn(|_| Some(edge.clone())), margins: [2.8, 2.8, 5.4, 5.4], behind: None, middle: Align::Left };
        // Without room under each line, or the boxes would look too tall.
        let raw = Element::new("w:pPr").holding([Element::with("w:spacing", &[("w:before", "0"), ("w:after", "0")])]);
        let cell = Cell { raw: Element::new("w:tcPr"), story: vec![Rc::new(Block::Para(Para { came: None, ..self.book.para_from(raw) }))], across: 1, under: false, looks };
        let row = TableRow { raw: Element::new("w:tr"), cells: vec![cell; across], height: None, exact: false, skip: 0 };
        let side = |name: &str| Element::with(name, &[("w:val", "single"), ("w:sz", "6"), ("w:space", "0"), ("w:color", "000000")]);
        let margin = |name: &str| Element::with(name, &[("w:w", "57"), ("w:type", "dxa")]);
        let about = Element::new("w:tblPr").holding([
            Element::with("w:tblW", &[("w:w", &((wide * 20.0) as i64).to_string()), ("w:type", "dxa")]),
            Element::with("w:tblInd", &[("w:w", "108"), ("w:type", "dxa")]),
            Element::new("w:tblBorders").holding(["w:top", "w:left", "w:bottom", "w:right", "w:insideH", "w:insideV"].map(side)),
            Element::with("w:tblLayout", &[("w:type", "fixed")]),
            Element::new("w:tblCellMar").holding(["w:top", "w:bottom"].map(margin)),
        ]);
        let mut table = Table { raw: vec![about, Element::new("w:tblGrid")], columns: vec![1.0; across], rows: vec![row; down], came: None, left: 0.0, align: Align::Left };
        fit(&mut table, wide);
        // On an empty line it takes the place of the line, and there is always a
        // line after it to go on typing.
        let empty = story::para(&self.story, &self.pen.head.path).is_some_and(Para::is_empty);
        if !empty {
            self.pen.split(&mut self.story);
        }
        let path = self.pen.head.path.clone();
        if let Some((list, index)) = story::list_mut(&mut self.story, &path) {
            list.insert(index, Rc::new(Block::Table(table)));
        }
        let mut path = path;
        path.extend([0, 0, 0]);
        self.pen = Pen::at(Place { path, at: 0 });
    }

    fn picture_on_page(&mut self, bytes: &[u8]) -> bool {
        let Some(picture) = Picture::read(bytes) else { return false };
        self.keep(false);
        let (w, h) = (f64::from(picture.size().0), f64::from(picture.size().1));
        let page = self.line_of(&self.pen.head).map_or(0, |line| line.page).min(self.pages.len() - 1);
        let section = &self.sections[self.pages[page].section];
        let room = if self.pen.head.path.len() > 1 { (160.0, 160.0) } else { (section.wide - section.margins[0] - section.margins[2], (section.tall - section.margins[1] - section.margins[3]) * 0.6) };
        // As large as it was meant to be, but never larger than the page.
        let part = (room.0 / w).min(room.1 / h).min(0.75);
        let size = (w * part, h * part);
        let id = self.pack.picture(&self.main, bytes);
        self.book.links = self.pack.links(&self.main).into_iter().map(|link| (link.id.clone(), link)).collect();
        self.book.learn_picture(&id, bytes);
        let number = 1000 + self.before.len();
        let raw = docx::picture_xml(&id, size, number, "");
        let look = self.pen.look(&self.story);
        self.pen.put_thing(&mut self.story, Style { raw, inside: None, look, thing: Some(Thing::Picture { picture: Some(Rc::new(picture)), size, crop: [0.0; 4] }) });
        true
    }

    /// A picture that is marked by itself.
    fn marked_picture(&self) -> Option<(Place, (f64, f64))> {
        let (from, to) = self.pen.marked()?;
        if from.path != to.path || to.at != from.at + 1 {
            return None;
        }
        match &story::para(&self.story, &from.path)?.letters.get(from.at)?.style.thing {
            Some(Thing::Picture { size, .. }) => Some((from, *size)),
            _ => None,
        }
    }

    fn picture_size(&mut self, by: f64) {
        let Some((place, size)) = self.marked_picture() else { return };
        let page = self.line_of(&place).map_or(0, |line| line.page).min(self.pages.len() - 1);
        let section = &self.sections[self.pages[page].section];
        let most = ((section.wide - section.margins[0] - section.margins[2]) / size.0).min((section.tall - section.margins[1] - section.margins[3]) / size.1);
        let by = by.min(most).max(24.0 / size.0.max(size.1));
        let size = (size.0 * by, size.1 * by);
        self.keep(false);
        if let Some(letter) = story::para_mut(&mut self.story, &place.path).and_then(|para| para.letters.get_mut(place.at)) {
            let mut style = letter.style.as_ref().clone();
            set_extent(&mut style.raw, size);
            if let Some(Thing::Picture { size: own, .. }) = &mut style.thing {
                *own = size;
            }
            letter.style = Rc::new(style);
        }
    }

    fn row_text(&self) -> Option<(String, usize)> {
        let para = story::para(&self.story, &self.pen.head.path)?;
        let at = para.letters[..self.pen.head.at.min(para.letters.len())].iter().filter(|letter| letter.is_seen()).count();
        Some((para.text(), at))
    }

    fn change(&mut self, change: &Change) {
        let book = self.book.clone();
        self.pen.change(&mut self.story, &book, change);
    }
}

fn own_rows(story: &Story, table: &[usize]) -> usize {
    if let Some(Block::Table(own)) = story::block(story, table) { own.rows.len() } else { 0 }
}

/// Makes the columns as wide as this together, and says so in the file.
fn fit(table: &mut Table, wide: f64) {
    let now: f64 = table.columns.iter().sum();
    table.columns.iter_mut().for_each(|column| *column *= wide / now.max(1.0));
    let twips = |points: f64| ((points * 20.0).round() as i64).to_string();
    let grid = Element::new("w:tblGrid").holding(table.columns.iter().map(|column| Element::with("w:gridCol", &[("w:w", &twips(*column))])));
    table.raw.retain(|raw| raw.name != "w:tblGrid");
    table.raw.push(grid);
    for row in &mut table.rows {
        let mut at = row.skip;
        for cell in &mut row.cells {
            let own: f64 = table.columns.iter().skip(at).take(cell.across).sum();
            cell.raw.name = "w:tcPr".into();
            cell.raw.put(Element::with("w:tcW", &[("w:w", &twips(own)), ("w:type", "dxa")]), &["w:cnfStyle", "w:tcW", "w:gridSpan", "w:hMerge", "w:vMerge", "w:tcBorders", "w:shd", "w:noWrap", "w:tcMar", "w:textDirection", "w:tcFitText", "w:vAlign", "w:hideMark"]);
            at += cell.across;
        }
    }
}

fn set_extent(element: &mut Element, size: (f64, f64)) {
    if matches!(element.name.as_str(), "wp:extent" | "a:ext") && element.attr("cx").is_some() {
        element.set("cx", ((size.0 * 12700.0) as i64).to_string());
        element.set("cy", ((size.1 * 12700.0) as i64).to_string());
    }
    element.elements_mut().for_each(|kid| set_extent(kid, size));
}

impl Editor for Words {
    fn size(&self) -> (f64, f64) {
        let wide = self.pages.iter().map(|page| page.area[2]).fold(0.0, f64::max);
        (wide, self.pages.last().map_or(100.0, |page| page.area[1] + page.area[3]))
    }

    fn pages(&self) -> Vec<Area> {
        self.pages.iter().map(|page| page.area).collect()
    }

    fn paint(&self, screen: &mut Screen, area: Area) {
        const DESK: Colour = [214, 211, 204];
        for (index, page) in self.pages.iter().enumerate() {
            let [x, y, w, h] = page.area;
            if y > area[1] + area[3] || y + h + GAP < area[1] {
                continue;
            }
            screen.rect([x, y, w, h], WHITE);
            screen.rect([x, y + h, w, GAP], DESK);
            screen.rect([x, y + h - 0.5, w, 0.5], [150, 146, 138]);
            self.page(screen, index, (area[1], area[1] + area[3]));
        }
    }

    fn press(&mut self, x: f64, y: f64, count: i32, shift: bool) {
        self.typing = false;
        self.across = None;
        let Some(place) = self.place_at(x, y) else { return };
        // A picture is chosen by pressing on it.
        if count == 1 && !shift && let Some(para) = story::para(&self.story, &place.path) {
            for at in [place.at, place.at.wrapping_sub(1)] {
                let is_picture = para.letters.get(at).is_some_and(|letter| matches!(letter.style.thing, Some(Thing::Picture { .. })));
                let (Some(from), Some(size)) = (self.cursor_area(&Place { at, ..place.clone() }).filter(|_| is_picture), para.letters.get(at).map(crate::text::width)) else { continue };
                if (from[0]..from[0] + size).contains(&x) {
                    self.pen = Pen { tail: Place { at, ..place.clone() }, head: Place { at: at + 1, ..place }, next: None };
                    return;
                }
            }
        }
        match count {
            2 => {
                if let Some(para) = story::para(&self.story, &place.path) {
                    let (from, to) = story::word_at(para, place.at);
                    self.pen = Pen { tail: Place { at: from, ..place.clone() }, head: Place { at: to, ..place }, next: None };
                }
            }
            3.. => {
                let end = story::para(&self.story, &place.path).map_or(0, |para| para.letters.len());
                self.pen = Pen { tail: Place { at: 0, ..place.clone() }, head: Place { at: end, ..place }, next: None };
            }
            _ => self.pen.go(place, shift),
        }
    }

    fn drag(&mut self, x: f64, y: f64) {
        if let Some(place) = self.place_at(x, y) {
            self.pen.go(place, true);
        }
    }

    fn release(&mut self, _: f64, _: f64) -> bool {
        false
    }

    fn link_at(&self, x: f64, y: f64) -> Option<String> {
        let place = self.place_at(x, y)?;
        let letter = story::para(&self.story, &place.path)?.letters.get(place.at)?;
        let link = letter.style.inside.as_ref()?;
        let id = if link.name == "w:hyperlink" { link.attr("r:id") } else { link.find("w:hyperlink").and_then(|link| link.attr("r:id")) }?;
        self.book.links.get(id).filter(|link| link.outside).map(|link| link.to.clone())
    }

    fn go(&mut self, to: Move, marking: bool) {
        self.move_by(to, marking);
    }

    fn type_in(&mut self, text: &str) {
        self.keep(true);
        self.pen.type_in(&mut self.story, text);
        // One step back takes away about a word.
        if text.ends_with(' ') {
            self.typing = false;
        }
        self.set_out();
    }

    fn paste(&mut self, text: &str) {
        self.keep(false);
        self.pen.paste(&mut self.story, text);
        self.set_out();
    }

    fn picture(&mut self, bytes: &[u8]) -> bool {
        let done = self.picture_on_page(bytes);
        self.set_out();
        done
    }

    fn enter(&mut self, line: bool) {
        self.keep(false);
        if line { self.pen.type_in(&mut self.story, "\n") } else { Self::enter(self) }
        self.set_out();
    }

    fn erase(&mut self, before: bool, word: bool) {
        self.keep(!word);
        if word && self.pen.marked().is_none() {
            let to = if before { story::word_left(&self.story, &self.pen.head) } else { story::word_right(&self.story, &self.pen.head) };
            if let Some(to) = to {
                self.pen.head = to;
            }
        }
        if before { self.back() } else { self.pen.erase(&mut self.story, false) }
        self.set_out();
    }

    fn tab(&mut self, back: bool) -> bool {
        if self.in_table().is_some() {
            Self::tab(self, back);
        } else {
            let in_list = story::para(&self.story, &self.pen.head.path).is_some_and(|para| para.shape.list.is_some());
            self.keep(false);
            if in_list {
                self.deeper(!back);
            } else if !back {
                self.pen.type_in(&mut self.story, "\t");
            }
        }
        self.set_out();
        true
    }

    fn escape(&mut self) {
        self.pen.tail = self.pen.head.clone();
    }

    fn copied(&self) -> String {
        self.pen.copied(&self.story)
    }

    fn act(&mut self, act: &Act) {
        match act {
            Act::Undo => {
                if let Some((story, place)) = self.before.pop() {
                    self.after.push((std::mem::replace(&mut self.story, story), self.pen.head.clone()));
                    self.pen = Pen::at(place);
                }
                self.typing = false;
            }
            Act::Redo => {
                if let Some((story, place)) = self.after.pop() {
                    self.before.push((std::mem::replace(&mut self.story, story), self.pen.head.clone()));
                    self.pen = Pen::at(place);
                }
                self.typing = false;
            }
            Act::MarkAll => {
                self.pen = Pen { tail: story::first(&self.story), head: story::last(&self.story), next: None };
                return;
            }
            Act::RowAbove | Act::RowBelow | Act::ColumnBefore | Act::ColumnAfter | Act::TakeRow | Act::TakeColumn | Act::TakeTable => self.change_table(act),
            Act::PictureSize(by) => self.picture_size(*by),
            act => {
                self.keep(false);
                let look = self.pen.look(&self.story);
                match act {
                    Act::Bold => self.change(&Change::Bold(!look.bold)),
                    Act::Italic => self.change(&Change::Italic(!look.italic)),
                    Act::Underline => self.change(&Change::Underline(!look.underline)),
                    Act::Size(size) => self.change(&Change::Size(*size)),
                    Act::Font(name) => self.change(&Change::Font(name.clone())),
                    Act::Colour(colour) => self.change(&Change::Colour(*colour)),
                    Act::Writing(writing) => self.style(*writing),
                    Act::Side(side) => {
                        let name = match side {
                            Side::Left => "left",
                            Side::Middle => "center",
                            Side::Right => "right",
                        };
                        self.each(|para| docx::say(para, Element::with("w:jc", &[("w:val", name)])));
                    }
                    Act::List(list) => self.set_list(*list),
                    Act::Apart(times) => {
                        let line = ((times * 240.0).round() as i64).to_string();
                        self.each(|para| {
                            let mut spacing = para.raw.child("w:spacing").cloned().unwrap_or_else(|| Element::new("w:spacing"));
                            spacing.set("w:line", line.as_str());
                            spacing.set("w:lineRule", "auto");
                            docx::say(para, spacing);
                        });
                    }
                    Act::NewPage => {
                        // Typing goes on in a paragraph of its own on the new page.
                        self.pen.type_in(&mut self.story, "\u{c}");
                        self.pen.split(&mut self.story);
                    }
                    Act::LineAcross => {
                        if !story::para(&self.story, &self.pen.head.path).is_some_and(Para::is_empty) {
                            self.pen.split(&mut self.story);
                        }
                        let line = Element::with("w:bottom", &[("w:val", "single"), ("w:sz", "8"), ("w:space", "1"), ("w:color", "404040")]);
                        self.each(|para| docx::say(para, Element::new("w:pBdr").holding([line.clone()])));
                        self.pen.split(&mut self.story);
                        self.each(|para| docx::unsay(para, "w:pBdr"));
                    }
                    Act::Table { across, down } => self.add_table((*across).clamp(1, 20), (*down).clamp(1, 200)),
                    _ => {}
                }
            }
        }
        self.set_out();
    }

    fn find(&mut self, words: &str) -> bool {
        self.pen.find(&self.story, words, false)
    }

    fn put_right(&mut self, wrong: &str, right: &str) {
        self.keep(false);
        let mut stay = self.pen.head.clone();
        let mut pen = Pen::at(story::first(&self.story));
        let mut last = None;
        while pen.find(&self.story, wrong, true) {
            // The search starts again from the top, and then it is finished.
            if last.as_ref().is_some_and(|last| pen.tail <= *last) {
                break;
            }
            let same: String = story::para(&self.story, &pen.tail.path).map(|para| para.letters[pen.tail.at..pen.head.at].iter().map(|letter| letter.c).collect()).unwrap_or_default();
            if same == wrong {
                let (from, to) = (pen.tail.at, pen.head.at);
                pen.type_in(&mut self.story, right);
                // The person carries on writing where they were.
                if stay.path == pen.head.path && stay.at > from {
                    stay.at = if stay.at >= to { stay.at + pen.head.at - to } else { pen.head.at };
                }
            }
            last = Some(Place { at: pen.head.at.max(1) - 1, ..pen.head.clone() });
        }
        self.pen = Pen::at(stay);
        self.set_out();
    }

    fn told(&self) -> Told {
        let marked = self.pen.marked();
        let picture = self.marked_picture();
        let mut places = Vec::new();
        if picture.is_none() && marked.is_some() {
            let parts: HashMap<Path, (usize, usize)> = self.pen.parts(&self.story).into_iter().map(|(path, from, to)| (path, (from, to))).collect();
            for line in &self.laid.lines {
                let (Some((from, to)), row) = (parts.get(line.path.as_ref()), line.row()) else { continue };
                if *from <= row.to && *to >= row.from && (from < to || parts.len() > 1) {
                    let (left, right) = (row.at((*from).max(row.from)), row.at((*to).min(row.to)));
                    // The end of a paragraph shows as a small mark.
                    let wide = (right - left).max(if parts.len() > 1 { 4.0 } else { 0.0 });
                    if wide > 0.0 {
                        places.push([line.x + left, line.y, wide, row.height]);
                    }
                }
            }
        }
        let object = picture.as_ref().and_then(|(place, size)| self.cursor_area(place).map(|area| [area[0], area[1] + area[3] - size.1, size.0, size.1]));
        let look: Look = self.pen.look(&self.story);
        let shape = story::para(&self.story, &self.pen.head.path).map(|para| para.shape.clone()).unwrap_or_default();
        let (line, at) = self.row_text().unwrap_or_default();
        let page = self.line_of(&self.pen.head).map_or(0, |line| line.page);
        Told {
            cursor: self.cursor_area(&self.pen.head).filter(|_| object.is_none()),
            marked: places,
            object,
            line: line.replace(THING, " "),
            at,
            parts: Vec::new(),
            part: 0,
            page: (page + 1, self.pages.len()),
            now: Now {
                bold: look.bold,
                italic: look.italic,
                underline: look.underline,
                size: look.size,
                font: look.font.to_string(),
                side: match shape.align {
                    Align::Middle => Side::Middle,
                    Align::Right => Side::Right,
                    _ => Side::Left,
                },
                list: match (&shape.label, shape.numbered) {
                    (None, _) => List::None,
                    (Some(_), true) => List::Numbers,
                    _ => List::Dots,
                },
                label: shape.label.map(|(text, _)| text.to_string()).unwrap_or_default(),
                writing: match shape.heading {
                    0 => Writing::Ordinary,
                    1 if self.book.style_named("Title").as_deref() == Some(&shape.style) => Writing::Title,
                    _ => Writing::Heading,
                },
                heading: shape.heading,
                table: self.in_table().and_then(|(table, row, cell)| if let Some(Block::Table(own)) = story::block(&self.story, &table) { Some((row + 1, cell + 1, own.rows.len(), own.columns.len())) } else { None }),
                undo: !self.before.is_empty(),
                redo: !self.after.is_empty(),
            },
            ..Told::default()
        }
    }

    fn marked_words(&self) -> String {
        if self.marked_picture().is_some() { "A picture".into() } else { self.copied() }
    }

    fn words(&self) -> String {
        story::words(&self.story)
    }

    fn bytes(&mut self) -> Option<Vec<u8>> {
        let mut body = Element::new("w:body");
        body.kids = docx::written(&self.story);
        body.push(self.last_section.clone());
        let mut root = self.root.clone();
        *root.child_mut("w:body")? = body;
        let written = root.write();
        // What cannot be read again must never take the place of a letter.
        Element::read(&written)?;
        self.pack.put(&self.main, written);
        self.pack.bytes()
    }

    fn print(&self) -> Option<Vec<u8>> {
        let mut document = krilla::Document::new();
        for index in 0..self.pages.len() {
            let [_, y, w, h] = self.pages[index].area;
            let mut page = document.start_page_with(krilla::page::PageSettings::from_wh(w as f32, h as f32)?);
            let mut surface = page.surface();
            surface.push_transform(&krilla::geom::Transform::from_translate(0.0, -y as f32));
            self.page(&mut Paper::new(&mut surface), index, (y, y + h));
            surface.pop();
            surface.finish();
            page.finish();
        }
        document.finish().ok()
    }
}

impl Words {
    /// Draws one page with what is at its top and bottom.
    fn page(&self, canvas: &mut dyn Canvas, index: usize, seen: (f64, f64)) {
        let page = &self.pages[index];
        let section = &self.sections[page.section];
        let count = self.pages.len();
        let [x, y, w, h] = page.area;
        let first = page.first && section.first_differs;
        for (which, part) in section.edges[usize::from(!first)].iter().enumerate() {
            let Some((story, laid)) = part.as_ref().and_then(|part| self.edges.get(part)) else { continue };
            let top = if which == 0 { y + section.from_edge[0] } else { y + h - section.from_edge[1] - laid.height };
            let mut own = laid.clone();
            own = own.at(x + section.margins[0], top, index);
            flow::draw(canvas, &own, story, seen, index, count);
        }
        flow::draw(canvas, &self.laid, &self.story, seen, index, count);
        // The notes go after everything else, where they can all be read.
        if let Some(notes) = self.notes.as_ref().filter(|_| index + 1 == count) {
            let wide = w - section.margins[0] - section.margins[2];
            let laid = flow::flow(notes, &[], &mut flow::Box { left: 0.0, wide }, &mut Known::default());
            let end = self.laid.lines.iter().filter(|line| line.page == index).map(|line| line.y + line.row().height).fold(y, f64::max);
            let top = (y + h - section.margins[3] - laid.height).max(end + 10.0);
            canvas.line((x + section.margins[0], top - 5.0), (x + section.margins[0] + 140.0, top - 5.0), 0.5, [80, 80, 80], None);
            flow::draw(canvas, &laid.at(x + section.margins[0], top, index), notes, seen, index, count);
        }
    }
}
