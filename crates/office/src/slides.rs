//! Slides that are open, and everything that can be done to them.

use crate::{
    canvas::{Area, Canvas, Colour, Paper, Picture, Screen},
    deck::{self, Deck, EMU, Fit, Item, Kind, Slide, at_path, at_path_mut, next_id, set_area},
    docx::colour_name,
    editor::{Editor, Told},
    pack::{Pack, Trouble},
    story::{self, Block, Change, Para, Pen, Place},
    text::{Align, THING},
    xml::{Element, Node},
};
use companion_core::office::{Act, Layout, List, Move, Now, Side, Writing};
use std::rc::Rc;

/// How far an arrow key moves something.
const STEP: f64 = 10.0;
/// How near to a corner or an edge is near enough.
const NEAR: f64 = 12.0;

/// How it was: the slides, which one was shown, and what was used on it.
type Kept = (Vec<Slide>, usize, Option<usize>, Place);

#[derive(Clone, Copy)]
struct Drag {
    from: (f64, f64),
    area: Area,
    /// Which corner is pulled: whether it is the right one, and the lower one.
    corner: Option<(bool, bool)>,
    moved: bool,
}

pub struct Slides {
    deck: Deck,
    at: usize,
    items: Vec<Item>,
    /// The thing that is being used, and whether its words are being typed.
    chosen: Option<usize>,
    typing: bool,
    pen: Pen,
    before: Vec<Kept>,
    after: Vec<Kept>,
    /// Typing goes on in the same step back until something else is done.
    going_on: bool,
    across: Option<f64>,
    drag: Option<Drag>,
    said: String,
}

/// The order that a paragraph's settings have to be in.
const PARA: [&str; 17] = ["a:lnSpc", "a:spcBef", "a:spcAft", "a:buClrTx", "a:buClr", "a:buSzTx", "a:buSzPct", "a:buSzPts", "a:buFontTx", "a:buFont", "a:buNone", "a:buAutoNum", "a:buChar", "a:buBlip", "a:tabLst", "a:defRPr", "a:extLst"];

fn emu(points: f64) -> String {
    ((points * EMU).round() as i64).to_string()
}

fn bullets(raw: &mut Element, list: List) {
    for name in ["a:buNone", "a:buAutoNum", "a:buChar", "a:buBlip", "a:buFont", "a:buFontTx"] {
        raw.remove(name);
    }
    if list == List::None {
        raw.set("marL", "0");
        raw.set("indent", "0");
        return raw.put(Element::new("a:buNone"), &PARA);
    }
    let level = raw.number("lvl").unwrap_or(0.0).clamp(0.0, 8.0);
    raw.set("marL", emu(27.0 + level * 36.0));
    raw.set("indent", emu(-27.0));
    raw.put(Element::with("a:buFont", &[("typeface", if list == List::Dots { "Arial" } else { "+mj-lt" })]), &PARA);
    raw.put(if list == List::Dots { Element::with("a:buChar", &[("char", "•")]) } else { Element::with("a:buAutoNum", &[("type", "arabicPeriod")]) }, &PARA);
}

/// A shape without what it says.
fn emptied(mut cell: Element) -> Element {
    if let Some(body) = cell.child_mut("a:txBody") {
        let end = body.child("a:p").and_then(|para| para.child("a:endParaRPr").or_else(|| para.child("a:r")?.child("a:rPr"))).cloned();
        let about = body.child("a:p").and_then(|para| para.child("a:pPr")).cloned();
        body.remove("a:p");
        body.push(Element::new("a:p").holding(about.into_iter().chain(end.map(|end| Element { name: "a:endParaRPr".into(), ..end }))));
    }
    if let Some(about) = cell.kids.iter().position(|kid| matches!(kid, Node::Element(kid) if kid.name == "a:extLst")) {
        cell.kids.remove(about);
    }
    cell
}

impl Slides {
    pub fn new() -> Self {
        Self::from_pack(deck::new()).unwrap_or_else(|_| unreachable!("our own slides can be read"))
    }

    pub fn from_pack(pack: Pack) -> Result<Self, Trouble> {
        let deck = Deck::read(pack)?;
        let mut slides = Self { deck, at: 0, items: Vec::new(), chosen: None, typing: false, pen: Pen::default(), before: Vec::new(), after: Vec::new(), going_on: false, across: None, drag: None, said: String::new() };
        slides.show(0);
        Ok(slides)
    }

    /// Shows a slide, ready to type in the first thing on it.
    fn show(&mut self, at: usize) {
        self.at = at.min(self.deck.slides.len() - 1);
        self.items = self.deck.items(self.at);
        self.chosen = None;
        self.going_on = false;
        if let Some(first) = self.items.iter().position(Item::is_words) {
            self.write_in(first, false);
        }
        let first = if self.items.is_empty() { "There is nothing on it.".into() } else { self.describe() };
        self.said = format!("Slide {} of {}. {first}", self.at + 1, self.deck.slides.len());
    }

    /// Reads the slide again after something on it was changed.
    fn again(&mut self) {
        self.items = self.deck.items(self.at);
        let Some(index) = self.chosen else { return };
        if index >= self.items.len() {
            self.chosen = None;
            self.typing = false;
            return;
        }
        let story = &self.items[index].story;
        for place in [&mut self.pen.head, &mut self.pen.tail] {
            match story::para(story, &place.path) {
                Some(para) => place.at = place.at.min(para.letters.len()),
                None => *place = story::last(story),
            }
        }
        self.typing &= self.items[index].is_words();
    }

    fn write_in(&mut self, index: usize, at_end: bool) {
        let story = &self.items[index].story;
        self.pen = Pen::at(if at_end { story::last(story) } else { story::first(story) });
        self.chosen = Some(index);
        self.typing = true;
        self.across = None;
    }

    fn item(&self) -> Option<&Item> {
        self.items.get(self.chosen?)
    }

    fn keep(&mut self, typing: bool) {
        self.said.clear();
        self.across = None;
        if typing && self.going_on {
            return;
        }
        self.going_on = typing;
        self.after.clear();
        self.before.push(self.kept());
        if self.before.len() > 300 {
            self.before.remove(0);
        }
    }

