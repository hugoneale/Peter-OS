//! Excel files from 1997 to 2003.

use super::{
    plain::{self, BoxLook, Filled, Page},
    pots::{Pots, eight, four, part, two, wide},
};
use crate::{
    canvas::Colour,
    formula::{Value, Wrong, column_name, sheet_name},
    pack::{Pack, Trouble},
    text::{Align, Edge, Look},
};
use std::collections::HashMap;

const COLOURS: [u32; 56] = [
    0x00_0000, 0xff_ffff, 0xff_0000, 0x00_ff00, 0x00_00ff, 0xff_ff00, 0xff_00ff, 0x00_ffff, 0x80_0000, 0x00_8000, 0x00_0080, 0x80_8000, 0x80_0080, 0x00_8080, 0xc0_c0c0, 0x80_8080, 0x99_99ff, 0x99_3366, 0xff_ffcc, 0xcc_ffff, 0x66_0066, 0xff_8080, 0x00_66cc, 0xcc_ccff, 0x00_0080, 0xff_00ff, 0xff_ff00, 0x00_ffff, 0x80_0080,
    0x80_0000, 0x00_8080, 0x00_00ff, 0x00_ccff, 0xcc_ffff, 0xcc_ffcc, 0xff_ff99, 0x99_ccff, 0xff_99cc, 0xcc_99ff, 0xff_cc99, 0x33_66ff, 0x33_cccc, 0x99_cc00, 0xff_cc00, 0xff_9900, 0xff_6600, 0x66_6699, 0x96_9696, 0x00_3366, 0x33_9966, 0x00_3300, 0x33_3300, 0x99_3300, 0x99_3366, 0x33_3399, 0x33_3333,
];

