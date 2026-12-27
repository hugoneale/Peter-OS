//! Words inside an MP4 film. Windows plays such a film without ever saying that
//! there are words in it, so they are read from the file here.

use companion_core::player::{Line, plain};
use std::io::{Read, Seek, SeekFrom};

/// The part of a film that says where everything is. Real ones are far smaller.
const LARGEST_INDEX: u64 = 64_000_000;
const MOST_LINES: usize = 50_000;

/// One set of words, with the short name of its language.
pub struct Words {
    pub language: String,
    pub lines: Vec<Line>,
}

fn number(from: &[u8], at: usize) -> Option<u64> {
    from.get(at..at.checked_add(4)?).map(|part| u32::from_be_bytes(part.try_into().unwrap_or_default()).into())
}

fn large(from: &[u8], at: usize) -> Option<u64> {
    from.get(at..at.checked_add(8)?).map(|part| u64::from_be_bytes(part.try_into().unwrap_or_default()))
}

/// The boxes inside a box, each with its name.
fn boxes(mut from: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (size, head) = match number(from, 0)? {
            0 => (from.len(), 8),
            1 => (usize::try_from(large(from, 8)?).ok()?, 16),
            size => (size as usize, 8),
        };
        let (name, inside) = (from.get(4..8)?, from.get(head..size)?);
        from = &from[size..];
        Some((name, inside))
    })
}

/// The box at the end of these names, one inside the other.
fn find<'a>(from: &'a [u8], names: &[&[u8; 4]]) -> Option<&'a [u8]> {
    names.iter().try_fold(from, |from, name| boxes(from).find(|(this, _)| this == name).map(|(_, inside)| inside))
}

/// Everything in a film's index, which is at its start or its end.
fn index(film: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let end = film.seek(SeekFrom::End(0)).ok()?;
    let mut at = 0u64;
    while at < end {
        film.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0; 16];
        film.read_exact(&mut head[..8]).ok()?;
        let (size, long) = match number(&head, 0)? {
            0 => (end - at, 8),
            1 => {
                film.read_exact(&mut head[8..]).ok()?;
                (large(&head, 8)?, 16)
            }
            size => (size, 8),
        };
        if size < long {
            return None;
        }
        if &head[4..8] == b"moov" {
            let mut all = Vec::new();
            film.take((size - long).min(LARGEST_INDEX)).read_to_end(&mut all).ok()?;
            return Some(all);
        }
        at = at.checked_add(size)?;
    }
    None
}

/// All the words inside this film. None at all if it is another kind of file.
pub fn words(film: &mut (impl Read + Seek)) -> Vec<Words> {
    let Some(index) = index(film) else { return Vec::new() };
    let clock = find(&index, &[b"mvhd"]).and_then(|head| number(head, if head.first() == Some(&1) { 20 } else { 12 })).unwrap_or(1000);
    boxes(&index).filter(|(name, _)| name == b"trak").filter_map(|(_, track)| one(film, track, clock)).filter(|words| !words.lines.is_empty()).collect()
}

fn one(film: &mut (impl Read + Seek), track: &[u8], clock: u64) -> Option<Words> {
    let media = find(track, &[b"mdia"])?;
    let kind = find(media, &[b"hdlr"])?.get(8..12)?;
    let table = find(media, &[b"minf", b"stbl"])?;
    let written = find(table, &[b"stsd"])?.get(12..16)?;
    if ![b"sbtl", b"text"].iter().any(|text| kind == *text) || ![b"tx3g", b"text"].iter().any(|text| written == *text) {
        return None;
    }
    let head = find(media, &[b"mdhd"])?;
    let at = if head.first() == Some(&1) { 20 } else { 12 };
    let ticks = number(head, at)?.max(1) as f64;
    let letters = head.get(at + if at == 20 { 12 } else { 8 }..)?;
    let packed = u16::from_be_bytes([*letters.first()?, *letters.get(1)?]);
    let language = [10, 5, 0].iter().map(|by| ((packed >> by & 31) as u8 + 0x60) as char).collect();
    let shift = moved(track, clock, ticks);

    let mut lines = Vec::new();
    let mut now = 0u64;
    for ((place, size), long) in places(table)?.into_iter().zip(lengths(table)?) {
        let from = now;
        now = now.checked_add(long)?;
        if let Some(text) = said(film, place, size) {
            lines.push(Line { from: from as f64 / ticks + shift, until: now as f64 / ticks + shift, text });
        }
    }
    Some(Words { language, lines })
}