    fn kept(&self) -> Kept {
        (self.deck.slides.clone(), self.at, self.chosen, self.pen.head.clone())
    }

    fn go_back_to(&mut self, (slides, at, chosen, place): Kept) {
        self.deck.slides = slides;
        self.at = at.min(self.deck.slides.len() - 1);
        self.items = self.deck.items(self.at);
        self.going_on = false;
        self.chosen = chosen.filter(|index| *index < self.items.len());
        self.typing = self.item().is_some_and(Item::is_words);
        self.pen = Pen::at(place);
        self.again();
    }

    fn root(&mut self) -> &mut Element {
        Rc::make_mut(&mut self.deck.slides[self.at].root)
    }

    /// Something to type in: what is used now, or an empty place, or a new box.
    fn ready(&mut self) {
        if self.typing {
            return;
        }
        let words = |item: &Item| item.is_words();
        let index = self.chosen.filter(|index| words(&self.items[*index])).or_else(|| self.items.iter().position(Item::is_empty)).or_else(|| self.items.iter().position(words));
        match index {
            Some(index) => self.write_in(index, true),
            None => self.new_box(),
        }
    }

    /// Changes the words of the thing that is used, and puts them in the slide.
    fn write(&mut self, change: impl FnOnce(&mut Pen, &mut Item)) {
        let Some(index) = self.chosen.filter(|index| self.items[*index].is_words()) else { return };
        change(&mut self.pen, &mut self.items[index]);
        self.put_words(index);
        // It gets as tall as what it says.
        let item = &self.items[index];
        let need = item.laid.height + item.room[1] + item.room[3];
        if item.fit == Fit::Grow && matches!(item.kind, Kind::Words) && (need - item.area[3]).abs() > 0.5 && item.path.len() == 3 {
            let [x, y, w, _] = item.area;
            self.place(index, [x, y, w, need]);
        }
    }

    fn put_words(&mut self, index: usize) {
        let items = std::mem::take(&mut self.items);
        if let Some(shape) = at_path_mut(self.root(), &items[index].path) {
            deck::put_words(shape, &items[index]);
        }
        self.items = items;
        self.again();
    }

    /// Every paragraph that is marked, or the one with the cursor, or all of a box.
    fn each(&mut self, change: impl Fn(&mut Para)) {
        let all = !self.typing;
        self.write(|pen, item| {
            let paths = if all {
                story::paths(&item.story)
            } else if pen.marked().is_none() {
                vec![pen.head.path.clone()]
            } else {
                let parts = pen.parts(&item.story);
                let several = parts.len() > 1;
                parts.iter().enumerate().filter(|(index, (_, _, to))| !(several && *index + 1 == parts.len() && *to == 0)).map(|(_, (path, ..))| path.clone()).collect()
            };
            for path in paths {
                if let Some(para) = story::para_mut(&mut item.story, &path) {
                    change(para);
                }
            }
        });
    }

    fn change(&mut self, change: &Change) {
        let all = !self.typing;
        let Some(index) = self.chosen.filter(|index| self.items[*index].is_words()) else { return };
        // The looks for what is typed next are not in the file yet.
        let mut pen = self.pen.clone();
        if all {
            pen = Pen { tail: story::first(&self.items[index].story), head: story::last(&self.items[index].story), next: None };
        }
        let mut story = std::mem::take(&mut self.items[index].story);
        pen.change(&mut story, &self.items[index], change);
        self.items[index].story = story;
        self.put_words(index);
        if !all {
            self.pen = pen;
        }
    }

    /// Puts something at another place. It must not be inside of a group.
    fn place(&mut self, index: usize, area: Area) {
        let path = self.items[index].path.clone();
        let old = self.items[index].area;
        let picture = !matches!(self.items[index].kind, Kind::Words);
        if let Some(shape) = at_path_mut(self.root(), &path) {
            set_area(shape, area);
            // The columns of a table are as wide as the table, and so are its rows tall.
            if let Some(table) = shape.at_mut("a:graphic/a:graphicData/a:tbl").filter(|_| picture) {
                let scale = |element: &mut Element, name: &str, by: f64| {
                    if let Some(size) = element.number(name) {
                        element.set(name, ((size * by).round() as i64).to_string());
                    }
                };
                if let Some(grid) = table.child_mut("a:tblGrid") {
                    grid.elements_mut().for_each(|column| scale(column, "w", area[2] / old[2].max(1.0)));
                }
                table.elements_mut().filter(|row| row.name == "a:tr").for_each(|row| scale(row, "h", area[3] / old[3].max(1.0)));
            }
        }
        self.again();
    }

    fn is_loose(&self, index: usize) -> bool {
        self.items[index].path.len() == 3
    }

    /// What is used now, and what it says, for somebody who can't see it.
    fn describe(&self) -> String {
        let (Some(index), Some(item)) = (self.chosen, self.item()) else { return "Nothing is chosen.".into() };
        let mut say = format!("{}, {} of {}. ", item.says(), index + 1, self.items.len());
        match &item.kind {
            Kind::Words if item.is_empty() => say.push_str(item.prompt().unwrap_or("It is empty")),
            Kind::Words => say.push_str(story::words(&item.story).trim()),
            Kind::Table => {
                if let Some((row, column, rows, columns)) = self.in_table() {
                    say.push_str(&format!("Row {row} of {rows}, column {column} of {columns}. "));
                }
                say.push_str(&story::para(&item.story, &self.pen.head.path).map(Para::text).filter(|text| !text.trim().is_empty()).unwrap_or_else(|| "Empty".into()));
            }
            _ => say.push_str(item.name.trim_start_matches("\u{0}diagram")),
        }
        say.trim_end().to_owned()
    }

    /// The row and column in a table from 1, and how many it has.
    fn in_table(&self) -> Option<(usize, usize, usize, usize)> {
        let item = self.item().filter(|_| self.typing)?;
        let (Some(Block::Table(table)), [_, row, cell, ..]) = (item.story.first().map(Rc::as_ref), self.pen.head.path.as_slice()) else { return None };
        Some((row + 1, cell + 1, table.rows.len(), table.columns.len()))
    }