/// Names of functions by number, with how many things they take, or 255 when that differs.
const FUNCTIONS: &[(u16, &str, u8)] = &[
    (0, "COUNT", 255), (1, "IF", 255), (2, "ISNA", 1), (3, "ISERROR", 1), (4, "SUM", 255), (5, "AVERAGE", 255), (6, "MIN", 255), (7, "MAX", 255), (8, "ROW", 255), (9, "COLUMN", 255), (10, "NA", 0), (11, "NPV", 255), (12, "STDEV", 255), (13, "DOLLAR", 255), (14, "FIXED", 255), (15, "SIN", 1), (16, "COS", 1), (17, "TAN", 1),
    (18, "ATAN", 1), (19, "PI", 0), (20, "SQRT", 1), (21, "EXP", 1), (22, "LN", 1), (23, "LOG10", 1), (24, "ABS", 1), (25, "INT", 1), (26, "SIGN", 1), (27, "ROUND", 2), (28, "LOOKUP", 255), (29, "INDEX", 255), (30, "REPT", 2), (31, "MID", 3), (32, "LEN", 1), (33, "VALUE", 1), (34, "TRUE", 0), (35, "FALSE", 0),
    (36, "AND", 255), (37, "OR", 255), (38, "NOT", 1), (39, "MOD", 2), (40, "DCOUNT", 3), (41, "DSUM", 3), (42, "DAVERAGE", 3), (43, "DMIN", 3), (44, "DMAX", 3), (45, "DSTDEV", 3), (46, "VAR", 255), (47, "DVAR", 3), (48, "TEXT", 2), (49, "LINEST", 255), (50, "TREND", 255), (51, "LOGEST", 255), (52, "GROWTH", 255),
    (56, "PV", 255), (57, "FV", 255), (58, "NPER", 255), (59, "PMT", 255), (60, "RATE", 255), (61, "MIRR", 3), (62, "IRR", 255), (63, "RAND", 0), (64, "MATCH", 255), (65, "DATE", 3), (66, "TIME", 3), (67, "DAY", 1), (68, "MONTH", 1), (69, "YEAR", 1), (70, "WEEKDAY", 255), (71, "HOUR", 1), (72, "MINUTE", 1), (73, "SECOND", 1),
    (74, "NOW", 0), (75, "AREAS", 1), (76, "ROWS", 1), (77, "COLUMNS", 1), (78, "OFFSET", 255), (82, "SEARCH", 255), (83, "TRANSPOSE", 1), (86, "TYPE", 1), (97, "ATAN2", 2), (98, "ASIN", 1), (99, "ACOS", 1), (100, "CHOOSE", 255), (101, "HLOOKUP", 255), (102, "VLOOKUP", 255), (105, "ISREF", 1), (109, "LOG", 255),
    (111, "CHAR", 1), (112, "LOWER", 1), (113, "UPPER", 1), (114, "PROPER", 1), (115, "LEFT", 255), (116, "RIGHT", 255), (117, "EXACT", 2), (118, "TRIM", 1), (119, "REPLACE", 4), (120, "SUBSTITUTE", 255), (121, "CODE", 1), (124, "FIND", 255), (125, "CELL", 255), (126, "ISERR", 1), (127, "ISTEXT", 1), (128, "ISNUMBER", 1),
    (129, "ISBLANK", 1), (130, "T", 1), (131, "N", 1), (140, "DATEVALUE", 1), (141, "TIMEVALUE", 1), (142, "SLN", 3), (143, "SYD", 4), (144, "DDB", 255), (148, "INDIRECT", 255), (162, "CLEAN", 1), (163, "MDETERM", 1), (164, "MINVERSE", 1), (165, "MMULT", 2), (167, "IPMT", 255), (168, "PPMT", 255), (169, "COUNTA", 255),
    (183, "PRODUCT", 255), (184, "FACT", 1), (189, "DPRODUCT", 3), (190, "ISNONTEXT", 1), (193, "STDEVP", 255), (194, "VARP", 255), (195, "DSTDEVP", 3), (196, "DVARP", 3), (197, "TRUNC", 255), (198, "ISLOGICAL", 1), (199, "DCOUNTA", 3), (212, "ROUNDUP", 2), (213, "ROUNDDOWN", 2), (216, "RANK", 255), (219, "ADDRESS", 255),
    (220, "DAYS360", 255), (221, "TODAY", 0), (222, "VDB", 255), (227, "MEDIAN", 255), (228, "SUMPRODUCT", 255), (229, "SINH", 1), (230, "COSH", 1), (231, "TANH", 1), (232, "ASINH", 1), (233, "ACOSH", 1), (234, "ATANH", 1), (235, "DGET", 3), (244, "INFO", 1), (247, "DB", 255), (252, "FREQUENCY", 2), (261, "ERROR.TYPE", 1),
    (269, "AVEDEV", 255), (270, "BETADIST", 255), (271, "GAMMALN", 1), (272, "BETAINV", 255), (273, "BINOMDIST", 4), (274, "CHIDIST", 2), (275, "CHIINV", 2), (276, "COMBIN", 2), (277, "CONFIDENCE", 3), (278, "CRITBINOM", 3), (279, "EVEN", 1), (280, "EXPONDIST", 3), (281, "FDIST", 3), (282, "FINV", 3), (283, "FISHER", 1),
    (284, "FISHERINV", 1), (285, "FLOOR", 2), (286, "GAMMADIST", 4), (287, "GAMMAINV", 3), (288, "CEILING", 2), (289, "HYPGEOMDIST", 4), (290, "LOGNORMDIST", 3), (291, "LOGINV", 3), (292, "NEGBINOMDIST", 3), (293, "NORMDIST", 4), (294, "NORMSDIST", 1), (295, "NORMINV", 3), (296, "NORMSINV", 1), (297, "STANDARDIZE", 3),
    (298, "ODD", 1), (299, "PERMUT", 2), (300, "POISSON", 3), (301, "TDIST", 3), (302, "WEIBULL", 4), (303, "SUMXMY2", 2), (304, "SUMX2MY2", 2), (305, "SUMX2PY2", 2), (306, "CHITEST", 2), (307, "CORREL", 2), (308, "COVAR", 2), (309, "FORECAST", 3), (310, "FTEST", 2), (311, "INTERCEPT", 2), (312, "PEARSON", 2), (313, "RSQ", 2),
    (314, "STEYX", 2), (315, "SLOPE", 2), (316, "TTEST", 4), (317, "PROB", 255), (318, "DEVSQ", 255), (319, "GEOMEAN", 255), (320, "HARMEAN", 255), (321, "SUMSQ", 255), (322, "KURT", 255), (323, "SKEW", 255), (324, "ZTEST", 255), (325, "LARGE", 2), (326, "SMALL", 2), (327, "QUARTILE", 2), (328, "PERCENTILE", 2),
    (329, "PERCENTRANK", 255), (330, "MODE", 255), (331, "TRIMMEAN", 2), (332, "TINV", 2), (336, "CONCATENATE", 255), (337, "POWER", 2), (342, "RADIANS", 1), (343, "DEGREES", 1), (344, "SUBTOTAL", 255), (345, "SUMIF", 255), (346, "COUNTIF", 2), (347, "COUNTBLANK", 1), (350, "ISPMT", 4), (351, "DATEDIF", 3),
    (354, "ROMAN", 255), (359, "HYPERLINK", 255), (361, "AVERAGEA", 255), (362, "MAXA", 255), (363, "MINA", 255), (364, "STDEVPA", 255), (365, "VARPA", 255), (366, "STDEVA", 255), (367, "VARA", 255),
];

