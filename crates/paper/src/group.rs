//! PDFium gives one character at a time, and where it is. This puts them back
//! together into words, lines and blocks in the order they are read, and writes
//! them down as `pdftotext -bbox-layout` does, so both systems are read alike.

use std::fmt::Write;

/// Left, top, right and bottom, measured from the top left of the page.
pub type Place = [f32; 4];

pub struct Char {
    pub c: char,
    pub at: Place,
    /// Which way the writing goes, in quarter turns to the right.
    pub turn: u8,
}

struct Word {
    text: String,
    at: Place,
}

struct Line {
    words: Vec<Word>,
    at: Place,
}

struct Block {
    lines: Vec<Line>,
    at: Place,
}

/// Turns a place so that writing that goes this way reads from left to right.
fn upright([left, top, right, bottom]: Place, turn: u8) -> Place {
    match turn % 4 {
        1 => [top, -right, bottom, -left],
        2 => [-right, -bottom, -left, -top],
        3 => [-bottom, left, -top, right],
        _ => [left, top, right, bottom],
    }
}

fn around(a: Place, b: Place) -> Place {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn tall(at: Place) -> f32 {
    at[3] - at[1]
}

/// Whether two things are beside each other, and not one above the other.
fn level(a: Place, b: Place) -> bool {
    a[3].min(b[3]) - a[1].max(b[1]) > tall(a).min(tall(b)) * 0.5
}

/// Characters come nearly in the order they are read. A space, a gap or a jump
/// ends a word.
fn words(chars: impl Iterator<Item = (char, Place)>) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut before: Option<Place> = None;
    for (c, at) in chars {
        if c.is_whitespace() || c.is_control() {
            before = None;
            continue;
        }
        let joins = before.is_some_and(|last| level(last, at) && at[0] - last[2] < tall(at) * 0.16 && at[0] > last[0] - tall(at) * 0.5);
        match words.last_mut().filter(|_| joins) {
            Some(word) => {
                word.text.push(c);
                word.at = around(word.at, at);
            }
            None => words.push(Word { text: c.into(), at }),
        }
        before = Some(at);
    }
    words
}

/// The widest part of a strip that no word of this row covers.
fn clear((from, to): (f32, f32), row: &[Word]) -> (f32, f32) {
    let (mut start, mut widest) = (from, (from, from));
    for word in row.iter().filter(|word| word.at[2] > from && word.at[0] < to) {
        if word.at[0] - start > widest.1 - widest.0 {
            widest = (start, word.at[0]);
        }
        start = start.max(word.at[2]);
    }
    if to - start > widest.1 - widest.0 { (start, to) } else { widest }
}

/// Whether a gap in one row is part of the space between two columns. Justified
/// writing has wide gaps too, but they don't stay in one place row after row.
fn gutter(rows: &[Vec<Word>], at: usize, mut strip: (f32, f32), least: f32) -> bool {
    let mut both = 1;
    let up: Box<dyn Iterator<Item = &Vec<Word>>> = Box::new(rows[..at].iter().rev());
    for side in [up, Box::new(rows[at + 1..].iter())] {
        for row in side {
            let left_over = clear(strip, row);
            if both >= 3 || left_over.1 - left_over.0 < least {
                break;
            }
            strip = left_over;
            both += usize::from(row.iter().any(|word| word.at[2] <= strip.0) && row.iter().any(|word| word.at[0] >= strip.1));
        }
    }
    both >= 3
}