    fn next(&mut self, back: bool) {
        let count = self.items.len();
        if count == 0 {
            self.said = "There is nothing on this slide.".into();
            return;
        }
        let next = match (self.chosen, back) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        };
        self.choose(next);
    }

    fn choose(&mut self, index: usize) {
        self.going_on = false;
        if self.items[index].is_words() {
            let table = matches!(self.items[index].kind, Kind::Table);
            self.write_in(index, !table);
        } else {
            self.chosen = Some(index);
            self.typing = false;
        }
        self.said = self.describe();
    }

    /// The next box of a table, or nothing after the last one.
    fn next_cell(&mut self, back: bool) -> bool {
        if self.in_table().is_none() {
            return false;
        }
        let Some(item) = self.item() else { return false };
        let paths = story::paths(&item.story);
        let here = self.pen.head.path[..3].to_vec();
        let other = |path: &&story::Path| path[..3] != here[..];
        let at = paths.iter().position(|path| path[..3] == here[..]).unwrap_or(0);
        let next = if back { paths[..at].iter().rev().find(other).and_then(|path| paths.iter().find(|own| own[..3] == path[..3])) } else { paths[at..].iter().find(other) };
        let Some(path) = next.cloned() else { return false };
        let end = story::para(&item.story, &path).map_or(0, |para| para.letters.len());
        self.pen = Pen { tail: Place { path: path.clone(), at: 0 }, head: Place { path, at: end }, next: None };
        self.said = self.describe();
        true
    }

    /// Adds something in front of all else.
    fn add(&mut self, shape: Element) {
        if let Some(tree) = self.root().at_mut("p:cSld/p:spTree") {
            let at = tree.kids.iter().position(|kid| matches!(kid, Node::Element(kid) if kid.name == "p:extLst")).unwrap_or(tree.kids.len());
            tree.kids.insert(at, Node::Element(shape));
        }
        self.items = self.deck.items(self.at);
        self.chosen = self.items.len().checked_sub(1);
        self.typing = false;
    }

    fn id(&self) -> String {
        self.deck.slides[self.at].root.at("p:cSld/p:spTree").map_or_else(|| "2".into(), next_id)
    }

    /// Room for something new: under the words, or else on the right of them.
    fn room(&self) -> Area {
        let (w, h) = self.deck.size;
        let bottom = self.items.iter().filter(|item| !item.is_empty() && !matches!(item.place.as_deref(), Some("dt" | "ftr" | "sldNum"))).map(|item| if matches!(item.kind, Kind::Words) { item.laid.lines.last().map_or(item.area[1], |line| line.y + line.row().height) } else { item.area[1] + item.area[3] }).fold(0.0, f64::max);
        let top = bottom.max(h * 0.05) + h * 0.03;
        if h * 0.95 - top > h * 0.25 { [w * 0.06, top, w * 0.88, h * 0.95 - top] } else { [w * 0.55, h * 0.35, w * 0.4, h * 0.58] }
    }

    fn new_box(&mut self) {
        let [x, y, w, _] = self.room();
        let mut shape = Element::new("p:sp").holding([
            Element::new("p:nvSpPr").holding([Element::with("p:cNvPr", &[("id", &self.id()), ("name", "Words")]), Element::with("p:cNvSpPr", &[("txBox", "1")]), Element::new("p:nvPr")]),
            Element::new("p:spPr").holding([Element::with("a:prstGeom", &[("prst", "rect")]).holding([Element::new("a:avLst")]), Element::new("a:noFill")]),
            Element::new("p:txBody").holding([
                Element::with("a:bodyPr", &[("wrap", "square")]).holding([Element::new("a:spAutoFit")]),
                Element::new("a:lstStyle"),
                Element::new("a:p").holding([Element::with("a:endParaRPr", &[("lang", "en-GB"), ("sz", "2800")])]),
            ]),
        ]);
        set_area(&mut shape, [x, y, w, 42.0]);
        self.add(shape);
        if let Some(index) = self.chosen {
            self.write_in(index, true);
        }
        self.said = "A new box for words. Type in it.".into();
    }

    fn table(&mut self, across: usize, down: usize) {
        let [x, y, w, h] = self.room();
        let row = 40.0_f64.min(h / down as f64).max(20.0);
        let cell = || {
            Element::new("a:tc").holding([
                Element::new("a:txBody").holding([Element::new("a:bodyPr"), Element::new("a:lstStyle"), Element::new("a:p").holding([Element::with("a:endParaRPr", &[("lang", "en-GB"), ("sz", "2000")])])]),
                Element::new("a:tcPr"),
            ])
        };
        let grid = Element::new("a:tblGrid").holding((0..across).map(|_| Element::with("a:gridCol", &[("w", &emu(w / across as f64))])));
        let rows = (0..down).map(|_| Element::with("a:tr", &[("h", &emu(row))]).holding((0..across).map(|_| cell())));
        let about = Element::with("a:tblPr", &[("firstRow", "1"), ("bandRow", "1")]).holding([Element::new("a:tableStyleId").saying("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}")]);
        let table = Element::new("a:tbl").holding([about, grid].into_iter().chain(rows));
        let mut frame = Element::new("p:graphicFrame").holding([
            Element::new("p:nvGraphicFramePr").holding([Element::with("p:cNvPr", &[("id", &self.id()), ("name", "Table")]), Element::new("p:cNvGraphicFramePr").holding([Element::with("a:graphicFrameLocks", &[("noGrp", "1")])]), Element::new("p:nvPr")]),
            Element::new("p:xfrm"),
            Element::new("a:graphic").holding([Element::with("a:graphicData", &[("uri", "http://schemas.openxmlformats.org/drawingml/2006/table")]).holding([table])]),
        ]);
        set_area(&mut frame, [x, y, w, row * down as f64]);
        self.fill_empty_place();
        self.add(frame);
        if let Some(index) = self.chosen {
            self.write_in(index, false);
        }
    }

    /// Takes away the empty place that a picture or a table has come for.
    fn fill_empty_place(&mut self) -> Option<Area> {
        let is_free = |item: &Item| item.is_empty() && matches!(item.place.as_deref(), Some("obj" | "body" | "pic" | "tbl"));
        let index = self.chosen.filter(|index| is_free(&self.items[*index])).or_else(|| self.items.iter().position(is_free))?;
        let area = self.items[index].area;
        self.remove(index);
        Some(area)
    }

    fn remove(&mut self, index: usize) {
        let path = self.items[index].path.clone();
        if let Some((last, parent)) = path.split_last()
            && let Some(parent) = at_path_mut(self.root(), parent)
        {
            parent.kids.remove(*last);
        }
        self.items = self.deck.items(self.at);
        self.chosen = None;
        self.typing = false;
    }

    fn change_table(&mut self, act: &Act) {
        let Some((row, cell, rows, columns)) = self.in_table() else {
            self.said = "Go to a table first.".into();
            return;
        };
        let Some(item) = self.item() else { return };
        let path = item.path.clone();
        let is_joined = at_path(&self.deck.slides[self.at].root, &path).is_none_or(|shape| {
            let mut joined = false;
            shape.each(&mut |element| joined |= element.name == "a:tc" && ["gridSpan", "rowSpan", "hMerge", "vMerge"].iter().any(|name| element.attr(name).is_some()));
            joined
        });
        if is_joined && !matches!(act, Act::TakeTable) {
            self.said = "Some boxes of this table are joined together, so I can't do that.".into();
            return;
        }
        if matches!(act, Act::TakeTable) || matches!(act, Act::TakeRow) && rows == 1 || matches!(act, Act::TakeColumn) && columns == 1 {
            self.keep(false);
            if let Some(index) = self.chosen {
                self.remove(index);
            }
            self.said = "The table is taken out".into();
            return;
        }
        self.keep(false);
        let (row, cell) = (row - 1, cell - 1);
        let mut to = (row, cell);
        if let Some(table) = at_path_mut(self.root(), &path).and_then(|shape| shape.at_mut("a:graphic/a:graphicData/a:tbl")) {
            let places: Vec<usize> = table.kids.iter().enumerate().filter(|(_, kid)| matches!(kid, Node::Element(kid) if kid.name == "a:tr")).map(|(at, _)| at).collect();
            let place = places.get(row).copied().unwrap_or(0);
            let cells = |row: &Element| row.kids.iter().enumerate().filter(|(_, kid)| matches!(kid, Node::Element(kid) if kid.name == "a:tc")).map(|(at, _)| at).collect::<Vec<_>>();
            match act {
                Act::RowAbove | Act::RowBelow => {
                    let below = matches!(act, Act::RowBelow);
                    if let Some(Node::Element(own)) = table.kids.get(place) {
                        let mut new = own.clone();
                        new.remove("a:extLst");
                        for own in new.elements_mut().filter(|own| own.name == "a:tc") {
                            *own = emptied(std::mem::take(own));
                        }
                        table.kids.insert(place + usize::from(below), Node::Element(new));
                    }
                    to.0 += usize::from(below);
                }
                Act::TakeRow => {
                    table.kids.remove(place);
                    to.0 = row.min(rows - 2);
                }
                _ => {
                    let after = matches!(act, Act::ColumnAfter);
                    let takes = matches!(act, Act::TakeColumn);
                    if let Some(grid) = table.child_mut("a:tblGrid") {
                        let whole: f64 = grid.elements().filter_map(|column| column.number("w")).sum();
                        if takes {
                            grid.kids.remove(cell);
                        } else if let Some(Node::Element(own)) = grid.kids.get(cell) {
                            let mut new = own.clone();
                            new.remove("a:extLst");
                            grid.kids.insert(cell + usize::from(after), Node::Element(new));
                        }
                        // The table stays as wide as it was.
                        let now: f64 = grid.elements().filter_map(|column| column.number("w")).sum();
                        for column in grid.elements_mut() {
                            let wide = column.number("w").unwrap_or(0.0) * whole / now.max(1.0);
                            column.set("w", (wide.round() as i64).to_string());
                        }
                    }
                    for row in table.elements_mut().filter(|row| row.name == "a:tr") {
                        let Some(at) = cells(row).get(cell).copied() else { continue };
                        if takes {
                            row.kids.remove(at);
                        } else if let Some(Node::Element(own)) = row.kids.get(at) {
                            let new = emptied(own.clone());
                            row.kids.insert(at + usize::from(after), Node::Element(new));
                        }
                    }
                    to.1 = if takes { cell.min(columns - 2) } else { cell + usize::from(after) };
                }
            }
        }
        self.pen = Pen::at(Place { path: vec![0, to.0, to.1, 0], at: 0 });
        self.again();
        let done = match act {
            Act::RowAbove | Act::RowBelow => "A new row. ",
            Act::ColumnBefore | Act::ColumnAfter => "A new column. ",
            Act::TakeRow => "The row is taken out. ",
            _ => "The column is taken out. ",
        };
        self.said = format!("{done}{}", self.describe());
    }

    fn slide_act(&mut self, act: &Act) {
        self.keep(false);
        let count = self.deck.slides.len();
        let done = match act {
            Act::NewSlide | Act::NewPage => {
                let Some(at) = self.deck.add(self.at + 1, "obj") else { return };
                self.show(at);
                "A new slide. "
            }
            Act::CopySlide => {
                self.deck.copy(self.at);
                self.show(self.at + 1);
                "This is the copy. "
            }
            Act::TakeSlide => {
                if count == 1 {
                    let _ = self.deck.add(1, "title");
                }
                self.deck.slides.remove(self.at);
                self.show(self.at);
                "The slide is taken out. "
            }
            Act::MoveSlide(by) => {
                let to = (self.at as i64 + i64::from(*by)).clamp(0, count as i64 - 1) as usize;
                if to == self.at {
                    self.before.pop();
                    self.said = if *by < 0 { "This is already the first slide.".into() } else { "This is already the last slide.".into() };
                    return;
                }
                let slide = self.deck.slides.remove(self.at);
                self.deck.slides.insert(to, slide);
                self.show(to);
                "The slide is moved. "
            }
            _ => "",
        };
        self.said = format!("{done}{}", self.said);
    }

    fn set_layout(&mut self, layout: Layout) {
        let kind = match layout {
            Layout::Opening => "title",
            Layout::Words => "obj",
            Layout::TwoLists => "twoObj",
            Layout::Title => "titleOnly",
            Layout::Nothing => "blank",
        };
        let like = self.deck.slides[self.at].layout.clone();
        let Some(part) = self.deck.layout_like(Some(&like), kind) else {
            self.said = "These slides do not have that one.".into();
            return;
        };
        self.keep(false);
        self.deck.set_layout(self.at, part);
        self.items = self.deck.items(self.at);
        // A picture takes one of the empty places, and does not lie on top of them.
        let covers = |a: Area, b: Area| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
        while let Some(picture) = self.items.iter().position(|item| matches!(item.kind, Kind::Picture(..)) && item.place.is_none() && item.path.len() == 3 && self.items.iter().any(|place| place.is_empty() && place.place.is_some() && covers(item.area, place.area))) {
            let is_free = |item: &Item| item.is_empty() && matches!(item.place.as_deref(), Some("obj" | "body" | "pic"));
            let Some(place) = self.items.iter().rposition(is_free) else { break };
            let ([_, _, wide, tall], [x, y, w, h]) = (self.items[picture].area, self.items[place].area);
            let by = (w / wide.max(1.0)).min(h / tall.max(1.0));
            self.place(picture, [x + (w - wide * by) / 2.0, y + (h - tall * by) / 2.0, wide * by, tall * by]);
            self.remove(place);
        }
        self.show(self.at);
        self.said = format!("Set out in a new way. {}", self.said);
    }

    fn paper(&mut self, colour: Colour) {
        let paper = Element::new("p:bg").holding([Element::new("p:bgPr").holding([Element::new("a:solidFill").holding([Element::with("a:srgbClr", &[("val", &colour_name(colour))])]), Element::new("a:effectLst")])]);
        if let Some(sheet) = self.root().child_mut("p:cSld") {
            sheet.put(paper, &["p:bg", "p:spTree"]);
        }
        self.again();
        self.said = "The colour behind this slide is changed".into();
    }

    fn resize(&mut self, by: f64) {
        let Some(index) = self.chosen.filter(|index| self.is_loose(*index)) else {
            self.said = "First choose what to change.".into();
            return;
        };
        self.keep(false);
        let [x, y, w, h] = self.items[index].area;
        let by = by.clamp(0.1, 10.0).min(self.deck.size.0 * 1.5 / w.max(1.0)).max(15.0 / w.max(h).max(1.0));
        self.place(index, [x - w * (by - 1.0) / 2.0, y - h * (by - 1.0) / 2.0, w * by, h * by]);
        self.said = format!("{} is {}", self.items[index].says(), if by > 1.0 { "larger" } else { "smaller" });
    }

    fn nudge(&mut self, to: Move, larger: bool) {
        let Some(index) = self.chosen else { return };
        let (across, down, word) = match to {
            Move::Left | Move::WordLeft => (-1.0, 0.0, "left"),
            Move::Right | Move::WordRight => (1.0, 0.0, "right"),
            Move::Up | Move::ParaUp => (0.0, -1.0, "up"),
            Move::Down | Move::ParaDown => (0.0, 1.0, "down"),
            _ => return,
        };
        if !self.is_loose(index) {
            self.said = "This is part of a group, so it can't be moved alone.".into();
            return;
        }
        self.keep(true);
        let step = if matches!(to, Move::WordLeft | Move::WordRight | Move::ParaUp | Move::ParaDown) { 1.0 } else { STEP };
        let [x, y, w, h] = self.items[index].area;
        if larger {
            // A picture keeps its shape.
            let same = matches!(self.items[index].kind, Kind::Picture(..));
            let grown = if same { if across == 0.0 { [w * (1.0 + down * step / h.max(1.0)), h + down * step] } else { [w + across * step, h * (1.0 + across * step / w.max(1.0))] } } else { [w + across * step, h + down * step] };
            if grown[0] >= 10.0 && grown[1] >= 10.0 || h < 10.0 && grown[0] >= 10.0 {
                self.place(index, [x, y, grown[0], grown[1]]);
            }
            self.said = if across + down > 0.0 { "Larger".into() } else { "Smaller".into() };
            return;
        }
        let (most_x, most_y) = self.deck.size;
        let new = [(x + across * step).clamp(10.0 - w, most_x - 10.0), (y + down * step).clamp(10.0 - h, most_y - 10.0)];
        self.place(index, [new[0], new[1], w, h]);
        let edge = if new[0] < 0.0 || new[1] < 0.0 || new[0] + w > most_x + 0.5 || new[1] + h > most_y + 0.5 { ". Part of it is off the slide" } else { "" };
        self.said = format!("Moved {word}{edge}");
    }

    /// What is at a place, the front one first.
    fn thing_at(&self, x: f64, y: f64) -> Option<usize> {
        self.items.iter().rposition(|item| {
            let [left, top, w, h] = item.area;
            let (middle_x, middle_y) = (left + w / 2.0, top + h / 2.0);
            let (sin, cos) = (-item.turn).to_radians().sin_cos();
            let (dx, dy) = (x - middle_x, y - middle_y);
            let (x, y) = (middle_x + dx * cos - dy * sin, middle_y + dx * sin + dy * cos);
            let extra = if w < 8.0 || h < 8.0 { 6.0 } else { 0.0 };
            (left - extra..=left + w + extra).contains(&x) && (top - extra..=top + h + extra).contains(&y)
        })
    }

    fn found(&self) -> String {
        let line = self.item().and_then(|item| story::para(&item.story, &self.pen.head.path)).map(Para::text).unwrap_or_default();
        format!("On slide {}: {line}", self.at + 1)
    }

    fn corner(&self, x: f64, y: f64) -> Option<(bool, bool)> {
        let [left, top, w, h] = self.item().filter(|_| !self.typing)?.area;
        let near = |a: f64, b: f64| (a - b).abs() < NEAR;
        [(true, true), (true, false), (false, true), (false, false)].into_iter().find(|(right, low)| near(x, left + if *right { w } else { 0.0 }) && near(y, top + if *low { h } else { 0.0 }))
    }

    fn draw(&self, canvas: &mut dyn Canvas) {
        self.deck.draw(canvas, self.at, &self.items, self.chosen.filter(|_| self.typing), true);
        // A frame round what is being typed in.
        if let Some([x, y, w, h]) = self.item().filter(|_| self.typing).map(|item| item.area) {
            for (from, to) in [((x, y), (x + w, y)), ((x, y + h), (x + w, y + h)), ((x, y), (x, y + h)), ((x + w, y), (x + w, y + h))] {
                canvas.line(from, to, 1.5, [11, 87, 208], None);
            }
        }
    }
}