fn wrong(code: u8) -> Wrong {
    match code {
        0x00 => Wrong::Nothing,
        0x07 => Wrong::Divide,
        0x0f => Wrong::Value,
        0x17 => Wrong::Place,
        0x1d => Wrong::Name,
        0x24 => Wrong::Number,
        _ => Wrong::Missing,
    }
}

/// Numbers are kept short when they can be.
fn short_number(code: u32) -> f64 {
    let number = if code & 2 != 0 { f64::from(code as i32 >> 2) } else { f64::from_bits(u64::from(code & !3) << 32) };
    if code & 1 != 0 { number / 100.0 } else { number }
}

/// Words with their number of letters in front. Gives how many bytes there were.
fn words(bytes: &[u8], count: usize, at: usize) -> (String, usize) {
    let flags = bytes.get(at).copied().unwrap_or(0);
    let mut from = at + 1;
    let mut more = 0;
    if flags & 8 != 0 {
        more += usize::from(two(bytes, from)) * 4;
        from += 2;
    }
    if flags & 4 != 0 {
        more += four(bytes, from) as usize;
        from += 4;
    }
    let length = if flags & 1 != 0 { count * 2 } else { count };
    let own = part(bytes, from, length);
    (if flags & 1 != 0 { wide(own) } else { own.iter().map(|byte| char::from(*byte)).collect() }, from + length + more)
}

/// Reads through records that go on in the next.
struct Pieces<'a> {
    pieces: Vec<&'a [u8]>,
    piece: usize,
    at: usize,
}

impl Pieces<'_> {
    fn byte(&mut self) -> Option<u8> {
        while self.at >= self.pieces.get(self.piece)?.len() {
            self.piece += 1;
            self.at = 0;
        }
        self.at += 1;
        Some(self.pieces[self.piece][self.at - 1])
    }

    fn two(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    fn four(&mut self) -> Option<u32> {
        Some(u32::from(self.two()?) | u32::from(self.two()?) << 16)
    }

    fn words(&mut self) -> Option<String> {
        let count = self.two()?;
        let flags = self.byte()?;
        let looks = if flags & 8 != 0 { usize::from(self.two()?) * 4 } else { 0 };
        let more = if flags & 4 != 0 { self.four()? as usize } else { 0 };
        let mut is_wide = flags & 1 != 0;
        let mut letters = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            // A new record says again how wide its letters are.
            if self.at >= self.pieces.get(self.piece)?.len() {
                is_wide = self.byte()? & 1 != 0;
            }
            letters.push(if is_wide { self.two()? } else { u16::from(self.byte()?) });
        }
        for _ in 0..looks + more {
            self.byte()?;
        }
        Some(String::from_utf16_lossy(&letters))
    }
}

struct Names {
    sheets: Vec<String>,
    /// For each mention: whether it is in this file, and its first and last sheet.
    mentions: Vec<(bool, i16, i16)>,
    books: Vec<bool>,
    names: Vec<String>,
    /// Functions that came with other programs.
    others: Vec<String>,
}

impl Names {
    fn sheet(&self, mention: u16) -> Option<String> {
        let (is_here, first, last) = *self.mentions.get(usize::from(mention))?;
        let name = |at: i16| self.sheets.get(usize::try_from(at).ok()?);
        if !is_here {
            return None;
        }
        let (first_name, last_name) = (name(first)?, name(last)?);
        Some(if first == last { sheet_name(first_name) } else { format!("'{}:{}'", first_name.replace('\'', "''"), last_name.replace('\'', "''")) })
    }

