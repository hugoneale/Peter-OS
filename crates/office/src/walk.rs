//! Where the cursor is on the page, and where it goes from there.

use crate::{
    canvas::Area,
    flow::{Laid, Line},
    story::{self, Path, Pen, Place, Story},
    text::{LINE, PAGE},
};
use companion_core::office::Move;
use std::collections::HashMap;

impl Laid {
    pub fn line_of(&self, place: &Place) -> Option<&Line> {
        let mut last = None;
        for line in self.lines.iter().filter(|line| *line.path == place.path) {
            if place.at < line.row().to {
                return Some(line);
            }
            last = Some(line);
        }
        last
    }

    pub fn place_at(&self, story: &Story, x: f64, y: f64) -> Option<Place> {
        // The line at this height, and of those the one that is nearest across.
        let away = |line: &&Line| {
            let row = line.row();
            let down = if y < line.y { line.y - y } else { (y - line.y - row.height).max(0.0) };
            let (from, to) = (line.x + row.x, line.x + row.at(row.to));
            let across = if x < from { from - x } else { (x - to).max(0.0) };
            // Boxes of a table that are side by side are told apart by where they are across.
            (down * 1000.0 + across * if line.path.len() > 1 { 10.0 } else { 0.01 }) as i64
        };
        let line = self.lines.iter().min_by_key(away)?;
        let para = story::para(story, &line.path)?;
        Some(Place { path: line.path.as_ref().clone(), at: line.row().nearest(x - line.x, &para.letters) })
    }

    pub fn cursor_area(&self, place: &Place) -> Option<Area> {
        let line = self.line_of(place)?;
        let row = line.row();
        Some([line.x + row.at(place.at), line.y, 0.0, row.height])
    }

    fn to_line(&self, story: &Story, head: &Place, x: f64, down: bool, far: f64) -> Option<Place> {
        let here = self.cursor_area(head)?;
        let line = self.line_of(head)?;
        // The next line that is above or below, and under the same place.
        let in_table = line.path.len();
        let other = self
            .lines
            .iter()
            .filter(|other| if down { other.y >= here[1] + here[3] - 1.0 + far } else { other.y + other.row().height <= here[1] + 1.0 - far })
            .min_by_key(|other| {
                let gap = if down { other.y - here[1] } else { here[1] - other.y };
                let row = other.row();
                let across = if x < other.x + row.x { other.x + row.x - x } else { (x - other.x - row.at(row.to)).max(0.0) };
                (gap as i64) * 4 + if other.path.len() > 1 || in_table > 1 { across as i64 * 4 } else { 0 }
            })?;
        let para = story::para(story, &other.path)?;
        Some(Place { path: other.path.as_ref().clone(), at: other.row().nearest(x - other.x, &para.letters) })
    }

    /// Goes one step. `across` is how far across it was, for going up and down.
    pub fn step(&self, story: &Story, pen: &mut Pen, across: &mut Option<f64>, to: Move, marking: bool) {
        let here = pen.head.clone();
        let marked = pen.marked().filter(|_| !marking);
        let next = match to {
            Move::Left => marked.map(|(from, _)| from).or_else(|| story::left(story, &here)),
            Move::Right => marked.map(|(_, to)| to).or_else(|| story::right(story, &here)),
            Move::WordLeft => story::word_left(story, &here),
            Move::WordRight => story::word_right(story, &here),
            Move::Up | Move::Down | Move::PageUp | Move::PageDown => {
                let down = matches!(to, Move::Down | Move::PageDown);
                let far = if matches!(to, Move::PageUp | Move::PageDown) { 420.0 } else { 0.0 };
                *across = across.or_else(|| self.cursor_area(&here).map(|area| area[0]));
                let place = across.and_then(|across| self.to_line(story, &here, across, down, far)).or_else(|| (far > 0.0).then(|| if down { story::last(story) } else { story::first(story) }));
                if let Some(place) = place {
                    pen.go(place, marking);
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
        *across = None;
        if let Some(next) = next {
            pen.go(next, marking);
        }
    }

    /// The places that are marked.
    pub fn marked(&self, story: &Story, pen: &Pen) -> Vec<Area> {
        let mut places = Vec::new();
        let parts: HashMap<Path, (usize, usize)> = pen.parts(story).into_iter().map(|(path, from, to)| (path, (from, to))).collect();
        for line in self.lines.iter().filter(|_| !parts.is_empty()) {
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
        places
    }
}

impl Pen {
    /// A press on a place: once to go there, twice for a word, three times for all of a paragraph.
    pub fn press(&mut self, story: &Story, place: Place, count: i32, shift: bool) {
        match count {
            2 => {
                if let Some(para) = story::para(story, &place.path) {
                    let (from, to) = story::word_at(para, place.at);
                    *self = Pen { tail: Place { at: from, ..place.clone() }, head: Place { at: to, ..place }, next: None };
                }
            }
            3.. => {
                let end = story::para(story, &place.path).map_or(0, |para| para.letters.len());
                *self = Pen { tail: Place { at: 0, ..place.clone() }, head: Place { at: end, ..place }, next: None };
            }
            _ => self.go(place, shift),
        }
    }

    /// Writes a word another way everywhere, and says whether there was one.
    pub fn put_right(&mut self, story: &mut Story, wrong: &str, right: &str) -> bool {
        let mut stay = self.head.clone();
        let mut pen = Pen::at(story::first(story));
        let (mut last, mut any) = (None, false);
        while pen.find(story, wrong, true) {
            // The search starts again from the top, and then it is finished.
            if last.as_ref().is_some_and(|last| pen.tail <= *last) {
                break;
            }
            let same: String = story::para(story, &pen.tail.path).map(|para| para.letters[pen.tail.at..pen.head.at].iter().map(|letter| letter.c).collect()).unwrap_or_default();
            if same == wrong {
                let (from, to) = (pen.tail.at, pen.head.at);
                any = true;
                pen.type_in(story, right);
                // The person carries on writing where they were.
                if stay.path == pen.head.path && stay.at > from {
                    stay.at = if stay.at >= to { stay.at + pen.head.at - to } else { pen.head.at };
                }
            }
            last = Some(Place { at: pen.head.at.max(1) - 1, ..pen.head.clone() });
        }
        *self = Pen::at(stay);
        any
    }
}
