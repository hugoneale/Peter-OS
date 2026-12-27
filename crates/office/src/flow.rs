//! Setting a story out: on pages, in a box of a table, or in a box on a slide.

use crate::{
    canvas::{Area, Canvas, Colour, WHITE},
    story::{Block, Para, Path, Story, Table},
    text::{self, Align, Edge, PAGE, Row, Shape},
    words::{Beside, From, Inside, Where, Wrap},
};
use std::{collections::HashMap, rc::Rc};

/// One line, and where its own left side and top are.
#[derive(Clone)]
pub struct Line {
    pub path: Rc<Path>,
    /// Which line of its paragraph it is, and all of them.
    pub index: usize,
    pub rows: Rc<Vec<Row>>,
    pub x: f64,
    pub y: f64,
    pub page: usize,
}

impl Line {
    pub fn row(&self) -> &Row {
        &self.rows[self.index]
    }
}

#[derive(Clone)]
pub enum Mark {
    Fill(Area, Colour),
    Line((f64, f64), (f64, f64), Edge),
    Beside(Rc<Beside>, (f64, f64)),
}

#[derive(Clone, Default)]
pub struct Laid {
    pub lines: Vec<Line>,
    /// Drawn before the words, and after them.
    pub under: Vec<(usize, Mark)>,
    pub over: Vec<(usize, Mark)>,
    pub height: f64,
}

impl Laid {
    pub fn at(self, x: f64, y: f64, page: usize) -> Self {
        self.moved(x, y, page)
    }

    fn moved(mut self, x: f64, y: f64, page: usize) -> Self {
        for line in &mut self.lines {
            (line.x, line.y, line.page) = (line.x + x, line.y + y, page);
        }
        for (own, mark) in self.under.iter_mut().chain(&mut self.over) {
            *own = page;
            match mark {
                Mark::Fill(area, _) => (area[0], area[1]) = (area[0] + x, area[1] + y),
                Mark::Line(from, to, _) => (*from, *to) = ((from.0 + x, from.1 + y), (to.0 + x, to.1 + y)),
                Mark::Beside(_, at) => *at = (at.0 + x, at.1 + y),
            }
        }
        self
    }

    fn add(&mut self, other: Self) {
        self.lines.extend(other.lines);
        self.under.extend(other.under);
        self.over.extend(other.over);
    }
}

/// Lines that have been worked out before, by paragraph and width.
#[derive(Default)]
pub struct Known {
    rows: HashMap<(usize, u64), (Rc<Block>, Rc<Vec<Row>>, bool)>,
}

impl Known {
    /// Forgets what was not used since the last time.
    pub fn tidy(&mut self) {
        self.rows.retain(|_, (.., used)| std::mem::take(used));
    }

    fn rows(&mut self, block: &Rc<Block>, para: &Para, wide: f64) -> Rc<Vec<Row>> {
        let key = (Rc::as_ptr(block) as usize, wide.to_bits());
        if let Some((_, rows, used)) = self.rows.get_mut(&key) {
            *used = true;
            return rows.clone();
        }
        let rows = Rc::new(text::rows(&para.letters, &para.end.look, &para.shape, &mut |_, _| (0.0, wide)));
        self.rows.insert(key, (block.clone(), rows.clone(), true));
        rows
    }
}

/// A place that words can go: a page, or a column of one.
#[derive(Clone, Copy)]
pub struct Room {
    pub left: f64,
    pub top: f64,
    pub wide: f64,
    pub bottom: f64,
    pub page: usize,
    /// All of the page, and its edges: left, top, right and bottom.
    pub sheet: Area,
    pub margins: [f64; 4],
}

/// Gives one place after another.
pub trait Rooms {
    fn next(&mut self) -> Room;
    /// The story has come to the end of a section.
    fn section(&mut self, para: &Para) -> bool;
}

/// One place with no end.
pub struct Box {
    pub left: f64,
    pub wide: f64,
}

impl Rooms for Box {
    fn next(&mut self) -> Room {
        Room { left: self.left, top: 0.0, wide: self.wide, bottom: f64::MAX, page: 0, sheet: [0.0, 0.0, self.wide, 1e6], margins: [0.0; 4] }
    }

    fn section(&mut self, _: &Para) -> bool {
        false
    }
}

/// Something beside the words that they go around.
struct Hole {
    area: Area,
    page: usize,
}

struct Flow<'a> {
    rooms: &'a mut dyn Rooms,
    room: Room,
    y: f64,
    laid: Laid,
    holes: Vec<Hole>,
    known: &'a mut Known,
    /// Nothing is on this page yet.
    fresh: bool,
}

