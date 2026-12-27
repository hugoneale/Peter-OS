//! Rich text, which many programs can write.

use super::{
    plain::{self, Cell, Lines, Mark, Paper, Part, Piece},
    pots::western,
};
use crate::{
    canvas::Colour,
    pack::{Pack, Trouble},
    text::{Align, Edge, LINE, Look, PAGE, Shape, Spacing, Stop, Tab},
};
use std::collections::HashMap;

enum Token<'a> {
    Open,
    Close,
    Word(&'a str, Option<i32>),
    /// Bytes that are letters in the code of the font.
    Letters(&'a [u8]),
    Letter(u8),
    Bytes(&'a [u8]),
}

struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let bytes = self.bytes;
        loop {
            match *bytes.get(self.at)? {
                b'{' => {
                    self.at += 1;
                    return Some(Token::Open);
                }
                b'}' => {
                    self.at += 1;
                    return Some(Token::Close);
                }
                b'\r' | b'\n' | 0 => self.at += 1,
                b'\\' => {
                    let start = self.at + 1;
                    let first = *bytes.get(start)?;
                    if first == b'\'' {
                        self.at = start + 3;
                        let said = bytes.get(start + 1..start + 3).and_then(|two| std::str::from_utf8(two).ok()).and_then(|two| u8::from_str_radix(two, 16).ok());
                        return Some(Token::Letter(said.unwrap_or(b'?')));
                    }
                    if !first.is_ascii_alphabetic() {
                        self.at = start + 1;
                        return Some(Token::Word(std::str::from_utf8(&bytes[start..=start]).unwrap_or("?"), None));
                    }
                    let mut end = start;
                    while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
                        end += 1;
                    }
                    let name = std::str::from_utf8(&bytes[start..end]).unwrap_or_default();
                    let from = end;
                    end += usize::from(bytes.get(end) == Some(&b'-'));
                    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
                        end += 1;
                    }
                    let number = std::str::from_utf8(&bytes[from..end]).ok().and_then(|number| number.parse::<i64>().ok()).map(|number| number.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
                    self.at = end + usize::from(bytes.get(end) == Some(&b' '));
                    if name == "bin" {
                        let length = number.unwrap_or(0).max(0) as usize;
                        let part = super::pots::part(bytes, self.at, length);
                        self.at += part.len();
                        return Some(Token::Bytes(part));
                    }
                    return Some(Token::Word(name, number));
                }
                _ => {
                    let start = self.at;
                    while bytes.get(self.at).is_some_and(|byte| !matches!(byte, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0)) {
                        self.at += 1;
                    }
                    return Some(Token::Letters(&bytes[start..self.at]));
                }
            }
        }
    }
}

/// Where what is said goes to.
#[derive(Clone, Copy, PartialEq, Debug)]
enum To {
    Page,
    Nowhere,
    Fonts,
    Colours,
    Picture,
    /// What a field is for, such as the address of a link.
    Field,
    Lists,
    LevelText,
    Overrides,
}

#[derive(Clone)]
struct State {
    to: To,
    look: Look,
    shape: Shape,
    in_table: bool,
    font: i32,
    /// How many letters come after one that old programs can't read.
    skip: usize,
    link: Option<String>,
    list: Option<i32>,
    level: u8,
    border: Option<usize>,
}

#[derive(Default)]
struct Font {
    name: String,
    code: Option<&'static encoding_rs::Encoding>,
    /// Signs instead of letters.
    signs: bool,
}

#[derive(Default)]
struct Level {
    kind: i32,
    start: i32,
    text: String,
    left: f64,
    first: f64,
}

#[derive(Clone, Default)]
struct Column {
    right: f64,
    across: bool,
    under: bool,
    over: bool,
    behind: Option<Colour>,
    edges: [Option<Edge>; 4],
}

