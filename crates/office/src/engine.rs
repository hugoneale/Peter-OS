//! One document at a time. What the screen asks for comes in on a pipe, and the
//! pictures go in a file that the two share.

use crate::{
    canvas::{Area, Screen},
    editor::{Editor, Told},
    open::{self, open},
    pack::{Trouble, swap_in},
};
use companion_core::{
    browse::{Key, Mouse},
    office::{Act, Command, Event, List, Move, Place, Side, Sort, Writing},
};
use std::{
    fs::File,
    io::{BufRead, Write},
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    time::{Duration, Instant},
};

fn tell(event: &Event) {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(event).unwrap_or_default();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

fn write_at(file: &File, bytes: &[u8], place: u64) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::write_all_at(file, bytes, place).is_ok();
    #[cfg(windows)]
    {
        let (mut bytes, mut place) = (bytes, place);
        while !bytes.is_empty() {
            match std::os::windows::fs::FileExt::seek_write(file, bytes, place) {
                Ok(count) if count > 0 => {
                    bytes = &bytes[count..];
                    place += count as u64;
                }
                _ => return false,
            }
        }
        true
    }
}

/// Twips, which is what the screen measures in.
fn twips(area: Area) -> Place {
    area.map(|side| (side * 20.0).round() as i64)
}

#[derive(Default)]
struct Engine {
    open: Option<(Box<dyn Editor>, Sort)>,
    canvas: Option<File>,
    /// Width, height, left, top and scale of what is on the screen.
    view: Option<(u32, u32, i64, i64, f64)>,
    /// What the shared file holds now, and what it was drawn for.
    drawn: (Vec<u8>, (u32, u32)),
    waiting: bool,
    /// Something has changed since the last picture.
    stale: Option<Instant>,
    /// Something was really changed, so there is something to save.
    modified: bool,
    /// The file it came from is of an older kind, which is never written over.
    older: bool,
    told: Told,
    size: (f64, f64),
    pressed: Option<(f64, f64)>,
}

/// The argument is the file for pictures.
pub fn run(arguments: &[PathBuf]) {
    let [canvas] = arguments else { return };
    let Ok(canvas) = File::options().write(true).open(canvas) else { return };
    let (send, queue) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(command) = serde_json::from_str(&line) {
                let _ = send.send(command);
            }
        }
    });
    tell(&Event::Ready);
    Engine { canvas: Some(canvas), ..Engine::default() }.work(&queue);
}

impl Engine {
    fn work(mut self, queue: &Receiver<Command>) {
        loop {
            // A short wait, so that many small changes are drawn once.
            let wait = if self.waiting || self.view.is_none() { None } else { self.stale };
            let command = match wait {
                None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(since) => queue.recv_timeout(Duration::from_millis(6).saturating_sub(since.elapsed())),
            };
            match command {
                Ok(command) => self.command(command),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => self.draw(),
            }
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Open(path) => {
                let opened = std::fs::read(&path).map_err(|_| Trouble::Damaged).and_then(|bytes| open(&bytes, &path));
                self.start(opened);
                self.older = !Sort::can_keep(&path);
            }
            Command::New(sort) => self.start(Ok((open::new(sort), sort))),
            Command::Taken => self.waiting = false,
            Command::Show { width, height, left, top, scale } => {
                let view = (width.clamp(1, 8000), height.clamp(1, 8000), left, top, scale.clamp(1.0, 200.0));
                if self.view != Some(view) {
                    self.view = Some(view);
                    self.stale = Some(Instant::now() - Duration::from_secs(1));
                }
            }
            command => self.in_document(command),
        }
    }