impl Editor for Slides {
    fn size(&self) -> (f64, f64) {
        self.deck.size
    }

    fn pages(&self) -> Vec<Area> {
        vec![[0.0, 0.0, self.deck.size.0, self.deck.size.1]]
    }

    fn paint(&self, screen: &mut Screen, _: Area) {
        self.draw(screen);
    }

    fn press(&mut self, x: f64, y: f64, count: i32, shift: bool) {
        self.going_on = false;
        self.across = None;
        self.said.clear();
        self.drag = None;
        let start = |slides: &Self, index: usize, corner| slides.is_loose(index).then(|| Drag { from: (x, y), area: slides.items[index].area, corner, moved: false });
        if count == 1 && let (Some(corner), Some(index)) = (self.corner(x, y), self.chosen) {
            self.drag = start(self, index, Some(corner));
            return;
        }
        let Some(index) = self.thing_at(x, y) else {
            self.chosen = None;
            self.typing = false;
            return;
        };
        let item = &self.items[index];
        let [left, top, w, h] = item.area;
        // The frame round words moves them, and what is inside is for typing.
        let on_edge = self.chosen == Some(index) && count == 1 && (x - left).min(left + w - x).min(y - top).min(top + h - y) < 5.0;
        let own_shape = item.is_words() && !on_edge;
        if own_shape {
            if let Some(place) = item.laid.place_at(&item.shown, x, y) {
                if self.chosen != Some(index) || !self.typing {
                    self.pen = Pen::at(place.clone());
                }
                self.chosen = Some(index);
                self.typing = true;
                self.pen.press(&self.items[index].story, place, count, shift);
            }
            return;
        }
        self.chosen = Some(index);
        self.typing = false;
        self.drag = start(self, index, None);
        self.said = self.describe();
    }