/// A place that paragraphs are put, with the table that is being made there.
#[derive(Default)]
struct Story {
    parts: Vec<Part>,
    lines: Lines,
    cell: Vec<Part>,
    row: Vec<Vec<Part>>,
    rows: Vec<(f64, Vec<Column>, Vec<Vec<Part>>)>,
}

impl Story {
    fn end(&mut self, state: &State) {
        let mut lines = std::mem::take(&mut self.lines);
        lines.shape = state.shape.clone();
        lines.end = state.look.clone();
        if state.in_table {
            self.cell.push(Part::Lines(lines));
        } else {
            self.end_table();
            self.parts.push(Part::Lines(lines));
        }
    }

    fn end_table(&mut self) {
        let rows = std::mem::take(&mut self.rows);
        self.cell.clear();
        self.row.clear();
        if rows.is_empty() {
            return;
        }
        // Every place that any row has an edge is the edge of a column.
        let mut edges: Vec<f64> = rows.iter().flat_map(|(left, columns, _)| std::iter::once(*left).chain(columns.iter().map(|column| column.right))).collect();
        edges.sort_by(f64::total_cmp);
        edges.dedup_by(|a, b| (*a - *b).abs() < 1.5);
        let place = |x: f64| edges.iter().position(|edge| (edge - x).abs() < 1.5).unwrap_or(0);
        let columns: Vec<f64> = edges.windows(2).map(|two| two[1] - two[0]).collect();
        let mut all = Vec::new();
        for (left, columns, cells) in rows {
            let mut own: Vec<Cell> = Vec::new();
            let mut from = place(left);
            let mut cells = cells.into_iter();
            for column in columns {
                let to = place(column.right);
                let across = to.saturating_sub(from);
                from = to;
                let parts = cells.next().unwrap_or_default();
                if column.across && let Some(last) = own.last_mut() {
                    last.across += across;
                    continue;
                }
                own.push(Cell { parts, across: across.max(1), under: column.under, over: column.over, behind: column.behind, edges: column.edges });
            }
            all.push(own);
        }
        self.parts.push(Part::Table { columns, rows: all });
    }
}

fn code_of(page: i32) -> Option<&'static encoding_rs::Encoding> {
    use encoding_rs as codes;
    Some(match page {
        874 => codes::WINDOWS_874,
        932 => codes::SHIFT_JIS,
        936 => codes::GBK,
        949 => codes::EUC_KR,
        950 => codes::BIG5,
        1250 => codes::WINDOWS_1250,
        1251 => codes::WINDOWS_1251,
        1253 => codes::WINDOWS_1253,
        1254 => codes::WINDOWS_1254,
        1255 => codes::WINDOWS_1255,
        1256 => codes::WINDOWS_1256,
        1257 => codes::WINDOWS_1257,
        1258 => codes::WINDOWS_1258,
        10000 => codes::MACINTOSH,
        65001 => codes::UTF_8,
        1252 => codes::WINDOWS_1252,
        _ => return None,
    })
}

struct Reader {
    fonts: HashMap<i32, Font>,
    colours: Vec<Option<Colour>>,
    colour: [Option<u8>; 3],
    lists: HashMap<i32, Vec<Level>>,
    overrides: HashMap<i32, i32>,
    list: (i32, Vec<Level>),
    override_of: i32,
    code: &'static encoding_rs::Encoding,
    /// The first part of a letter that has more than one byte.
    half: Vec<u8>,
    /// The page, and what is at its top and bottom or in a note, the last one used now.
    stories: Vec<Story>,
    field: String,
    link: Option<String>,
    picture: Vec<u8>,
    picture_size: (f64, f64, f64, f64),
    picture_from: usize,
    paper: Paper,
    columns: Vec<Column>,
    column: Column,
    left: f64,
    notes: Vec<Part>,
    wide: Option<u16>,
}

fn points(number: Option<i32>) -> f64 {
    f64::from(number.unwrap_or(0)) / 20.0
}

impl Reader {
    fn story(&mut self) -> &mut Story {
        if self.stories.is_empty() {
            self.stories.push(Story::default());
        }
        let last = self.stories.len() - 1;
        &mut self.stories[last]
    }