    fn start(&mut self, opened: Result<(Box<dyn Editor>, Sort), Trouble>) {
        *self = Self { canvas: self.canvas.take(), view: self.view, waiting: self.waiting, ..Self::default() };
        match opened {
            Ok((editor, sort)) => {
                self.open = Some((editor, sort));
                tell(&Event::Opened { sort });
                self.changed(true);
            }
            Err(trouble) => tell(&Event::Failed(
                match trouble {
                    Trouble::Locked => "This document needs a password, and I can't open that kind here.",
                    Trouble::Damaged => "I could not open this document. It may be damaged.",
                    Trouble::Other => "I can't change this kind of document here.",
                }
                .into(),
            )),
        }
    }

    fn in_document(&mut self, command: Command) {
        let Some((editor, sort)) = &mut self.open else { return };
        let sort = *sort;
        let mut say = String::new();
        let mut modified = false;
        match command {
            Command::Mouse { x, y, what, count, shift } => {
                let (x, y) = (x as f64 / 20.0, y as f64 / 20.0);
                match what {
                    Mouse::Press => {
                        editor.press(x, y, count, shift);
                        self.pressed = Some((x, y));
                    }
                    Mouse::Release => {
                        modified = editor.release(x, y);
                        let still = self.pressed.take().is_some_and(|(from, down)| (from - x).abs() + (down - y).abs() < 4.0);
                        if let Some(link) = editor.link_at(x, y).filter(|_| still && count == 1 && !shift) {
                            tell(&Event::Link(link));
                        }
                    }
                    Mouse::Move => editor.drag(x, y),
                    _ => return,
                }
            }
            Command::Key(key) => {
                if !key.down {
                    return;
                }
                let Some((changed, said)) = press_key(editor.as_mut(), sort, &key, &self.told) else { return };
                (modified, say) = (changed, said);
            }
            Command::Type(words) => {
                editor.type_in(&words);
                modified = true;
                // Each word is said when it is finished.
                if sort != Sort::Sheet && words.ends_with(|c: char| c.is_whitespace() || ",.;:!?".contains(c)) {
                    let told = editor.told();
                    let before: String = told.line.chars().take(told.at).collect();
                    say = before.split_whitespace().next_back().unwrap_or_default().to_owned();
                }
            }
            Command::Paste(words) => {
                editor.paste(&words);
                modified = true;
            }
            Command::Picture(path) => {
                modified = std::fs::read(path).is_ok_and(|bytes| editor.picture(&bytes));
                if !modified {
                    return tell(&Event::NoPicture);
                }
                let told = editor.told();
                say = if told.spoken.is_empty() { "The picture is put in".into() } else { told.spoken };
            }
            Command::Copy => return tell(&Event::Copied(editor.copied())),
            Command::Do(act) => {
                editor.act(&act);
                modified = !matches!(act, Act::MarkAll | Act::PickRow(_) | Act::PickColumn(_) | Act::GoTo(_) | Act::Next(_));
                let told = editor.told();
                // When something could not be done on a slide, it says why.
                say = if sort == Sort::Slides && !told.spoken.is_empty() { told.spoken } else { done(&act, &told) };
            }
            Command::Part(part) => {
                editor.show_part(part.max(0) as usize);
                say = editor.told().spoken;
            }
            Command::Find(words) => {
                if !editor.find(&words) {
                    return tell(&Event::NotFound);
                }
                let told = editor.told();
                say = format!("Found. {}", place(&told, sort));
            }
            Command::PutRight(wrong, right) => {
                editor.put_right(&wrong, &right);
                modified = true;
            }
            Command::Where => {
                let marked = editor.marked_words();
                let told = editor.told();
                let here = editor.whereabouts();
                say = if marked.trim().is_empty() { if here.is_empty() { place(&told, sort) } else { here } } else { format!("Marked: {marked}") };
                if sort == Sort::Words {
                    say = format!("{say}. Page {} of {}.", told.page.0, told.page.1);
                }
            }
            Command::Save(path) => {
                // Only looking at an older one makes no new file.
                let same = !self.modified && (path.exists() || self.older);
                self.older &= same;
                let ok = same || editor.bytes().is_some_and(|bytes| swap_in(&path, &bytes));
                self.modified &= !ok;
                tell(&Event::Saved { path, ok });
                if ok {
                    tell(&Event::Words(editor.words().chars().take(60_000).collect()));
                }
                return;
            }
            Command::SavePdf(path) => {
                let ok = editor.print().is_some_and(|bytes| swap_in(&path, &bytes));
                return tell(&Event::PdfSaved { path, ok });
            }
            Command::Open(_) | Command::New(_) | Command::Show { .. } | Command::Taken => return,
        }
        self.modified |= modified;
        self.changed(false);
        if !say.trim().is_empty() {
            tell(&Event::Say(say));
        }
    }