    fn drag(&mut self, x: f64, y: f64) {
        let Some(index) = self.chosen else { return };
        if self.typing {
            let item = &self.items[index];
            if let Some(place) = item.laid.place_at(&item.shown, x, y) {
                self.pen.go(place, true);
            }
            return;
        }
        let Some(mut drag) = self.drag else { return };
        let (dx, dy) = (x - drag.from.0, y - drag.from.1);
        // A hand that shakes a little moves nothing.
        if !drag.moved && dx.abs() + dy.abs() < 5.0 {
            return;
        }
        if !drag.moved {
            self.keep(false);
            drag.moved = true;
            self.drag = Some(drag);
        }
        let [left, top, w, h] = drag.area;
        let area = match drag.corner {
            None => [(left + dx).clamp(20.0 - w, self.deck.size.0 - 20.0), (top + dy).clamp(20.0 - h, self.deck.size.1 - 20.0), w, h],
            Some((right, low)) => {
                let mut wide = (w + if right { dx } else { -dx }).max(15.0);
                let mut tall = (h + if low { dy } else { -dy }).max(15.0);
                if matches!(self.items[index].kind, Kind::Picture(..)) {
                    let by = (wide / w.max(1.0)).max(tall / h.max(1.0));
                    (wide, tall) = (w * by, h * by);
                }
                [if right { left } else { left + w - wide }, if low { top } else { top + h - tall }, wide, tall]
            }
        };
        self.place(index, area);
    }