/// Words level with each other make a line. A very wide gap, or the space between
/// two columns, starts another.
fn lines(mut words: Vec<Word>) -> Vec<Line> {
    words.sort_by(|a, b| (a.at[1] + a.at[3]).total_cmp(&(b.at[1] + b.at[3])));
    let mut rows: Vec<Vec<Word>> = Vec::new();
    for word in words {
        match rows.last_mut().filter(|row| level(row[0].at, word.at)) {
            Some(row) => row.push(word),
            None => rows.push(vec![word]),
        }
    }
    rows.iter_mut().for_each(|row| row.sort_by(|a, b| a.at[0].total_cmp(&b.at[0])));
    let breaks: Vec<Vec<bool>> = rows
        .iter()
        .enumerate()
        .map(|(number, row)| {
            let split = |pair: &[Word]| {
                let (gap, high) = (pair[1].at[0] - pair[0].at[2], tall(pair[0].at).max(tall(pair[1].at)));
                gap > high * 5.0 || gap > high * 0.9 && gutter(&rows, number, (pair[0].at[2], pair[1].at[0]), high * 0.7)
            };
            row.windows(2).map(split).collect()
        })
        .collect();
    let mut lines: Vec<Line> = Vec::new();
    for (row, breaks) in rows.into_iter().zip(breaks) {
        for (index, word) in row.into_iter().enumerate() {
            match lines.last_mut().filter(|_| index > 0 && !breaks[index - 1]) {
                Some(line) => {
                    line.at = around(line.at, word.at);
                    line.words.push(word);
                }
                None => lines.push(Line { at: word.at, words: vec![word] }),
            }
        }
    }
    lines
}

/// The space above `lower`, as a part of its height, if it could follow `upper`.
fn gap(upper: Place, lower: Place) -> Option<f32> {
    let gap = (lower[1] - upper[3]) / tall(lower).max(1.0);
    let alike = (tall(upper) - tall(lower)).abs() < tall(lower) * 0.2;
    // Mostly under it, and not just touching the end of a wider line.
    let under = upper[2].min(lower[2]) - upper[0].max(lower[0]) > (upper[2] - upper[0]).min(lower[2] - lower[0]) * 0.5;
    (alike && under && lower[1] > upper[1] && gap > -0.5).then_some(gap)
}

/// Lines that follow each other closely make a block.
fn blocks(mut lines: Vec<Line>) -> Vec<Block> {
    lines.sort_by(|a, b| a.at[1].total_cmp(&b.at[1]).then(a.at[0].total_cmp(&b.at[0])));
    // How far apart lines usually are here, so that double spacing holds together.
    let mut gaps: Vec<f32> = lines.iter().enumerate().filter_map(|(index, line)| lines[index + 1..].iter().find_map(|next| gap(line.at, next.at))).collect();
    gaps.sort_by(f32::total_cmp);
    let most = (gaps.get(gaps.len() / 2).copied().unwrap_or(0.0) * 1.3 + 0.1).clamp(0.3, 1.2);
    let mut blocks: Vec<Block> = Vec::new();
    for line in lines {
        let above = blocks.iter_mut().filter_map(|block| gap(block.lines.last()?.at, line.at).filter(|gap| *gap <= most).map(|gap| (gap, block)));
        match above.min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((_, block)) => {
                block.at = around(block.at, line.at);
                block.lines.push(line);
            }
            None => blocks.push(Block { at: line.at, lines: vec![line] }),
        }
    }
    blocks
}

/// Splits where a clear strip goes all the way across (`side` 1) or down (0).
fn split(mut blocks: Vec<Block>, side: usize) -> Vec<Vec<Block>> {
    blocks.sort_by(|a, b| a.at[side].total_cmp(&b.at[side]));
    let mut parts: Vec<Vec<Block>> = Vec::new();
    let mut end = f32::MIN;
    for block in blocks {
        let clear = block.at[side] > end;
        end = end.max(block.at[side + 2]);
        match parts.last_mut().filter(|_| !clear) {
            Some(part) => part.push(block),
            None => parts.push(vec![block]),
        }
    }
    parts
}

fn has_gutter<'a>(blocks: impl Iterator<Item = &'a Block>) -> bool {
    let mut across: Vec<(f32, f32)> = blocks.map(|block| (block.at[0], block.at[2])).collect();
    across.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut end = f32::MAX;
    across.into_iter().any(|(left, right)| {
        let clear = left > end;
        end = if end == f32::MAX { right } else { end.max(right) };
        clear
    })
}

fn lines_in(column: &[Block]) -> impl Iterator<Item = &Line> {
    column.iter().flat_map(|block| &block.lines)
}

/// A column of amounts, dates and the like, which is read across, not down.
fn figures(column: &[Block]) -> bool {
    let letters = || lines_in(column).flat_map(|line| &line.words).flat_map(|word| word.text.chars());
    letters().filter(char::is_ascii_digit).count() * 5 > letters().count()
}