    /// Tells the screen everything that is different now.
    fn changed(&mut self, all: bool) {
        let Some((editor, sort)) = &self.open else { return };
        self.stale.get_or_insert_with(Instant::now);
        let told = editor.told();
        let size = editor.size();
        let old = std::mem::replace(&mut self.told, told);
        let new = &self.told;
        if all || size != self.size || old.parts != new.parts || old.part != new.part {
            tell(&Event::Shape { width: (size.0 * 20.0) as i64, height: (size.1 * 20.0) as i64, parts: new.parts.clone(), part: new.part as i32 });
            self.size = size;
        }
        if *sort == Sort::Sheet && (all || old.columns != new.columns || old.rows != new.rows) {
            let sizes = |runs: &[(f64, u32)]| runs.iter().map(|(size, last)| ((size * 20.0).round() as i64, i64::from(*last))).collect();
            tell(&Event::Heads { columns: sizes(&new.columns), rows: sizes(&new.rows) });
        }
        if all || old.cursor != new.cursor {
            tell(&Event::Cursor(new.cursor.map(twips)));
        }
        if all || old.marked != new.marked {
            tell(&Event::Selected(new.marked.iter().copied().map(twips).collect()));
        }
        if all || old.object != new.object {
            tell(&Event::Object(new.object.map(twips)));
        }
        if all || old.cell != new.cell {
            if let Some((area, name, holds)) = &new.cell {
                tell(&Event::Cell { place: Some(twips(*area)), name: name.clone(), holds: holds.clone() });
            }
        }
        if all || old.now != new.now {
            tell(&Event::Now(new.now.clone()));
        }
        if all || old.page != new.page {
            tell(&Event::Page(new.page.0, new.page.1));
        }
        // Always, because the screen waits for it after something was typed.
        tell(&Event::Line { text: new.line.clone(), at: new.at });
    }

    fn draw(&mut self) {
        self.stale = None;
        let (Some((editor, _)), Some((width, height, left, up, scale)), Some(canvas)) = (&self.open, self.view, &self.canvas) else { return };
        let area = [left as f64 / 20.0, up as f64 / 20.0, f64::from(width) * scale / 20.0, f64::from(height) * scale / 20.0];
        let Some(mut screen) = Screen::new(width, height, area[0], area[1], 20.0 / scale, crate::canvas::WHITE) else { return };
        editor.paint(&mut screen, area);
        let picture = screen.pixmap.take();
        let line = width as usize * 4;
        let whole = self.drawn.1 != (width, height);
        let (top, bottom) = if whole {
            (0, height as usize)
        } else {
            let old = &self.drawn.0;
            let differs = |y: &usize| picture[y * line..(y + 1) * line] != old[y * line..(y + 1) * line];
            // Even when nothing is different, the screen has to know where this is.
            let top = (0..height as usize).find(differs).unwrap_or(0);
            (top, (top..height as usize).rfind(differs).map_or(top, |last| last + 1))
        };
        if write_at(canvas, &picture[top * line..bottom * line], (top * line) as u64) {
            self.drawn = (picture, (width, height));
            self.waiting = true;
            tell(&Event::Frame { top: top as u32, bottom: bottom as u32, width, height, left, up, scale, whole });
        }
    }
}