    fn release(&mut self, _: f64, _: f64) -> bool {
        self.drag.take().is_some_and(|drag| drag.moved)
    }

    fn link_at(&self, x: f64, y: f64) -> Option<String> {
        let item = self.item().filter(|_| self.typing)?;
        let place = item.laid.place_at(&item.shown, x, y)?;
        let id = story::para(&item.story, &place.path)?.letters.get(place.at)?.style.raw.child("a:hlinkClick")?.attr("r:id")?.to_owned();
        self.deck.link(self.at, &id)
    }

    fn go(&mut self, to: Move, marking: bool) {
        self.said.clear();
        match to {
            Move::PageUp if self.at == 0 => self.said = "This is the first slide.".into(),
            Move::PageDown if self.at + 1 == self.deck.slides.len() => self.said = "This is the last slide.".into(),
            Move::PageUp => self.show(self.at - 1),
            Move::PageDown => self.show(self.at + 1),
            to if self.typing => {
                self.going_on = false;
                if let Some(item) = self.chosen.map(|index| &self.items[index]) {
                    item.laid.step(&item.story, &mut self.pen, &mut self.across, to, marking);
                }
            }
            to if self.chosen.is_some() => self.nudge(to, marking),
            _ => self.next(matches!(to, Move::Left | Move::Up)),
        }
    }

    fn type_in(&mut self, text: &str) {
        self.keep(true);
        self.ready();
        self.said.clear();
        self.write(|pen, item| pen.type_in(&mut item.story, text));
        // One step back takes away about a word.
        if text.ends_with(' ') {
            self.going_on = false;
        }
    }

    fn paste(&mut self, text: &str) {
        self.keep(false);
        self.ready();
        self.said.clear();
        self.write(|pen, item| pen.paste(&mut item.story, text.trim_end_matches(['\n', '\r'])));
    }