/// Writing that is meant to be read down: wide enough for sentences, mostly not
/// numbers, and with a paragraph of more than one line in it.
fn prose(column: &[Block]) -> bool {
    !figures(column) && column.iter().any(|block| block.lines.len() > 1 && block.at[2] - block.at[0] > tall(block.lines[0].at) * 9.0)
}

/// A table has three columns or more, a narrow one, or one of figures.
fn is_table(columns: &[Vec<Block>]) -> bool {
    let narrow = |column: &Vec<Block>| lines_in(column).all(|line| line.at[2] - line.at[0] < tall(line.at) * 5.0);
    columns.len() > 2 || columns.len() == 2 && columns.iter().any(|column| narrow(column) || figures(column))
}

/// Down one column and then down the next, with anything that goes across them
/// read where it comes. A table is read row by row.
fn in_order(blocks: Vec<Block>, into: &mut Vec<Block>) {
    if blocks.len() < 2 {
        into.extend(blocks);
        return;
    }
    let columns = split(blocks, 0);
    if columns.len() > 1 && columns.iter().all(|column| prose(column)) {
        return columns.into_iter().for_each(|column| in_order(column, into));
    }
    let table = is_table(&columns);
    let mut bands: Vec<Vec<Block>> = Vec::new();
    for band in split(columns.into_iter().flatten().collect(), 1) {
        // Paragraphs that end level with each other must not mix two columns.
        match bands.last_mut().filter(|last| has_gutter(last.iter().chain(&band))) {
            Some(last) => last.extend(band),
            None => bands.push(band),
        }
    }
    if bands.len() > 1 {
        return bands.into_iter().for_each(|band| in_order(band, into));
    }
    let mut rest: Vec<Block> = bands.into_iter().flatten().collect();
    if table {
        into.extend(by_row(rest));
    } else {
        rest.sort_by(|a, b| a.at[1].total_cmp(&b.at[1]).then(a.at[0].total_cmp(&b.at[0])));
        into.extend(rest);
    }
}

/// Each cell by itself, from the top down and from left to right. A line with
/// nothing beside it goes on from the cell above it.
fn by_row(blocks: Vec<Block>) -> Vec<Block> {
    let words = blocks.into_iter().flat_map(|block| block.lines).flat_map(|line| line.words).collect();
    let mut all = lines(words).into_iter().peekable();
    let mut cells: Vec<Block> = Vec::new();
    while let Some(first) = all.next() {
        let mut row = vec![first];
        while let Some(line) = all.next_if(|line| level(row[0].at, line.at)) {
            row.push(line);
        }
        let alone = row.len() == 1;
        for line in row {
            let above = cells.iter_mut().rev().find(|cell| alone && cell.lines.last().is_some_and(|last| gap(last.at, line.at).is_some_and(|gap| gap < 0.3)));
            match above {
                Some(cell) => {
                    cell.at = around(cell.at, line.at);
                    cell.lines.push(line);
                }
                None => cells.push(Block { at: line.at, lines: vec![line] }),
            }
        }
    }
    cells
}