    /// A sum in words. `at` is its box, which shared ones are counted from.
    fn sum(&self, code: &[u8], more: &[u8], at: Option<(u32, u32)>) -> Option<String> {
        // Each part with how tightly it holds together.
        let mut stack: Vec<(String, u8)> = Vec::new();
        let mut from = 0;
        let mut lists = more;
        let spot = |row: u16, column: u16| {
            let (row_moves, column_moves) = (column & 0x8000 != 0, column & 0x4000 != 0);
            let (mut row, mut column) = (u32::from(row), u32::from(column & 0xff));
            if let Some((own_row, own_column)) = at {
                if row_moves {
                    row = own_row.wrapping_add(row as u16 as i16 as u32) & 0xffff;
                }
                if column_moves {
                    column = own_column.wrapping_add(column as u8 as i8 as u32) & 0xff;
                }
            }
            (row, column, row_moves, column_moves)
        };
        let said = |(row, column, row_moves, column_moves): (u32, u32, bool, bool)| format!("{}{}{}{}", if column_moves { "" } else { "$" }, column_name(column), if row_moves { "" } else { "$" }, row + 1);
        let area = |own: &[u8]| {
            let (a, b) = (spot(two(own, 0), two(own, 4)), spot(two(own, 2), two(own, 6)));
            // Whole columns and rows have a shorter name.
            if a.0 == 0 && b.0 == 0xffff {
                format!("{}{}:{}{}", if a.3 { "" } else { "$" }, column_name(a.1), if b.3 { "" } else { "$" }, column_name(b.1))
            } else if a.1 == 0 && b.1 == 0xff {
                format!("{}{}:{}{}", if a.2 { "" } else { "$" }, a.0 + 1, if b.2 { "" } else { "$" }, b.0 + 1)
            } else {
                format!("{}:{}", said(a), said(b))
            }
        };
        while from < code.len() {
            let kind = code[from];
            let own = part(code, from + 1, code.len());
            let base = if kind >= 0x60 { kind - 0x40 } else if kind >= 0x40 { kind - 0x20 } else { kind };
            let mut size = 0;
            match base {
                0x03..=0x11 => {
                    let (sign, tight) = [("+", 3), ("-", 3), ("*", 4), ("/", 4), ("^", 5), ("&", 2), ("<", 1), ("<=", 1), ("=", 1), (">=", 1), (">", 1), ("<>", 1), (" ", 8), (",", 7), (":", 8)][usize::from(base) - 3];
                    let (right, left) = (stack.pop()?, stack.pop()?);
                    let held = |(text, own): (String, u8), least: u8| if own < least { format!("({text})") } else { text };
                    stack.push((format!("{}{sign}{}", held(left, tight), held(right, tight + 1)), tight));
                }
                0x12 | 0x13 => {
                    let (text, own) = stack.pop()?;
                    let text = if own < 6 { format!("({text})") } else { text };
                    stack.push((format!("{}{text}", if base == 0x12 { "+" } else { "-" }), 6));
                }
                0x14 => {
                    let (text, own) = stack.pop()?;
                    stack.push((if own < 7 { format!("({text})%") } else { format!("{text}%") }, 7));
                }
                0x15 => {
                    let (text, _) = stack.pop()?;
                    stack.push((format!("({text})"), 9));
                }
                0x16 => stack.push((String::new(), 9)),
                0x17 => {
                    let (text, used) = words(own, usize::from(*own.first()?), 1);
                    size = used;
                    stack.push((format!("\"{}\"", text.replace('"', "\"\"")), 9));
                }
                0x19 => {
                    let flags = *own.first()?;
                    size = 3;
                    if flags & 4 != 0 {
                        size += (usize::from(two(own, 1)) + 1) * 2;
                    }
                    if flags & 0x10 != 0 {
                        let (text, _) = stack.pop()?;
                        stack.push((format!("SUM({text})"), 9));
                    }
                }
                0x1c => {
                    size = 1;
                    stack.push((wrong(*own.first()?).name().into(), 9));
                }
                0x1d => {
                    size = 1;
                    stack.push((if *own.first()? != 0 { "TRUE" } else { "FALSE" }.into(), 9));
                }
                0x1e => {
                    size = 2;
                    stack.push((two(own, 0).to_string(), 9));
                }
                0x1f => {
                    size = 8;
                    stack.push((eight(own, 0).to_string(), 9));
                }
                0x20 => {
                    size = 7;
                    let (columns, rows) = (usize::from(*lists.first()?) + 1, usize::from(two(lists, 1)) + 1);
                    let mut used = 3;
                    let mut text = String::from("{");
                    for index in 0..columns * rows {
                        if index > 0 {
                            text.push(if index % columns == 0 { ';' } else { ',' });
                        }
                        let kind = *lists.get(used)?;
                        match kind {
                            2 => {
                                let (said, after) = words(lists, usize::from(two(lists, used + 1)), used + 3);
                                text.push_str(&format!("\"{}\"", said.replace('"', "\"\"")));
                                used = after;
                            }
                            kind => {
                                text.push_str(&match kind {
                                    1 => eight(lists, used + 1).to_string(),
                                    4 => if lists[used + 1] != 0 { "TRUE" } else { "FALSE" }.to_owned(),
                                    16 => wrong(*lists.get(used + 1)?).name().to_owned(),
                                    _ => String::new(),
                                });
                                used += 9;
                            }
                        }
                    }
                    text.push('}');
                    lists = part(lists, used, lists.len());
                    stack.push((text, 9));
                }
                0x21 | 0x22 => {
                    let (count, number) = if base == 0x21 { (None, two(own, 0)) } else { (Some(usize::from(own.first()? & 0x7f)), two(own, 1) & 0x7fff) };
                    size = if base == 0x21 { 2 } else { 3 };
                    if number == 255 {
                        // The name is the first of what it takes.
                        let list = stack.split_off(stack.len().checked_sub(count?)?);
                        let (name, rest) = list.split_first()?;
                        stack.push((format!("{}({})", name.0, rest.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(",")), 9));
                    } else {
                        let (_, name, usual) = FUNCTIONS.iter().find(|(own, ..)| *own == number)?;
                        let list = stack.split_off(stack.len().checked_sub(count.unwrap_or(usize::from(*usual)))?);
                        stack.push((format!("{name}({})", list.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(",")), 9));
                    }
                }
                0x23 => {
                    size = 4;
                    stack.push((self.names.get(usize::from(two(own, 0)).checked_sub(1)?)?.clone(), 9));
                }
                0x24 | 0x2c => {
                    size = 4;
                    stack.push((said(spot(two(own, 0), two(own, 2))), 9));
                }
                0x25 | 0x2d => {
                    size = 8;
                    stack.push((area(own), 9));
                }
                0x26..=0x28 => size = 6,
                0x29 | 0x2e | 0x2f => size = 2,
                0x2a => {
                    size = 4;
                    stack.push(("#REF!".into(), 9));
                }
                0x2b => {
                    size = 8;
                    stack.push(("#REF!".into(), 9));
                }
                0x39 => {
                    size = 6;
                    let name = self.others.get(usize::from(two(own, 2)).checked_sub(1)?)?;
                    stack.push((name.clone(), 9));
                }
                0x3a => {
                    size = 6;
                    stack.push((format!("{}!{}", self.sheet(two(own, 0))?, said(spot(two(own, 2), two(own, 4)))), 9));
                }
                0x3b => {
                    size = 10;
                    stack.push((format!("{}!{}", self.sheet(two(own, 0))?, area(part(own, 2, 8))), 9));
                }
                0x3c => {
                    size = 6;
                    stack.push(("#REF!".into(), 9));
                }
                0x3d => {
                    size = 10;
                    stack.push(("#REF!".into(), 9));
                }
                _ => return None,
            }
            from += 1 + size;
        }
        let (text, _) = stack.pop()?;
        (stack.is_empty() && !text.is_empty()).then_some(text)
    }
}