pub fn flow(story: &Story, before: &[usize], rooms: &mut dyn Rooms, known: &mut Known) -> Laid {
    let room = rooms.next();
    let mut flow = Flow { rooms, y: room.top, room, laid: Laid::default(), holes: Vec::new(), known, fresh: true };
    let mut last: Option<&Shape> = None;
    for (index, block) in story.iter().enumerate() {
        let mut path = before.to_vec();
        path.push(index);
        match block.as_ref() {
            Block::Para(para) => {
                let next = story[index + 1..].iter().find_map(|block| if let Block::Para(para) = block.as_ref() { Some(&para.shape) } else { None });
                flow.para(block, para, path, last, next);
                last = Some(&para.shape);
            }
            Block::Table(table) => {
                flow.table(table, &path);
                last = None;
            }
            Block::Kept(_) => {}
        }
    }
    flow.laid.height = flow.y;
    flow.laid
}

impl Flow<'_> {
    fn turn(&mut self) {
        self.room = self.rooms.next();
        self.y = self.room.top;
        self.fresh = true;
    }

    fn para(&mut self, block: &Rc<Block>, para: &Para, path: Path, last: Option<&Shape>, next: Option<&Shape>) {
        let shape = &para.shape;
        if shape.page_before && !self.fresh {
            self.new_page();
        }
        let same = shape.close && last.is_some_and(|last| last.style == shape.style);
        if !same && !(self.fresh && self.room.page > 0) {
            self.y += shape.before;
        }
        self.place_beside(para);
        let path = Rc::new(path);
        let page = self.room.page;
        let near_hole = self.holes.iter().any(|hole| hole.page == page && hole.area[1] + hole.area[3] > self.y);
        let mut rows = if near_hole {
            let (y, room, holes) = (self.y, self.room, &self.holes);
            Rc::new(text::rows(&para.letters, &para.end.look, shape, &mut |down, tall| around(holes, page, room, y + down, tall)))
        } else {
            self.known.rows(block, para, self.room.wide)
        };
        let boxed = shape.edges.iter().any(Option::is_some) || shape.behind.is_some();
        let (mut box_top, mut box_page) = (self.y, self.room);
        let mut boxes = Vec::new();
        let count = rows.len();
        for index in 0..count {
            let row = &rows[index];
            let tall = row.height;
            // A single line is never left alone at the top or the bottom, and a
            // heading stays with what it is about.
            let left = count - index;
            let needed = if index == 0 && count > 1 && count < 4 && shape.keep_next {
                rows.iter().map(|row| row.height).sum::<f64>() + 30.0
            } else if index == 0 && shape.keep_next {
                tall + 30.0
            } else if index == 0 && count == 3 {
                rows.iter().map(|row| row.height).sum()
            } else if (index == 0 && count > 2 || left == 2 && index > 0) && count > 1 {
                tall + rows[index + 1].height
            } else {
                tall
            };
            if self.y + needed > self.room.bottom + 0.5 && !self.fresh {
                if boxed && index > 0 {
                    boxes.push((box_page, box_top, self.y, index == count - left && boxes.is_empty(), false));
                }
                let wide = self.room.wide;
                self.turn();
                (box_top, box_page) = (self.y, self.room);
                if wide != self.room.wide && index == 0 {
                    rows = self.known.rows(block, para, self.room.wide);
                    return self.rest(para, &path, rows, next, shape);
                }
            }
            self.laid.lines.push(Line { path: path.clone(), index, rows: rows.clone(), x: self.room.left, y: self.y, page: self.room.page });
            self.y += tall;
            self.fresh = false;
            if row.to > row.from && para.letters[row.to - 1].c == PAGE {
                self.new_page();
                (box_top, box_page) = (self.y, self.room);
            }
        }
        if boxed {
            boxes.push((box_page, box_top, self.y, boxes.is_empty(), true));
            self.boxes(shape, &boxes);
        }
        self.end(para, shape, next);
    }

    fn rest(&mut self, para: &Para, path: &Rc<Path>, rows: Rc<Vec<Row>>, next: Option<&Shape>, shape: &Shape) {
        for index in 0..rows.len() {
            if self.y + rows[index].height > self.room.bottom + 0.5 && !self.fresh {
                self.turn();
            }
            self.laid.lines.push(Line { path: path.clone(), index, rows: rows.clone(), x: self.room.left, y: self.y, page: self.room.page });
            self.y += rows[index].height;
            self.fresh = false;
        }
        self.end(para, shape, next);
    }

    fn end(&mut self, para: &Para, shape: &Shape, next: Option<&Shape>) {
        if !(shape.close && next.is_some_and(|next| next.style == shape.style)) {
            self.y += shape.after;
        }
        if self.rooms.section(para) {
            self.turn();
        }
    }

    fn new_page(&mut self) {
        let page = self.room.page;
        while self.room.page == page {
            self.turn();
            if self.room.bottom == f64::MAX {
                break;
            }
        }
    }

    fn boxes(&mut self, shape: &Shape, boxes: &[(Room, f64, f64, bool, bool)]) {
        const PAD: f64 = 2.0;
        for (room, top, bottom, first, last) in boxes {
            let (left, right) = (room.left + shape.left.min(shape.left + shape.first) - PAD, room.left + room.wide - shape.right + PAD);
            if let Some(colour) = shape.behind {
                self.laid.under.push((room.page, Mark::Fill([left, *top, right - left, bottom - top], colour)));
            }
            let [above, below, at_left, at_right] = &shape.edges;
            let sides = [(above.as_ref().filter(|_| *first), (left, *top), (right, *top)), (below.as_ref().filter(|_| *last), (left, *bottom), (right, *bottom)), (at_left.as_ref(), (left, *top), (left, *bottom)), (at_right.as_ref(), (right, *top), (right, *bottom))];
            for (edge, from, to) in sides {
                if let Some(edge) = edge {
                    self.laid.under.push((room.page, Mark::Line(from, to, edge.clone())));
                }
            }
        }
    }

    fn place_beside(&mut self, para: &Para) {
        for beside in &para.beside {
            let (wide, tall) = beside.size;
            let Room { sheet, margins, .. } = self.room;
            let inner = [sheet[0] + margins[0], sheet[1] + margins[1], sheet[2] - margins[0] - margins[2], sheet[3] - margins[1] - margins[3]];
            let put = |said: &Where, start: f64, whole: f64, size: f64| match said.align {
                Some(Align::Middle) => start + (whole - size) / 2.0,
                Some(Align::Right) => start + whole - size,
                Some(_) => start,
                None => start + said.offset,
            };
            let x = match beside.across.from {
                From::Page => put(&beside.across, sheet[0], sheet[2], wide),
                From::Margin => put(&beside.across, inner[0], inner[2], wide),
                _ => put(&beside.across, self.room.left, self.room.wide, wide),
            };
            let y = match beside.down.from {
                From::Page => put(&beside.down, sheet[1], sheet[3], tall),
                From::Margin => put(&beside.down, inner[1], inner[3], tall),
                _ => put(&beside.down, self.y, 0.0, tall),
            };
            let mark = (self.room.page, Mark::Beside(beside.clone(), (x, y)));
            if beside.behind { self.laid.under.push(mark) } else { self.laid.over.push(mark) }
            let [above, below, left, right] = beside.room;
            match beside.wrap {
                Wrap::None => {}
                Wrap::Beside => self.holes.push(Hole { area: [x - left, y - above, wide + left + right, tall + above + below], page: self.room.page }),
                Wrap::Below => self.holes.push(Hole { area: [self.room.left - 1.0, y - above, self.room.wide + 2.0, tall + above + below], page: self.room.page }),
            }
        }
        // Words that can't go beside something at all begin under it.
        let page = self.room.page;
        while let Some(hole) = self.holes.iter().find(|hole| {
            let [x, y, w, h] = hole.area;
            hole.page == page && self.y + 6.0 > y && self.y < y + h - 0.01 && x - self.room.left < 40.0 && self.room.left + self.room.wide - x - w < 40.0
        }) {
            self.y = hole.area[1] + hole.area[3];
        }
    }

    fn table(&mut self, table: &Table, path: &[usize]) {
        let whole: f64 = table.columns.iter().sum();
        let left = match table.align {
            Align::Left | Align::Both => table.left,
            Align::Middle => (self.room.wide - whole) / 2.0,
            Align::Right => self.room.wide - whole,
        };
        let mut starts = vec![0.0];
        table.columns.iter().for_each(|wide| starts.push(starts.last().unwrap_or(&0.0) + wide));
        let at = |column: usize| starts[column.min(starts.len() - 1)];
        // Every box first, then how tall the rows have to be.
        let mut laid: Vec<Vec<(usize, usize, Laid)>> = Vec::new();
        let mut heights = Vec::new();
        for (row, own) in table.rows.iter().enumerate() {
            let mut column = own.skip;
            let mut cells = Vec::new();
            let mut tall = own.height.unwrap_or(0.0);
            for (index, cell) in own.cells.iter().enumerate() {
                let [top, bottom, inner_left, inner_right] = cell.looks.margins;
                let wide = (at(column + cell.across) - at(column) - inner_left - inner_right).max(6.0);
                let mut inner = path.to_vec();
                inner.extend([row, index]);
                let words = if cell.under { Laid::default() } else { flow(&cell.story, &inner, &mut Box { left: 0.0, wide }, self.known) };
                let deep = table.rows.get(row + 1).is_some_and(|next| under_at(next, column));
                if !own.exact && !deep {
                    tall = tall.max(words.height + top + bottom);
                }
                cells.push((column, index, words));
                column += cell.across;
            }
            heights.push(tall.max(4.0));
            laid.push(cells);
        }
        // Boxes that go down over several rows make the last of them taller.
        for row in 0..table.rows.len() {
            for (column, index, words) in &laid[row] {
                let deep = 1 + table.rows[row + 1..].iter().take_while(|next| under_at(next, *column)).count();
                if deep > 1 && !table.rows[row].cells[*index].under {
                    let margins = table.rows[row].cells[*index].looks.margins;
                    let missing = words.height + margins[0] + margins[1] - heights[row..row + deep].iter().sum::<f64>();
                    heights[row + deep - 1] += missing.max(0.0);
                }
            }
        }
        for (row, cells) in laid.into_iter().enumerate() {
            let mut tall = heights[row];
            let page_tall = self.room.bottom - self.room.top;
            if self.y + tall > self.room.bottom + 0.5 && !self.fresh && (tall <= page_tall || self.y > self.room.bottom - 40.0) {
                self.turn();
            }
            // A row taller than what is left goes on over the page.
            let mut top = self.y;
            loop {
                let ends = top + tall > self.room.bottom + 0.5;
                let bottom = if ends { self.room.bottom } else { top + tall };
                let page = self.room.page;
                for (column, index, _) in &cells {
                    let cell = &table.rows[row].cells[*index];
                    let (x, wide) = (self.room.left + left + at(*column), at(column + cell.across) - at(*column));
                    if let Some(colour) = cell.looks.behind {
                        self.laid.under.push((page, Mark::Fill([x, top, wide, bottom - top], colour)));
                    }
                    let [above, below, side, other] = &cell.looks.edges;
                    let goes_on = table.rows.get(row + 1).is_some_and(|next| under_at(next, *column));
                    let sides = [(above.as_ref().filter(|_| !cell.under), (x, top), (x + wide, top)), (below.as_ref().filter(|_| !goes_on), (x, bottom), (x + wide, bottom)), (side.as_ref(), (x, top), (x, bottom)), (other.as_ref(), (x + wide, top), (x + wide, bottom))];
                    for (edge, from, to) in sides {
                        if let Some(edge) = edge {
                            self.laid.under.push((page, Mark::Line(from, to, edge.clone())));
                        }
                    }
                }
                if !ends {
                    break;
                }
                tall -= bottom - top;
                self.turn();
                top = self.y;
            }
            let end = top + tall;
            self.y = end;
            self.fresh = false;
            let start_page = self.laid.under.iter().rev().take(64).map(|(page, _)| *page).min().unwrap_or(self.room.page).min(self.room.page);
            let one_page = end - heights[row] >= self.room.top - 0.5 && (end - top - heights[row]).abs() < 0.5;
            for (column, index, words) in cells {
                let cell = &table.rows[row].cells[index];
                let [margin_top, margin_bottom, margin_left, _] = cell.looks.margins;
                let x = self.room.left + left + at(column) + margin_left;
                if one_page {
                    let deep = 1 + table.rows[row + 1..].iter().take_while(|next| under_at(next, column)).count();
                    let spare = (heights[row..row + deep].iter().sum::<f64>() - margin_top - margin_bottom - words.height).max(0.0);
                    let down = match cell.looks.middle {
                        Align::Middle => spare / 2.0,
                        Align::Right => spare,
                        _ => 0.0,
                    };
                    self.laid.add(words.moved(x, top + margin_top + down, self.room.page));
                } else {
                    self.spread(words, x, heights[row], end, margin_top, start_page);
                }
            }
        }
    }

    /// Puts the lines of a very tall box on the pages that its row goes over.
    fn spread(&mut self, words: Laid, x: f64, tall: f64, end: f64, margin: f64, first_page: usize) {
        // The pages from here back, all as tall as this one.
        let page_tall = self.room.bottom - self.room.top;
        let step = self.room.sheet[3] + crate::words::GAP;
        let mut starts = vec![(self.room.page, self.room.top, 0.0)];
        let mut before = tall - (end - self.room.top);
        starts[0].2 = before;
        let mut page = self.room.page;
        while before > 0.0 && page > first_page {
            page -= 1;
            let part = page_tall.min(before);
            before -= part;
            let top = self.room.bottom - step * (self.room.page - page) as f64 - part;
            starts.push((page, top, before));
        }
        starts.reverse();
        for mut line in words.lines {
            let from = line.y + margin;
            let (page, top, start) = starts.iter().rev().find(|(_, _, start)| from + line.row().height * 0.5 >= *start).copied().unwrap_or(starts[0]);
            (line.x, line.y, line.page) = (line.x + x, top + from - start, page);
            self.laid.lines.push(line);
        }
    }
}