    fn picture(&mut self, bytes: &[u8]) -> bool {
        let Some(picture) = Picture::read(bytes) else { return false };
        self.keep(false);
        let [x, y, w, h] = self.fill_empty_place().unwrap_or_else(|| self.room());
        let (wide, tall) = (f64::from(picture.size().0), f64::from(picture.size().1));
        let by = (w / wide).min(h / tall).min(1.5);
        let (wide, tall) = (wide * by, tall * by);
        let part = self.deck.slides[self.at].part.clone();
        let link = self.deck.pack.picture(&part, bytes);
        let mut shape = Element::new("p:pic").holding([
            Element::new("p:nvPicPr").holding([Element::with("p:cNvPr", &[("id", &self.id()), ("name", "Picture")]), Element::new("p:cNvPicPr").holding([Element::with("a:picLocks", &[("noChangeAspect", "1")])]), Element::new("p:nvPr")]),
            Element::new("p:blipFill").holding([Element::with("a:blip", &[("r:embed", &link)]), Element::new("a:stretch").holding([Element::new("a:fillRect")])]),
            Element::new("p:spPr").holding([Element::with("a:prstGeom", &[("prst", "rect")]).holding([Element::new("a:avLst")])]),
        ]);
        set_area(&mut shape, [x + (w - wide) / 2.0, y + (h - tall) / 2.0, wide, tall]);
        self.add(shape);
        self.said = "The picture is on the slide. The arrow keys move it.".into();
        true
    }

    fn enter(&mut self, line: bool) {
        if !self.typing {
            // Enter on a box is how to start writing in it.
            if let Some(index) = self.chosen.filter(|index| self.items[*index].is_words()) {
                self.write_in(index, true);
            }
            self.said = self.describe();
            return;
        }
        self.keep(false);
        let ends_list = !line && self.pen.marked().is_none() && self.item().and_then(|item| story::para(&item.story, &self.pen.head.path)).is_some_and(|para| para.is_empty() && para.shape.list.is_some() && self.pen.head.path.last() != Some(&0));
        if ends_list {
            return self.each(|para| bullets(&mut para.raw, List::None));
        }
        self.write(|pen, item| if line { pen.type_in(&mut item.story, "\n") } else { pen.split(&mut item.story) });
    }

    fn erase(&mut self, before: bool, word: bool) {
        if !self.typing {
            let Some(index) = self.chosen else { return };
            self.keep(false);
            let what = self.items[index].says();
            if self.items[index].place.is_some() && !self.items[index].is_empty() && self.items[index].is_words() {
                self.write(|pen, item| {
                    *pen = Pen { tail: story::first(&item.story), head: story::last(&item.story), next: None };
                    pen.erase(&mut item.story, true);
                });
            } else {
                self.remove(index);
            }
            self.said = format!("{what} taken out");
            return;
        }
        self.keep(!word);
        let starts_list = before && self.pen.marked().is_none() && self.pen.head.at == 0 && self.item().and_then(|item| story::para(&item.story, &self.pen.head.path)).is_some_and(|para| para.shape.list.is_some());
        if starts_list {
            return self.each(|para| bullets(&mut para.raw, List::None));
        }
        self.write(|pen, item| {
            if word && pen.marked().is_none() {
                let to = if before { story::word_left(&item.story, &pen.head) } else { story::word_right(&item.story, &pen.head) };
                if let Some(to) = to {
                    pen.head = to;
                }
            }
            pen.erase(&mut item.story, before);
        });
    }

    fn tab(&mut self, back: bool) -> bool {
        if !self.next_cell(back) {
            self.next(back);
        }
        false
    }

    fn escape(&mut self) {
        self.said = match self.item() {
            Some(item) if self.typing => format!("{} chosen. The arrow keys move it, and Enter writes in it.", item.says()),
            _ => self.describe(),
        };
        self.typing = false;
        self.going_on = false;
    }

    fn copied(&self) -> String {
        match self.item() {
            Some(item) if self.typing => self.pen.copied(&item.story),
            Some(item) => story::words(&item.story).trim_end().into(),
            None => String::new(),
        }
    }

    fn act(&mut self, act: &Act) {
        self.said.clear();
        match act {
            Act::Undo => {
                if let Some(old) = self.before.pop() {
                    self.after.push(self.kept());
                    self.go_back_to(old);
                }
            }
            Act::Redo => {
                if let Some(new) = self.after.pop() {
                    self.before.push(self.kept());
                    self.go_back_to(new);
                }
            }
            Act::MarkAll => {
                self.ready();
                if let Some(item) = self.item() {
                    self.pen = Pen { tail: story::first(&item.story), head: story::last(&item.story), next: None };
                }
            }
            Act::RowAbove | Act::RowBelow | Act::ColumnBefore | Act::ColumnAfter | Act::TakeRow | Act::TakeColumn | Act::TakeTable => self.change_table(act),
            Act::PictureSize(by) => self.resize(*by),
            Act::NewSlide | Act::NewPage | Act::CopySlide | Act::TakeSlide | Act::MoveSlide(_) => self.slide_act(act),
            Act::Layout(layout) => self.set_layout(*layout),
            Act::Next(back) => self.next(!back),
            Act::NewBox => {
                self.keep(false);
                self.new_box();
            }
            Act::Table { across, down } => {
                self.keep(false);
                self.table((*across).clamp(1, 12), (*down).clamp(1, 30));
            }
            Act::Behind(colour) => {
                self.keep(false);
                self.paper(*colour);
            }
            act => {
                if self.item().is_none_or(|item| !item.is_words()) {
                    self.said = "First go to some words.".into();
                    return;
                }
                let look = self.item().map(|item| self.pen.look(&item.story)).unwrap_or_default();
                let change = match act {
                    Act::Bold => Change::Bold(!look.bold),
                    Act::Italic => Change::Italic(!look.italic),
                    Act::Underline => Change::Underline(!look.underline),
                    Act::Size(size) => Change::Size(*size),
                    Act::Font(name) => Change::Font(name.clone()),
                    Act::Colour(colour) => Change::Colour(*colour),
                    act => {
                        self.keep(false);
                        return match act {
                            Act::Side(side) => {
                                let name = match side {
                                    Side::Left => "l",
                                    Side::Middle => "ctr",
                                    Side::Right => "r",
                                };
                                self.each(|para| para.raw.set("algn", name));
                            }
                            Act::List(list) => self.each(|para| bullets(&mut para.raw, *list)),
                            Act::Apart(times) => {
                                let part = ((times * 100_000.0).round() as i64).to_string();
                                self.each(|para| para.raw.put(Element::new("a:lnSpc").holding([Element::with("a:spcPct", &[("val", &part)])]), &PARA));
                            }
                            Act::Writing(writing) => {
                                let size = match writing {
                                    Writing::Title => 44.0,
                                    Writing::Heading => 36.0,
                                    Writing::Ordinary => 28.0,
                                };
                                self.change(&Change::Size(size));
                                self.change(&Change::Bold(*writing != Writing::Ordinary));
                            }
                            _ => {
                                self.before.pop();
                            }
                        };
                    }
                };
                self.keep(false);
                self.change(&change);
            }
        }
    }