/// Does what a key is for. Returns whether something changed, and what to say.
fn press_key(editor: &mut dyn Editor, sort: Sort, key: &Key, before: &Told) -> Option<(bool, String)> {
    let to = match key.name.as_str() {
        "Left" if key.ctrl => Move::WordLeft,
        "Right" if key.ctrl => Move::WordRight,
        "Up" if key.ctrl => Move::ParaUp,
        "Down" if key.ctrl => Move::ParaDown,
        "Left" => Move::Left,
        "Right" => Move::Right,
        "Up" => Move::Up,
        "Down" => Move::Down,
        "Home" if key.ctrl => Move::Start,
        "End" if key.ctrl => Move::End,
        "Home" => Move::LineStart,
        "End" => Move::LineEnd,
        "Page_Up" | "Prior" => Move::PageUp,
        "Page_Down" | "Next" => Move::PageDown,
        "Return" => {
            editor.enter(key.shift);
            let told = editor.told();
            return Some((true, if sort == Sort::Sheet || !told.spoken.is_empty() { told.spoken } else { "New line".into() }));
        }
        "BackSpace" | "Delete" => {
            let gone = taken(before, key.name == "BackSpace", key.ctrl);
            editor.erase(key.name == "BackSpace", key.ctrl);
            let said = editor.told().spoken;
            return Some((true, if sort == Sort::Sheet || said.is_empty() { gone } else { said }));
        }
        "Tab" => {
            let changed = editor.tab(key.shift);
            let told = editor.told();
            return Some((changed, if told.spoken.is_empty() && told.now.table.is_none() { String::new() } else { place(&told, sort) }));
        }
        "Escape" => {
            editor.escape();
            return Some((false, editor.told().spoken));
        }
        _ => return None,
    };
    let was = if key.shift { editor.marked_words() } else { String::new() };
    editor.go(to, key.shift);
    let told = editor.told();
    // An arrow key moves what is chosen on a slide.
    if sort == Sort::Slides && (before.object.is_some() || !told.spoken.is_empty()) {
        return Some((before.object.is_some() && before.object != told.object && before.page == told.page, told.spoken));
    }
    if key.shift && sort != Sort::Sheet {
        let now = editor.marked_words();
        // Only what is new, so that a long part is not read again each time.
        let words = now.strip_prefix(&was).or_else(|| now.strip_suffix(&was)).filter(|words| !words.is_empty()).map(str::to_owned);
        return Some((false, match words {
            Some(words) => format!("{} marked", letter_name(&words)),
            None if now.is_empty() => "Nothing marked".into(),
            None => "Marked less".into(),
        }));
    }
    let letters: Vec<char> = told.line.chars().collect();
    let say = match to {
        _ if !told.spoken.is_empty() => told.spoken,
        Move::Left | Move::Right | Move::LineStart | Move::LineEnd if told.line == before.line => letters.get(told.at).map_or_else(|| "End of the line".into(), |letter| letter_name(&letter.to_string())),
        Move::WordLeft | Move::WordRight if told.line == before.line => {
            let word: String = letters[told.at.min(letters.len())..].iter().take_while(|letter| !letter.is_whitespace()).collect();
            if word.is_empty() { "End of the line".into() } else { word }
        }
        _ => place(&told, sort),
    };
    Some((false, say))
}

/// What Backspace or Delete takes away.
fn taken(told: &Told, before: bool, word: bool) -> String {
    if !told.marked.is_empty() || told.object.is_some() || word {
        return "Taken out".into();
    }
    let letters: Vec<char> = told.line.chars().collect();
    let gone = if before { told.at.checked_sub(1).and_then(|at| letters.get(at)) } else { letters.get(told.at) };
    gone.map_or_else(String::new, |letter| format!("{} taken out", letter_name(&letter.to_string())))
}