/// Whether the box in this column carries on from the one above.
fn under_at(row: &crate::story::TableRow, column: usize) -> bool {
    let mut at = row.skip;
    for cell in &row.cells {
        if at == column {
            return cell.under;
        }
        at += cell.across;
    }
    false
}

/// Where a line can be when there is something beside it.
fn around(holes: &[Hole], page: usize, room: Room, y: f64, tall: f64) -> (f64, f64) {
    let (mut left, mut right) = (room.left, room.left + room.wide);
    for Hole { area: [x, _, w, _], .. } in holes.iter().filter(|hole| hole.page == page && hole.area[1] < y + tall && hole.area[1] + hole.area[3] > y) {
        let (before, after) = (x - left, right - x - w);
        if before.max(after) < 40.0 {
            continue;
        }
        if before > after { right = right.min(*x) } else { left = left.max(x + w) }
    }
    (left - room.left, (right - left).max(40.0))
}

/// Draws all of it that is in this part. `pages` is how many there are.
pub fn draw(canvas: &mut dyn Canvas, laid: &Laid, story: &Story, (from, to): (f64, f64), page: usize, pages: usize) {
    let near = |top: f64, bottom: f64| bottom >= from && top <= to;
    let mark = |canvas: &mut dyn Canvas, mark: &Mark| match mark {
        Mark::Fill(area, colour) => {
            if near(area[1], area[1] + area[3]) {
                canvas.rect(*area, *colour);
            }
        }
        Mark::Line(a, b, edge) => {
            if near(a.1.min(b.1), a.1.max(b.1)) {
                canvas.line(*a, *b, edge.width, edge.colour, edge.dash.then_some([edge.width * 3.0, edge.width * 2.0]));
            }
        }
        Mark::Beside(beside, at) => {
            if near(at.1, at.1 + beside.size.1) {
                draw_beside(canvas, beside, *at);
            }
        }
    };
    laid.under.iter().filter(|(own, _)| *own == page).for_each(|(_, own)| mark(canvas, own));
    for line in laid.lines.iter().filter(|line| line.page == page) {
        let row = line.row();
        if near(line.y - 10.0, line.y + row.height + 10.0)
            && let Some(para) = crate::story::para(story, &line.path)
        {
            text::draw_row(canvas, &para.letters, &para.shape, row, (line.x, line.y), (page + 1, pages));
        }
    }
    laid.over.iter().filter(|(own, _)| *own == page).for_each(|(_, own)| mark(canvas, own));
}