    fn say(&mut self, state: &State, text: &str) {
        match state.to {
            To::Page => {
                let signs = self.fonts.get(&state.font).is_some_and(|font| font.signs);
                let mut look = state.look.clone();
                let text = if signs {
                    look.font = "Arial".into();
                    text.chars().map(|c| if (c as u32) < 0x100 { crate::fonts::plain_symbol(char::from_u32(0xf000 + c as u32).unwrap_or(c)) } else { crate::fonts::plain_symbol(c) }).collect()
                } else {
                    text.to_owned()
                };
                self.story().lines.say(&look, &text, state.link.as_deref());
            }
            To::Fonts => self.fonts.entry(state.font).or_default().name.push_str(text),
            To::Field => self.field.push_str(text),
            To::LevelText => {
                if let Some(level) = self.list.1.last_mut() {
                    level.text.push_str(text);
                }
            }
            To::Colours => {
                for _ in text.matches(';') {
                    let colour = self.colour.iter().any(Option::is_some).then(|| self.colour.map(|part| part.unwrap_or(0)));
                    self.colours.push(colour);
                    self.colour = [None; 3];
                }
            }
            To::Picture => {
                for digit in text.chars().filter_map(|c| c.to_digit(16)) {
                    match self.half.pop() {
                        Some(first) => self.picture.push(first << 4 | digit as u8),
                        None => self.half.push(digit as u8),
                    }
                }
            }
            To::Nowhere | To::Lists | To::Overrides => {}
        }
    }

    fn bytes(&mut self, state: &State, bytes: &[u8]) {
        if bytes.is_ascii() && self.half.is_empty() || state.to == To::Picture {
            return self.say(state, &bytes.iter().map(|byte| char::from(*byte)).collect::<String>());
        }
        if self.fonts.get(&state.font).is_some_and(|font| font.signs) && state.to == To::Page {
            return self.say(state, &bytes.iter().map(|byte| western(*byte)).collect::<String>());
        }
        let code = self.fonts.get(&state.font).and_then(|font| font.code).unwrap_or(self.code);
        self.half.extend(bytes);
        // Letters of some languages are two bytes, which come one at a time.
        if !code.is_single_byte() && self.half.len() == 1 && self.half[0] >= 0x80 {
            return;
        }
        let half = std::mem::take(&mut self.half);
        self.say(state, &code.decode_without_bom_handling(&half).0);
    }

    fn colour(&self, number: Option<i32>) -> Option<Colour> {
        self.colours.get(number.unwrap_or(0).max(0) as usize).copied().flatten()
    }