fn places([left, top, right, bottom]: Place) -> String {
    format!("xMin=\"{left:.3}\" yMin=\"{top:.3}\" xMax=\"{right:.3}\" yMax=\"{bottom:.3}\"")
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The page in the form that the `layout` module reads.
pub fn page(width: f32, height: f32, chars: &[Char]) -> String {
    let mut out = format!("<page width=\"{width:.3}\" height=\"{height:.3}\">\n");
    // Writing on its side is put together by itself.
    for turn in 0..4 {
        let these = chars.iter().filter(|c| c.turn % 4 == turn).map(|c| (c.c, upright(c.at, turn)));
        let mut ordered = Vec::new();
        in_order(blocks(lines(words(these))), &mut ordered);
        let back = |at| places(upright(at, 4 - turn));
        for block in ordered {
            out.push_str("<block>\n");
            for line in block.lines {
                let _ = writeln!(out, "<line {}>", back(line.at));
                for word in line.words {
                    let _ = writeln!(out, "<word {}>{}</word>", back(word.at), escaped(&word.text));
                }
                out.push_str("</line>\n");
            }
            out.push_str("</block>\n");
        }
    }
    out + "</page>\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writing 10 high, each letter 5 wide and each space 3.
    fn write(x: f32, y: f32, text: &str) -> Vec<Char> {
        let mut at = x;
        let mut one = |c: char| {
            let wide = if c == ' ' { 3.0 } else { 5.0 };
            at += wide;
            Char { c, at: [at - wide, y, at, y + 10.0], turn: 0 }
        };
        text.chars().map(&mut one).collect()
    }

    /// The words of each line, with a blank one after each block.
    fn read(chars: &[Char]) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let mut line = Vec::new();
        for row in page(600.0, 800.0, chars).lines() {
            if let Some((_, word)) = row.strip_suffix("</word>").and_then(|row| row.split_once('>')) {
                line.push(word.to_owned());
            } else if row == "</line>" {
                found.push(std::mem::take(&mut line).join(" "));
            } else if row == "</block>" {
                found.push(String::new());
            }
        }
        found
    }

    #[test]
    fn characters_make_words_lines_and_blocks() {
        // Drawn last first, and with no space between the two halves of the line.
        let mut chars = write(50.0, 80.0, "Fish & chips");
        chars.extend(write(73.0, 20.0, "Margaret,"));
        chars.extend(write(50.0, 20.0, "Dear"));
        chars.extend(write(50.0, 33.0, "how are you?"));
        assert_eq!(read(&chars), ["Dear Margaret,", "how are you?", "", "Fish &amp; chips", ""]);
    }

    #[test]
    fn two_columns_are_read_one_after_the_other() {
        let mut chars = write(50.0, 10.0, "A heading that goes right across both of the columns below it here");
        // Both have a new paragraph at the same height, and are drawn row by row.
        for (y, row) in [(40.0, "one"), (53.0, "two"), (90.0, "three"), (103.0, "four")] {
            chars.extend(write(50.0, y, &format!("left side of the page {row}")));
            chars.extend(write(190.0, y, &format!("right side of the page {row}")));
        }
        chars.extend(write(50.0, 140.0, "The end of the page, which also goes all the way across it"));
        let found: Vec<String> = read(&chars).into_iter().filter(|line| !line.is_empty()).collect();
        let sides = ["left", "right"].iter().flat_map(|side| ["one", "two", "three", "four"].map(|row| format!("{side} side of the page {row}")));
        assert_eq!(found[1..9], sides.collect::<Vec<_>>());
        assert!(found[0].starts_with("A heading") && found[9].starts_with("The end"), "{found:?}");
    }

    #[test]
    fn justified_writing_with_wide_gaps_stays_one_line() {
        let mut chars = write(50.0, 20.0, "one two three four five six");
        chars.extend(write(50.0, 33.0, "seven"));
        chars.extend(write(105.0, 33.0, "eight"));
        chars.extend(write(50.0, 46.0, "nine ten eleven twelve more"));
        assert_eq!(read(&chars), ["one two three four five six", "seven eight", "nine ten eleven twelve more", ""]);
    }

    #[test]
    fn a_table_is_read_row_by_row() {
        // Close together, so that each column looks like a paragraph.
        let mut chars = Vec::new();
        for (y, what, much) in [(20.0, "Gas for the month", "£12"), (33.0, "Water for the month", "£9")] {
            chars.extend(write(50.0, y, what));
            chars.extend(write(300.0, y, much));
        }
        chars.extend(write(50.0, 45.0, "and for the drain"));
        assert_eq!(read(&chars), ["Gas for the month", "", "£12", "", "Water for the month", "and for the drain", "", "£9", ""]);
    }

    #[test]
    fn writing_on_its_side_is_put_back() {
        // Reads from the bottom of the page upwards.
        let chars: Vec<Char> = "Up here".chars().enumerate().map(|(n, c)| Char { c, at: [10.0, 500.0 - 5.0 * (n as f32 + 1.0), 20.0, 500.0 - 5.0 * n as f32], turn: 3 }).collect();
        assert_eq!(read(&chars), ["Up here", ""]);
        assert!(page(600.0, 800.0, &chars).contains("<word xMin=\"10.000\" yMin=\"490.000\" xMax=\"20.000\" yMax=\"500.000\">Up</word>"));
        for turn in 0..4 {
            assert_eq!(upright(upright([1.0, 2.0, 3.0, 4.0], turn), 4 - turn), [1.0, 2.0, 3.0, 4.0]);
        }
    }
}