struct Records<'a>(&'a [u8]);

impl<'a> Iterator for Records<'a> {
    type Item = (u16, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.len() < 4 {
            return None;
        }
        let own = part(self.0, 4, usize::from(two(self.0, 2)));
        let kind = two(self.0, 0);
        self.0 = &self.0[4 + own.len()..];
        Some((kind, own))
    }
}

pub fn read(pots: &Pots) -> Result<Pack, Trouble> {
    let whole = pots.get("Workbook");
    if two(whole, 0) != 0x0809 || two(whole, 4) != 0x0600 {
        return Err(Trouble::Other);
    }
    let mut names = Names { sheets: Vec::new(), mentions: Vec::new(), books: Vec::new(), names: Vec::new(), others: Vec::new() };
    let (mut sheets, mut fonts, mut formats, mut styles, mut said) = (Vec::new(), Vec::<Look>::new(), HashMap::new(), Vec::new(), Vec::new());
    let mut colours = COLOURS.map(|colour| [(colour >> 16) as u8, (colour >> 8) as u8, colour as u8]);
    let mut font_colours = Vec::new();
    let mut defined = Vec::new();
    let mut from_1904 = false;
    let mut records = Records(whole).peekable();
    while let Some((kind, own)) = records.next() {
        match kind {
            0x000a => break,
            // A password.
            0x002f => return Err(Trouble::Locked),
            0x0022 => from_1904 = two(own, 0) == 1,
            0x0085 => {
                let (name, _) = words(own, usize::from(own.get(6).copied().unwrap_or(0)), 7);
                sheets.push((four(own, 0) as usize, own.get(4).is_some_and(|hidden| hidden & 3 != 0), own.get(5).copied().unwrap_or(0), name.clone()));
                names.sheets.push(name);
            }
            0x0031 => {
                let flags = two(own, 2);
                let (name, _) = words(own, usize::from(own.get(14).copied().unwrap_or(0)), 15);
                font_colours.push(two(own, 4));
                fonts.push(Look { font: name.into(), size: f64::from(two(own, 0)) / 20.0, bold: two(own, 6) >= 600, italic: flags & 2 != 0, strike: flags & 8 != 0, underline: own.get(10).is_some_and(|line| *line != 0), ..Look::default() });
            }
            0x041e => {
                formats.insert(two(own, 0), words(own, usize::from(two(own, 2)), 4).0);
            }
            0x0092 => {
                for (slot, own) in colours.iter_mut().zip(part(own, 2, own.len()).chunks_exact(4)) {
                    *slot = [own[0], own[1], own[2]];
                }
            }
            0x00e0 => styles.push(own.to_vec()),
            0x00fc => {
                let mut pieces = vec![own];
                while let Some((_, more)) = records.next_if(|(kind, _)| *kind == 0x003c) {
                    pieces.push(more);
                }
                let mut pieces = Pieces { pieces, piece: 0, at: 0 };
                let _ = pieces.four();
                let count = pieces.four().unwrap_or(0);
                for _ in 0..count {
                    let Some(words) = pieces.words() else { break };
                    said.push(words);
                }
            }
            0x01ae => names.books.push(own.len() >= 4 && two(own, 2) == 0x0401),
            0x0017 => names.mentions = part(own, 2, own.len()).as_chunks::<6>().0.iter().map(|own| (names.books.get(usize::from(two(own, 0))).copied().unwrap_or(false), two(own, 2) as i16, two(own, 4) as i16)).collect(),
            0x0023 => names.others.push(words(own, usize::from(own.get(6).copied().unwrap_or(0)), 7).0.trim_start_matches("_xlfn.").to_owned()),
            0x0018 => {
                let flags = two(own, 0);
                let (name, used) = words(own, usize::from(own.get(3).copied().unwrap_or(0)), 14);
                // Some have only a number instead of a name, such as what is printed.
                names.names.push(if flags & 0x20 != 0 { format!("_xlnm.{}", name.chars().next().map_or(0, |c| c as u32)) } else { name });
                defined.push((names.names.len() - 1, flags & 0x21 == 0 && two(own, 8) == 0, part(own, used, usize::from(two(own, 4))).to_vec()));
            }
            _ => {}
        }
    }
    let colour_of = |number: u16| -> Option<Colour> {
        match number {
            0..=7 => colours.get(usize::from(number)).copied(),
            8..=63 => colours.get(usize::from(number) - 8).copied(),
            _ => None,
        }
    };
    for (font, colour) in fonts.iter_mut().zip(font_colours) {
        font.colour = colour_of(colour).unwrap_or_default();
    }
    // There is no fifth font. Those after it are counted as if there was.
    let font_of = |number: u16| fonts.get(usize::from(if number > 4 { number - 1 } else { number })).cloned().unwrap_or_default();
    let looks: Vec<BoxLook> = styles
        .iter()
        .map(|own| {
            let (lines, sides, tops) = (two(own, 10), four(own, 10), four(own, 14));
            let edge = |kind: u32, colour: u32| {
                let width = match kind & 0xf {
                    0 => return None,
                    2 | 8 | 10 | 12 => 1.5,
                    5 | 6 => 2.5,
                    _ => 0.75,
                };
                Some(Edge { width, colour: colour_of((colour & 0x7f) as u16).unwrap_or_default(), dash: matches!(kind & 0xf, 3 | 4 | 8..=13) })
            };
            let lines = u32::from(lines);
            let format = two(own, 2);
            let pattern = tops >> 26 & 0x3f;
            BoxLook {
                look: font_of(two(own, 0)),
                format: formats.get(&format).cloned().unwrap_or_else(|| crate::numbers::known(u32::from(format)).to_owned()),
                align: match own.get(6).map_or(0, |align| align & 7) {
                    1 => Some(Align::Left),
                    2 | 6 => Some(Align::Middle),
                    3 => Some(Align::Right),
                    5 => Some(Align::Both),
                    _ => None,
                },
                high: match own.get(6).map_or(2, |align| align >> 4 & 7) {
                    0 => 2,
                    1 => 1,
                    _ => 0,
                },
                wrap: own.get(6).is_some_and(|align| align & 8 != 0),
                behind: match pattern {
                    0 => None,
                    1 => colour_of(two(own, 18) & 0x7f),
                    _ => colour_of(two(own, 18) >> 7 & 0x7f),
                },
                edges: [edge(lines >> 8, tops), edge(lines >> 12, tops >> 7), edge(lines, sides >> 16), edge(lines >> 4, sides >> 23)],
            }
        })
        .collect();
    let moved = |value: f64, look: usize| if from_1904 && crate::numbers::is_date(looks.get(look).map_or("", |look| &look.format)) { value + 1462.0 } else { value };
    let mut pages = Vec::new();
    for (at, hidden, kind, name) in &sheets {
        // Only sheets with boxes, and not those that are one large chart.
        let mut page = Page { name: name.clone(), hidden: *hidden || *kind != 0, ..Page::default() };
        let mut deep = 0;
        let mut waiting: Option<(u32, u32)> = None;
        let mut shared: HashMap<(u32, u32), Vec<u8>> = HashMap::new();
        let mut last = (0, 0);
        let mut unknown: Vec<((u32, u32), (u32, u32))> = Vec::new();
        for (kind, own) in Records(part(whole, *at, whole.len())) {
            match kind {
                0x0809 => deep += 1,
                0x000a => {
                    deep -= 1;
                    if deep <= 0 {
                        break;
                    }
                }
                // What is inside of a chart.
                _ if deep > 1 => continue,
                _ => {}
            }
            let spot = (u32::from(two(own, 0)), u32::from(two(own, 2)));
            let look = usize::from(two(own, 4));
            let mut put = |spot: (u32, u32), value: Value, look: usize| {
                page.boxes.insert(spot, Filled { value, sum: None, look: look.min(looks.len().saturating_sub(1)) });
            };
            match kind {
                0x00fd => put(spot, Value::Text(said.get(four(own, 6) as usize).cloned().unwrap_or_default().into()), look),
                0x0204 => put(spot, Value::Text(words(own, usize::from(two(own, 6)), 8).0.into()), look),
                0x0203 => put(spot, Value::Number(moved(eight(own, 6), look)), look),
                0x027e => put(spot, Value::Number(moved(short_number(four(own, 6)), look)), look),
                0x00bd => {
                    for (index, own) in part(own, 4, own.len().saturating_sub(6)).as_chunks::<6>().0.iter().enumerate() {
                        let look = usize::from(two(own, 0));
                        put((spot.0, spot.1 + index as u32), Value::Number(moved(short_number(four(own, 2)), look)), look);
                    }
                }
                0x0201 => put(spot, Value::Empty, look),
                0x00be => {
                    for (index, own) in part(own, 4, own.len().saturating_sub(6)).as_chunks::<2>().0.iter().enumerate() {
                        put((spot.0, spot.1 + index as u32), Value::Empty, usize::from(two(own, 0)));
                    }
                }
                0x0205 => {
                    let code = own.get(6).copied().unwrap_or(0);
                    put(spot, if own.get(7) == Some(&1) { Value::Error(wrong(code)) } else { Value::Is(code != 0) }, look);
                }
                0x0006 => {
                    let value = if two(own, 12) == 0xffff {
                        match own.get(6) {
                            Some(0) => {
                                waiting = Some(spot);
                                Value::Empty
                            }
                            Some(1) => Value::Is(own.get(8).is_some_and(|is| *is != 0)),
                            Some(2) => Value::Error(wrong(own.get(8).copied().unwrap_or(0))),
                            _ => Value::Text("".into()),
                        }
                    } else {
                        Value::Number(moved(eight(own, 6), look))
                    };
                    put(spot, value, look);
                    last = spot;
                    let length = usize::from(two(own, 20));
                    let code = part(own, 22, length);
                    // One that is said for many boxes at once comes after the first.
                    if code.first() == Some(&1) {
                        unknown.push((spot, (u32::from(two(code, 1)), u32::from(two(code, 3)))));
                    } else if let Some(filled) = page.boxes.get_mut(&spot) {
                        filled.sum = names.sum(code, part(own, 22 + length, own.len()), None);
                    }
                }
                0x0207 => {
                    if let Some(filled) = waiting.take().and_then(|spot| page.boxes.get_mut(&spot)) {
                        filled.value = Value::Text(words(own, usize::from(two(own, 0)), 2).0.into());
                    }
                }
                0x04bc => {
                    shared.insert(last, part(own, 10, usize::from(two(own, 8))).to_vec());
                }
                0x0221 => {
                    // Several answers at once. Only the first box has the sum.
                    let length = usize::from(two(own, 12));
                    unknown.retain(|(spot, _)| *spot != last);
                    if let (Some(sum), Some(filled)) = (names.sum(part(own, 14, length), part(own, 14 + length, own.len()), None), page.boxes.get_mut(&last)) {
                        filled.sum = Some(sum);
                    }
                }
                0x007d => {
                    let (first, last) = (u32::from(two(own, 0)), u32::from(two(own, 2)).min(255));
                    if first <= last {
                        page.columns.push((first, last, f64::from(two(own, 4)) / 256.0 * 7.0 * 0.75, two(own, 8) & 1 != 0));
                    }
                }
                0x0208 => {
                    let flags = two(own, 12);
                    if flags & 0x20 != 0 {
                        page.hidden_rows.push(spot.0);
                    }
                    if flags & 0x40 != 0 {
                        page.heights.insert(spot.0, f64::from(two(own, 6) & 0x7fff) / 20.0);
                    }
                }
                0x00e5 => page.joined.extend(part(own, 2, own.len()).as_chunks::<8>().0.iter().map(|own| [two(own, 0), two(own, 4), two(own, 2), two(own, 6)].map(u32::from))),
                _ => {}
            }
        }
        for (spot, first) in unknown {
            if let (Some(code), Some(filled)) = (shared.get(&first), page.boxes.get_mut(&spot)) {
                filled.sum = names.sum(code, &[], Some(spot));
            }
        }
        page.columns.sort_by_key(|column| column.0);
        if *kind == 0 {
            pages.push(page);
        }
    }
    let defined: Vec<(String, String)> = defined.iter().filter(|(_, is_plain, _)| *is_plain).filter_map(|(at, _, code)| Some((names.names[*at].clone(), names.sum(code, &[], None)?))).filter(|(name, _)| !name.starts_with("_xlnm")).collect();
    plain::book(&pages, &looks, &defined).ok_or(Trouble::Damaged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_put_in_words() {
        let names = Names { sheets: vec!["My sheet".into()], mentions: vec![(true, 0, 0)], books: vec![true], names: vec!["Rate".into()], others: Vec::new() };
        // (A1 + 2) * SUM(B$1:B3)
        let code = [0x44, 0, 0, 0, 0xc0, 0x1e, 2, 0, 0x03, 0x25, 0, 0, 2, 0, 1, 0x40, 1, 0xc0, 0x22, 1, 4, 0, 0x05];
        assert_eq!(names.sum(&code, &[], None).as_deref(), Some("(A1+2)*SUM(B$1:B3)"));
        assert_eq!(names.sum(&[0x3a, 0, 0, 4, 0, 2, 0], &[], None).as_deref(), Some("'My sheet'!$C$5"));
        assert_eq!((short_number(0x0000_00c9 << 2 | 3), short_number(5 << 2 | 2)), (2.01, 5.0));
    }
}