/// A letter as it is said, when it is alone.
fn letter_name(words: &str) -> String {
    let mut letters = words.chars();
    let (Some(letter), None) = (letters.next(), letters.next()) else { return words.into() };
    match letter {
        ' ' | '\u{a0}' => "Space".into(),
        '\t' => "Tab".into(),
        '\n' | '\u{c}' => "New line".into(),
        '.' => "Full stop".into(),
        ',' => "Comma".into(),
        ':' => "Colon".into(),
        ';' => "Semicolon".into(),
        '!' => "Exclamation mark".into(),
        '?' => "Question mark".into(),
        '\'' | '’' | '‘' => "Apostrophe".into(),
        '"' | '“' | '”' => "Quote".into(),
        '-' | '–' | '—' => "Dash".into(),
        '(' => "Open bracket".into(),
        ')' => "Close bracket".into(),
        '/' => "Slash".into(),
        letter if letter.is_uppercase() => format!("Capital {letter}"),
        letter => letter.into(),
    }
}

/// Where the cursor is, for somebody who can't see it.
fn place(told: &Told, sort: Sort) -> String {
    if !told.spoken.is_empty() || sort == Sort::Sheet {
        return told.spoken.clone();
    }
    let mut say = String::new();
    if let Some((row, column, rows, columns)) = told.now.table {
        say = format!("Table, row {row} of {rows}, column {column} of {columns}. ");
    }
    match told.now.heading {
        0 => {}
        1 => say.push_str("Heading. "),
        level => say.push_str(&format!("Heading {level}. ")),
    }
    match told.now.label.as_str() {
        "" => {}
        label if label.chars().any(char::is_alphanumeric) => say.push_str(&format!("{label} ")),
        _ => say.push_str("Dot. "),
    }
    say.push_str(if told.line.trim().is_empty() { "Empty line" } else { &told.line });
    say
}

/// What a button has done, so that it is certain without looking.
fn done(act: &Act, told: &Told) -> String {
    let on = |name: &str, on: bool| format!("{name} {}", if on { "on" } else { "off" });
    match act {
        Act::Bold => on("Bold", told.now.bold),
        Act::Italic => on("Italic", told.now.italic),
        Act::Underline => on("Underline", told.now.underline),
        Act::Undo => "Undone".into(),
        Act::Redo => "Done again".into(),
        Act::MarkAll => "Everything is marked".into(),
        _ if !told.spoken.is_empty() => told.spoken.clone(),
        Act::Size(size) => format!("Letters of size {size}"),
        Act::Font(_) => "The letters are different now".into(),
        Act::Colour(_) | Act::Behind(_) => "The colour is different now".into(),
        Act::Side(side) => match side {
            Side::Left => "At the left",
            Side::Middle => "In the middle",
            Side::Right => "At the right",
        }
        .into(),
        Act::List(list) => match list {
            List::None => "No list",
            List::Dots => "A list with dots",
            List::Numbers => "A list with numbers",
        }
        .into(),
        Act::Apart(_) => "The lines are moved".into(),
        Act::Writing(writing) => match writing {
            Writing::Title => "A title",
            Writing::Heading => "A heading",
            Writing::Ordinary => "Ordinary writing",
        }
        .into(),
        Act::NewPage => "A new page".into(),
        Act::LineAcross => "A line across the page".into(),
        Act::PictureSize(by) => if *by > 1.0 { "Larger" } else { "Smaller" }.into(),
        Act::TakeTable => "The table is taken out".into(),
        Act::TakeRow => format!("The row is taken out. {}", place(told, Sort::Words)),
        Act::TakeColumn => format!("The column is taken out. {}", place(told, Sort::Words)),
        Act::RowAbove | Act::RowBelow => format!("A new row. {}", place(told, Sort::Words)),
        Act::ColumnBefore | Act::ColumnAfter => format!("A new column. {}", place(told, Sort::Words)),
        Act::Table { across, down } => format!("A table with {across} across and {down} down. Press Tab to go to the next box."),
        _ => told.spoken.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_have_names_when_they_are_alone() {
        assert_eq!((letter_name("a"), letter_name("B"), letter_name(" "), letter_name("two words")), ("a".into(), "Capital B".into(), "Space".into(), "two words".into()));
    }
}