fn draw_beside(canvas: &mut dyn Canvas, beside: &Beside, (x, y): (f64, f64)) {
    let (wide, tall) = beside.size;
    match &beside.inside {
        Inside::Picture(Some(picture), crop) => canvas.picture(picture, [x, y, wide, tall], *crop),
        Inside::Picture(None, _) => text::missing(canvas, [x, y, wide, tall], "A drawing I can’t show"),
        Inside::Words(_) | Inside::Nothing => {
            if let Some(colour) = beside.fill.or(if beside.edge.is_some() && matches!(beside.inside, Inside::Words(_)) { Some(WHITE) } else { None }) {
                canvas.rect([x, y, wide, tall], colour);
            }
            if let Some(edge) = &beside.edge {
                for (from, to) in [((x, y), (x + wide, y)), ((x, y + tall), (x + wide, y + tall)), ((x, y), (x, y + tall)), ((x + wide, y), (x + wide, y + tall))] {
                    canvas.line(from, to, edge.width, edge.colour, edge.dash.then_some([edge.width * 3.0, edge.width * 2.0]));
                }
            }
            if let Inside::Words(story) = &beside.inside {
                let laid = flow(story, &[], &mut Box { left: 0.0, wide: (wide - 14.4).max(10.0) }, &mut Known::default()).moved(x + 7.2, y + 3.6, 0);
                draw(canvas, &laid, story, (y - 1.0, y + tall.max(laid.height) + 1000.0), 0, 1);
            }
        }
    }
}