    fn word(&mut self, state: &mut State, name: &str, number: Option<i32>, starred: bool) {
        let on = number != Some(0);
        match (state.to, name) {
            (To::Nowhere, _) => return,
            (To::Fonts, "f") => {
                state.font = number.unwrap_or(0);
                return;
            }
            (To::Fonts, "fcharset") => {
                let set = number.unwrap_or(0);
                let page = match set {
                    128 => 932,
                    129 => 949,
                    134 => 936,
                    136 => 950,
                    161 => 1253,
                    162 => 1254,
                    163 => 1258,
                    177 => 1255,
                    178 => 1256,
                    186 => 1257,
                    204 => 1251,
                    222 => 874,
                    238 => 1250,
                    0 => 0,
                    _ => 1252,
                };
                let font = self.fonts.entry(state.font).or_default();
                (font.code, font.signs) = (code_of(page), set == 2);
                return;
            }
            (To::Colours, "red" | "green" | "blue") => {
                let at = if name == "red" { 0 } else if name == "green" { 1 } else { 2 };
                self.colour[at] = Some(number.unwrap_or(0).clamp(0, 255) as u8);
                return;
            }
            (To::Picture, _) => {
                match name {
                    "picwgoal" => self.picture_size.0 = points(number),
                    "pichgoal" => self.picture_size.1 = points(number),
                    "picscalex" => self.picture_size.2 = f64::from(number.unwrap_or(100)) / 100.0,
                    "picscaley" => self.picture_size.3 = f64::from(number.unwrap_or(100)) / 100.0,
                    _ => {}
                }
                if matches!(name, "blipuid" | "picprop") {
                    state.to = To::Nowhere;
                }
                return;
            }
            (To::Lists | To::LevelText, _) => {
                match name {
                    "list" => self.list = (0, Vec::new()),
                    "listid" => {
                        self.list.0 = number.unwrap_or(0);
                        let (id, levels) = std::mem::take(&mut self.list);
                        self.lists.insert(id, levels);
                    }
                    "listlevel" => self.list.1.push(Level { start: 1, ..Level::default() }),
                    "leveltext" => state.to = To::LevelText,
                    "levelnumbers" | "listname" | "liststylename" => state.to = To::Nowhere,
                    _ => {}
                }
                if name == "u" && state.to == To::LevelText {
                    self.say(state, &char::from_u32((number.unwrap_or(63) & 0xffff) as u32).unwrap_or('?').to_string());
                }
                if let Some(level) = self.list.1.last_mut() {
                    match name {
                        "levelnfc" | "levelnfcn" => level.kind = number.unwrap_or(0),
                        "levelstartat" => level.start = number.unwrap_or(1),
                        "li" => level.left = points(number),
                        "fi" => level.first = points(number),
                        _ => {}
                    }
                }
                return;
            }
            (To::Overrides, _) => {
                match name {
                    "listid" => self.override_of = number.unwrap_or(0),
                    "ls" => {
                        self.overrides.insert(number.unwrap_or(0), self.override_of);
                    }
                    _ => {}
                }
                return;
            }
            _ => {}
        }
        let look = &mut state.look;
        let shape = &mut state.shape;
        match name {
            "fonttbl" => state.to = To::Fonts,
            "colortbl" => state.to = To::Colours,
            "listtable" => state.to = To::Lists,
            "listoverridetable" => state.to = To::Overrides,
            "fldinst" => {
                self.field.clear();
                state.to = To::Field;
            }
            "fldrslt" => state.link = self.link.clone().or(state.link.take()),
            "pict" => {
                state.to = To::Picture;
                self.picture.clear();
                self.half.clear();
                self.picture_size = (0.0, 0.0, 1.0, 1.0);
                self.picture_from += 1;
            }
            "shppict" | "shp" | "shpinst" | "shptxt" | "shprslt" if name != "shprslt" => {}
            "stylesheet" | "info" | "nonshppict" | "listtext" | "pntext" | "pntxta" | "pntxtb" | "pn" | "shprslt" | "sp" | "atnid" | "atnauthor" | "annotation" | "bkmkstart" | "bkmkend" | "xe" | "tc" | "revtbl" | "rsidtbl" | "generator" | "themedata" | "datastore" | "latentstyles" | "objdata" | "ftnsep" | "ftnsepc" | "aftnsep" | "headerf" | "footerf" | "headerl" | "footerl" => state.to = To::Nowhere,
            "header" | "headerr" | "footer" | "footerr" | "footnote" => {
                self.stories.push(Story::default());
                *look = Look { size: look.size, ..Look::default() };
                *shape = Shape::default();
                (state.in_table, state.link, state.list) = (false, None, None);
            }
            "ansicpg" => self.code = number.and_then(code_of).unwrap_or(self.code),
            "mac" => self.code = encoding_rs::MACINTOSH,
            "uc" => state.skip = number.unwrap_or(1).max(0) as usize,
            "u" => {
                let own = (number.unwrap_or(63) & 0xffff) as u16;
                match self.wide.take() {
                    Some(first) => {
                        let text = String::from_utf16_lossy(&[first, own]);
                        self.say(state, &text);
                    }
                    None if (0xd800..0xdc00).contains(&own) => self.wide = Some(own),
                    None => self.say(state, &char::from_u32(u32::from(own)).unwrap_or('?').to_string()),
                }
            }
            "deff" => state.font = number.unwrap_or(0),
            "f" => {
                state.font = number.unwrap_or(0);
                if let Some(font) = self.fonts.get(&state.font) {
                    look.font = font.name.trim_end_matches(';').trim().into();
                }
            }
            "fs" => look.size = (f64::from(number.unwrap_or(24)) / 2.0).clamp(1.0, 1000.0),
            "b" => look.bold = on,
            "i" => look.italic = on,
            "ul" | "uld" | "uldb" | "ulw" | "ulwave" | "uldash" | "ulth" => look.underline = on,
            "ulnone" => look.underline = false,
            "strike" | "striked" => look.strike = on,
            "super" => look.raised = i8::from(on),
            "sub" => look.raised = -i8::from(on),
            "nosupersub" => look.raised = 0,
            "caps" => look.capitals = on,
            "scaps" => look.small_capitals = on,
            "v" => look.hidden = on,
            "cf" => look.colour = self.colour(number).unwrap_or_default(),
            "highlight" | "cb" | "chcbpat" => look.behind = self.colour(number),
            "plain" => *look = Look { font: self.fonts.get(&state.font).map_or_else(|| "Arial".into(), |font| font.name.trim_end_matches(';').trim().into()), ..Look::default() },
            "pard" => {
                *shape = Shape::default();
                (state.in_table, state.list, state.level, state.border) = (false, None, 0, None);
            }
            "ql" => shape.align = Align::Left,
            "qc" => shape.align = Align::Middle,
            "qr" => shape.align = Align::Right,
            "qj" => shape.align = Align::Both,
            "li" | "lin" => shape.left = points(number),
            "ri" | "rin" => shape.right = points(number),
            "fi" => shape.first = points(number),
            "sb" => shape.before = points(number),
            "sa" => shape.after = points(number),
            "sl" => {
                let points = points(number);
                shape.spacing = if points == 0.0 { Spacing::Times(1.0) } else if points < 0.0 { Spacing::Exactly(-points) } else { Spacing::AtLeast(points) };
            }
            "slmult" => {
                if let (true, Spacing::AtLeast(points)) = (on, shape.spacing) {
                    shape.spacing = Spacing::Times((points / 12.0).clamp(0.2, 10.0));
                }
            }
            "contextualspace" => shape.close = true,
            "keepn" => shape.keep_next = on,
            "pagebb" => shape.page_before = on,
            "outlinelevel" => shape.heading = number.map_or(0, |level| (level + 1).clamp(0, 9) as u8),
            "cbpat" => shape.behind = self.colour(number),
            "tx" => shape.tabs.push(Tab { at: points(number), stop: Stop::Left, fill: None }),
            "tqc" | "tqr" => state.border = Some(if name == "tqc" { 100 } else { 101 }),
            "ls" => state.list = number,
            "ilvl" => state.level = number.unwrap_or(0).clamp(0, 8) as u8,
            "intbl" => state.in_table = true,
            "par" | "sect" => self.end(state),
            "line" => self.say(state, &LINE.to_string()),
            "page" => self.say(state, &PAGE.to_string()),
            "tab" => self.say(state, "\t"),
            "emdash" => self.say(state, "—"),
            "endash" => self.say(state, "–"),
            "bullet" => self.say(state, "•"),
            "lquote" => self.say(state, "‘"),
            "rquote" => self.say(state, "’"),
            "ldblquote" => self.say(state, "“"),
            "rdblquote" => self.say(state, "”"),
            "emspace" | "enspace" | "qmspace" => self.say(state, " "),
            "~" => self.say(state, "\u{a0}"),
            "_" => self.say(state, "\u{1e}"),
            "\\" | "{" | "}" => self.say(state, name),
            "\n" | "\r" => self.end(state),
            "chpgn" if state.to == To::Page => {
                let look = state.look.clone();
                self.story().lines.pieces.push(Piece::PageNumber(look));
            }
            "chftn" => {
                let number = (self.notes.iter().filter(|part| matches!(part, Part::Lines(lines) if lines.mark.is_none())).count() + 1).to_string();
                if self.stories.len() > 1 { self.say(state, &format!("{number}. ")) } else { self.say(&State { look: Look { raised: 1, ..state.look.clone() }, ..state.clone() }, &number) }
            }
            "paperw" | "pgwsxn" => self.paper.size.0 = points(number).max(100.0),
            "paperh" | "pghsxn" => self.paper.size.1 = points(number).max(100.0),
            "margl" | "marglsxn" => self.paper.margins[0] = points(number),
            "margt" | "margtsxn" => self.paper.margins[1] = points(number).abs(),
            "margr" | "margrsxn" => self.paper.margins[2] = points(number),
            "margb" | "margbsxn" => self.paper.margins[3] = points(number).abs(),
            "headery" => self.paper.from_edge[0] = points(number),
            "footery" => self.paper.from_edge[1] = points(number),
            "trowd" => {
                self.columns.clear();
                self.column = Column::default();
                self.left = 0.0;
                state.border = None;
            }
            "trleft" => self.left = points(number),
            "clvmgf" => self.column.over = true,
            "clvmrg" => self.column.under = true,
            "clmrg" => self.column.across = true,
            "clcbpat" => self.column.behind = self.colour(number),
            "clbrdrt" => state.border = Some(10),
            "clbrdrb" => state.border = Some(11),
            "clbrdrl" => state.border = Some(12),
            "clbrdrr" => state.border = Some(13),
            "brdrt" => state.border = Some(0),
            "brdrb" => state.border = Some(1),
            "brdrl" => state.border = Some(2),
            "brdrr" => state.border = Some(3),
            "trbrdrt" | "trbrdrb" | "trbrdrl" | "trbrdrr" | "trbrdrh" | "trbrdrv" => state.border = None,
            "brdrs" | "brdrth" | "brdrdb" | "brdrdot" | "brdrdash" | "brdrhair" => {
                if let Some(slot) = self.edge(state) {
                    *slot = Some(Edge { width: 0.75, dash: name == "brdrdot" || name == "brdrdash", ..Edge::default() });
                }
            }
            "brdrnone" | "brdrnil" => {
                if let Some(slot) = self.edge(state) {
                    *slot = None;
                }
            }
            "brdrw" => {
                if let Some(Some(edge)) = self.edge(state) {
                    edge.width = points(number).max(0.25);
                }
            }
            "brdrcf" => {
                let colour = self.colour(number).unwrap_or_default();
                if let Some(Some(edge)) = self.edge(state) {
                    edge.colour = colour;
                }
            }
            "cellx" => {
                self.column.right = points(number);
                let column = std::mem::take(&mut self.column);
                self.columns.push(column);
            }
            "cell" => {
                state.in_table = true;
                self.end(state);
                let story = self.story();
                let cell = std::mem::take(&mut story.cell);
                story.row.push(cell);
            }
            "nestcell" => self.end(state),
            "row" => {
                let (left, columns) = (self.left, self.columns.clone());
                let story = self.story();
                let row = std::mem::take(&mut story.row);
                if !columns.is_empty() {
                    story.rows.push((left, columns, row));
                }
            }
            _ if starred => state.to = To::Nowhere,
            _ => {}
        }
        if name == "tx" && let (Some(kind @ 100..), Some(tab)) = (state.border, state.shape.tabs.last_mut()) {
            tab.stop = if kind == 100 { Stop::Middle } else { Stop::Right };
            state.border = None;
        }
    }