/// How much later the words come than they say themselves, in seconds.
fn moved(track: &[u8], clock: u64, ticks: f64) -> f64 {
    let Some(list) = find(track, &[b"edts", b"elst"]) else { return 0.0 };
    let wide = list.first() == Some(&1);
    let mut shift = 0.0;
    for index in 0..number(list, 4).unwrap_or_default().min(2) as usize {
        let (long, start) = if wide {
            let at = 8 + index * 20;
            (large(list, at), large(list, at + 8).map(|start| start as i64))
        } else {
            let at = 8 + index * 12;
            (number(list, at), number(list, at + 4).map(|start| i64::from(start as u32 as i32)))
        };
        match (long, start) {
            // Nothing at all for a while.
            (Some(long), Some(-1)) => shift += long as f64 / clock.max(1) as f64,
            (_, Some(start)) => return shift - start as f64 / ticks,
            _ => break,
        }
    }
    shift
}

/// How long each piece is there for.
fn lengths(table: &[u8]) -> Option<Vec<u64>> {
    let times = find(table, &[b"stts"])?;
    let mut all = Vec::new();
    for index in 0..number(times, 4)? as usize {
        let (Some(count), Some(long)) = (number(times, 8 + index * 8), number(times, 12 + index * 8)) else { break };
        all.extend(std::iter::repeat_n(long, (count as usize).min(MOST_LINES - all.len())));
        if all.len() >= MOST_LINES {
            break;
        }
    }
    Some(all)
}

/// Where each piece is in the file, and its size.
fn places(table: &[u8]) -> Option<Vec<(u64, u64)>> {
    let sizes = find(table, &[b"stsz"])?;
    let (same, count) = (number(sizes, 4)?, (number(sizes, 8)? as usize).min(MOST_LINES));
    let size = |piece: usize| if same > 0 { Some(same) } else { number(sizes, 12 + piece * 4) };
    let (short, long) = (find(table, &[b"stco"]), find(table, &[b"co64"]));
    let start = |chunk: usize| match (short, long) {
        (Some(all), _) => number(all, 8 + chunk * 4),
        (_, Some(all)) => large(all, 8 + chunk * 8),
        _ => None,
    };
    let groups = find(table, &[b"stsc"])?;
    let group = |index: usize| Some((number(groups, 8 + index * 12)?.checked_sub(1)? as usize, number(groups, 12 + index * 12)?));
    let (mut all, mut index, mut chunk) = (Vec::new(), 0, 0);
    while all.len() < count {
        let Some(mut at) = start(chunk) else { break };
        while group(index + 1).is_some_and(|(first, _)| first <= chunk) {
            index += 1;
        }
        for _ in 0..group(index)?.1 {
            let Some(size) = size(all.len()).filter(|_| all.len() < count) else { break };
            all.push((at, size));
            at = at.checked_add(size)?;
        }
        chunk += 1;
    }
    Some(all)
}

/// The words of one piece: how many bytes, and then the words themselves.
fn said(film: &mut (impl Read + Seek), place: u64, size: u64) -> Option<String> {
    if !(3..=65_535).contains(&size) {
        return None;
    }
    film.seek(SeekFrom::Start(place)).ok()?;
    let mut piece = vec![0; size as usize];
    film.read_exact(&mut piece).ok()?;
    let long = usize::from(u16::from_be_bytes([piece[0], piece[1]]));
    let text = piece.get(2..2 + long)?;
    let text = match text {
        [0xfe, 0xff, wide @ ..] => String::from_utf16_lossy(&wide.as_chunks::<2>().0.iter().map(|two| u16::from_be_bytes(*two)).collect::<Vec<_>>()),
        _ => String::from_utf8_lossy(text).into_owned(),
    };
    let text = plain(&text).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const FILM: &[u8] = include_bytes!("../../tests/files/garden.mp4");

    #[test]
    fn words_are_found_with_their_language_and_time() {
        let found = words(&mut Cursor::new(FILM));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].language, "eng");
        let line = &found[0].lines[0];
        assert_eq!(line.text, "Inside the film.");
        assert!(line.from >= 0.0 && line.until > line.from && line.until <= 12.0, "{line:?}");
    }

    #[test]
    fn a_damaged_film_is_only_a_film_without_words() {
        assert!(words(&mut Cursor::new(b"Dear Margaret, this is not a film.")).is_empty());
        for end in (0..FILM.len()).step_by(997) {
            words(&mut Cursor::new(&FILM[..end]));
        }
        // Every byte of the index in turn is made as large as it can be.
        let start = FILM.windows(4).position(|name| name == b"moov").unwrap();
        for at in (start..FILM.len()).step_by(7) {
            let mut film = FILM.to_vec();
            film[at] = 0xff;
            words(&mut Cursor::new(film));
        }
    }
}