    fn show_part(&mut self, part: usize) {
        self.show(part);
    }

    fn find(&mut self, words: &str) -> bool {
        let count = self.deck.slides.len();
        let here = self.chosen.filter(|_| self.typing);
        // From here to the end of this box, then all the others, and this box again.
        if let Some(index) = here {
            let mut pen = self.pen.clone();
            let from = pen.marked().map_or_else(|| pen.head.clone(), |(from, _)| from);
            if pen.find(&self.items[index].story, words, false) && (pen.tail > from || pen.tail == from && self.pen.marked().is_none()) {
                self.pen = pen;
                self.said = self.found();
                return true;
            }
        }
        for step in 0..=count {
            let at = (self.at + step) % count;
            let items = self.deck.items(at);
            for (index, item) in items.iter().enumerate() {
                if step == 0 && here.is_some_and(|here| index <= here) || step == count && here.is_none_or(|here| index > here) || !item.is_words() {
                    continue;
                }
                let mut pen = Pen::at(story::first(&item.story));
                if pen.find(&item.story, words, false) {
                    self.at = at;
                    self.items = items;
                    self.write_in(index, false);
                    self.pen = pen;
                    self.going_on = false;
                    self.said = self.found();
                    return true;
                }
            }
        }
        false
    }

    fn put_right(&mut self, wrong: &str, right: &str) {
        self.keep(false);
        let (at, chosen, typing) = (self.at, self.chosen, self.typing);
        let stay = self.pen.clone();
        let mut own = None;
        for slide in 0..self.deck.slides.len() {
            self.at = slide;
            self.items = self.deck.items(slide);
            for index in 0..self.items.len() {
                if !self.items[index].is_words() {
                    continue;
                }
                let is_here = (slide, Some(index)) == (at, chosen);
                let mut pen = if is_here { stay.clone() } else { Pen::at(story::first(&self.items[index].story)) };
                if pen.put_right(&mut self.items[index].story, wrong, right) {
                    self.chosen = Some(index);
                    self.put_words(index);
                    if is_here {
                        own = Some(pen);
                    }
                }
            }
        }
        (self.at, self.chosen, self.typing, self.pen) = (at, chosen, typing, own.unwrap_or(stay));
        self.again();
    }

    fn told(&self) -> Told {
        let item = self.item();
        let writing = item.filter(|_| self.typing);
        let marked = writing.map(|item| item.laid.marked(&item.shown, &self.pen)).unwrap_or_default();
        let para = item.and_then(|item| story::para(&item.story, &self.pen.head.path));
        let look = item.map(|item| self.pen.look(&item.story)).unwrap_or_default();
        let shape = para.map(|para| para.shape.clone()).unwrap_or_default();
        let title = item.is_some_and(|item| item.says() == "Title");
        Told {
            cursor: writing.and_then(|item| item.laid.cursor_area(&self.pen.head)),
            marked,
            object: item.filter(|_| !self.typing).map(|item| item.area),
            line: para.filter(|_| self.typing).map(Para::text).unwrap_or_default().replace(THING, " "),
            at: self.pen.head.at,
            parts: (0..self.deck.slides.len()).map(|at| self.deck.title(at)).collect(),
            part: self.at,
            page: (self.at + 1, self.deck.slides.len()),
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
                list: match (&shape.list, shape.numbered) {
                    (None, _) => List::None,
                    (Some(_), true) => List::Numbers,
                    _ => List::Dots,
                },
                label: shape.label.map(|(text, _)| text.to_string()).unwrap_or_default(),
                writing: if title { Writing::Title } else { Writing::Ordinary },
                heading: 0,
                table: self.in_table(),
                undo: !self.before.is_empty(),
                redo: !self.after.is_empty(),
            },
            spoken: self.said.clone(),
            ..Told::default()
        }
    }

    fn whereabouts(&self) -> String {
        format!("Slide {} of {}. {}", self.at + 1, self.deck.slides.len(), self.describe())
    }

    fn marked_words(&self) -> String {
        if self.typing { self.copied() } else { String::new() }
    }

    fn words(&self) -> String {
        let mut all = String::new();
        for at in 0..self.deck.slides.len() {
            all.push_str(&format!("Slide {}\n", at + 1));
            for item in self.deck.items(at) {
                let words = story::words(&item.story);
                if !words.trim().is_empty() {
                    all.push_str(&words);
                }
            }
        }
        all
    }

    fn bytes(&mut self) -> Option<Vec<u8>> {
        self.deck.bytes()
    }

    fn print(&self) -> Option<Vec<u8>> {
        let mut document = krilla::Document::new();
        for at in 0..self.deck.slides.len() {
            let mut page = document.start_page_with(krilla::page::PageSettings::from_wh(self.deck.size.0 as f32, self.deck.size.1 as f32)?);
            let mut surface = page.surface();
            self.deck.draw(&mut Paper::new(&mut surface), at, &self.deck.items(at), None, false);
            surface.finish();
            page.finish();
        }
        document.finish().ok()
    }
}