    fn edge<'b>(&'b mut self, state: &'b mut State) -> Option<&'b mut Option<Edge>> {
        match state.border? {
            at @ 0..=3 => Some(&mut state.shape.edges[at]),
            at @ 10..=13 => Some(&mut self.column.edges[at - 10]),
            _ => None,
        }
    }

    /// The end of a paragraph.
    fn end(&mut self, state: &State) {
        if state.to != To::Page {
            return;
        }
        let mut own = state.clone();
        let mut mark = None;
        if let Some(number) = state.list.filter(|number| *number > 0) {
            let id = self.overrides.get(&number).copied().unwrap_or(number);
            if let Some(level) = self.lists.get(&id).and_then(|levels| levels.get(usize::from(state.level))) {
                mark = mark_of(level, state.level);
                own.shape.list = mark.as_ref().map(|_| (number as u32, state.level));
                if own.shape.left == 0.0 && level.left > 0.0 {
                    (own.shape.left, own.shape.first) = (level.left, level.first);
                }
            }
        }
        let story = self.story();
        story.lines.mark = mark;
        story.end(&own);
    }

    fn end_picture(&mut self, state: &State) {
        let bytes = std::mem::take(&mut self.picture);
        self.half.clear();
        let Some(png) = plain::as_png(&bytes) else { return };
        let (wide, tall, across, down) = self.picture_size;
        let size = if wide > 0.0 && tall > 0.0 { (wide * across, tall * down) } else { image::load_from_memory(&png).map_or((100.0, 100.0), |image| (f64::from(image.width()) * 0.75, f64::from(image.height()) * 0.75)) };
        if !state.look.hidden {
            self.story().lines.pieces.push(Piece::Picture { bytes: png, size, words: String::new() });
        }
    }
}

fn mark_of(level: &Level, own: u8) -> Option<Mark> {
    // The first letter is how many there are, and those below ten are where numbers go.
    let text: String = level.text.trim_end_matches(';').chars().skip(1).map(|c| if (c as u32) < 9 { format!("%{}", c as u32 + 1) } else { crate::fonts::plain_symbol(c).to_string() }).collect();
    let kind = match level.kind {
        0 | 22 => "decimal",
        1 => "upperRoman",
        2 => "lowerRoman",
        3 => "upperLetter",
        4 => "lowerLetter",
        255 => return None,
        _ => return Some(Mark { text: if text.is_empty() { "•".into() } else { text }, ..Mark::dot() }),
    };
    Some(Mark { text: if text.is_empty() { format!("%{}.", own + 1) } else { text }, kind, start: level.start.max(0) as u32 })
}

pub fn read(bytes: &[u8]) -> Result<Pack, Trouble> {
    let mut reader = Reader {
        fonts: HashMap::new(),
        colours: Vec::new(),
        colour: [None; 3],
        lists: HashMap::new(),
        overrides: HashMap::new(),
        list: (0, Vec::new()),
        override_of: 0,
        code: encoding_rs::WINDOWS_1252,
        half: Vec::new(),
        stories: vec![Story::default()],
        field: String::new(),
        link: None,
        picture: Vec::new(),
        picture_size: (0.0, 0.0, 1.0, 1.0),
        picture_from: 0,
        // What it is when nothing else is said.
        paper: Paper { size: (612.0, 792.0), margins: [90.0, 72.0, 90.0, 72.0], from_edge: [36.0; 2], ..Paper::default() },
        columns: Vec::new(),
        column: Column::default(),
        left: 0.0,
        notes: Vec::new(),
        wide: None,
    };
    let mut state = State { to: To::Page, look: Look::default(), shape: Shape::default(), in_table: false, font: 0, skip: 1, link: None, list: None, level: 0, border: None };
    let mut outer: Vec<(State, usize, Option<&str>)> = Vec::new();
    let mut starred = false;
    let mut skip = 0;
    // The first word of a group says what it is for.
    let mut purpose: Option<&str> = None;
    let mut is_first = false;
    for token in (Tokens { bytes, at: 0 }) {
        match token {
            Token::Open => {
                if outer.len() > 2000 {
                    return Err(Trouble::Damaged);
                }
                outer.push((state.clone(), reader.stories.len(), purpose));
                (purpose, is_first, starred, skip) = (None, true, false, 0);
                continue;
            }
            Token::Close => {
                let Some((old, stories, before)) = outer.pop() else { break };
                if state.to == To::Picture && old.to != To::Picture {
                    reader.end_picture(&old);
                }
                if state.to == To::Field && old.to != To::Field {
                    let field = std::mem::take(&mut reader.field);
                    let mut words = field.split_whitespace();
                    let look = old.look.clone();
                    match words.next().map(str::to_ascii_uppercase).as_deref() {
                        Some("HYPERLINK") => reader.link = words.next().map(|to| to.trim_matches('"').to_owned()).filter(|to| to.contains(':')),
                        Some("PAGE") => reader.story().lines.pieces.push(Piece::PageNumber(look)),
                        Some("NUMPAGES") => reader.story().lines.pieces.push(Piece::PageCount(look)),
                        _ => {}
                    }
                    if matches!(field.split_whitespace().next(), Some("PAGE" | "NUMPAGES")) {
                        // What it was when the file was written is not wanted too.
                        reader.link = Some("\u{0}".into());
                    }
                }
                if purpose == Some("field") {
                    reader.link = None;
                }
                if reader.stories.len() > stories && stories > 0 {
                    if !reader.story().lines.is_empty() {
                        reader.end(&state);
                    }
                    if let Some(mut story) = reader.stories.pop() {
                        story.end_table();
                        match purpose {
                            Some("header" | "headerr") => reader.paper.top = story.parts,
                            Some("footer" | "footerr") => reader.paper.bottom = story.parts,
                            _ => reader.notes.extend(story.parts),
                        }
                    }
                }
                (state, purpose, is_first, skip) = (old, before, false, 0);
                continue;
            }
            Token::Word("*", None) if is_first => {
                starred = true;
                continue;
            }
            Token::Word(name, number) => {
                if skip > 0 {
                    skip -= 1;
                } else {
                    if is_first {
                        purpose = Some(name);
                    }
                    reader.word(&mut state, name, number, starred && is_first);
                    if state.link.as_deref() == Some("\u{0}") {
                        (state.to, state.link) = (To::Nowhere, None);
                    }
                    if name == "u" {
                        skip = state.skip;
                    }
                }
            }
            Token::Letters(letters) => {
                let gone = skip.min(letters.len());
                skip -= gone;
                if gone < letters.len() {
                    reader.bytes(&state, &letters[gone..]);
                }
            }
            Token::Letter(letter) => {
                if skip > 0 {
                    skip -= 1;
                } else if state.to != To::LevelText {
                    reader.bytes(&state, &[letter]);
                } else {
                    reader.say(&state, &western(letter).to_string());
                }
            }
            Token::Bytes(bytes) => {
                if state.to == To::Picture {
                    reader.picture.extend(bytes);
                }
            }
        }
        is_first = false;
    }
    reader.stories.truncate(1);
    if !reader.story().lines.is_empty() {
        reader.end(&state);
    }
    let mut story = reader.stories.pop().unwrap_or_default();
    story.end_table();
    story.parts.append(&mut reader.notes);
    if story.parts.is_empty() {
        story.parts.push(Part::Lines(Lines::default()));
    }
    plain::letter(&story.parts, &reader.paper).ok_or(Trouble::Damaged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_every_kind_are_read() {
        let pack = read(br"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0\fswiss Arial;}{\f1\fcharset204 Arial Cyr;}}{\colortbl;\red255\green0\blue0;}\f0\fs28 Caf\'e9 {\b\cf1 red} \u8364?5 {\f1\'cf\'f0}\par Next{\*\unknown gone}}").unwrap();
        let text = String::from_utf8(pack.part("word/document.xml").unwrap().to_vec()).unwrap();
        for said in ["Café ", ">red<", "€5", "Пр", "FF0000", ">Next<"] {
            assert!(text.contains(said), "{said} is not in {text}");
        }
        assert!(!text.contains("gone"));
    }
}
