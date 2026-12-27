//! Office files from before 2007 are like a small disk with files of its own.

use std::collections::HashMap;

pub struct Pots {
    pots: HashMap<String, Vec<u8>>,
}

pub fn two(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..at.saturating_add(2)).map_or(0, |two| u16::from_le_bytes([two[0], two[1]]))
}

pub fn four(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at.saturating_add(4)).map_or(0, |four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]))
}

pub fn eight(bytes: &[u8], at: usize) -> f64 {
    bytes.get(at..at.saturating_add(8)).and_then(|eight| eight.try_into().ok()).map_or(0.0, f64::from_le_bytes)
}

/// Part of some bytes, or as much of it as there is.
pub fn part(bytes: &[u8], from: usize, length: usize) -> &[u8] {
    let from = from.min(bytes.len());
    &bytes[from..from.saturating_add(length).min(bytes.len())]
}

/// Letters of two bytes each.
pub fn wide(bytes: &[u8]) -> String {
    String::from_utf16_lossy(&bytes.as_chunks::<2>().0.iter().map(|two| u16::from_le_bytes([two[0], two[1]])).collect::<Vec<_>>())
}

/// Letters of one byte each, as Windows in the west has them.
pub fn narrow(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| western(*byte)).collect()
}

pub fn western(byte: u8) -> char {
    const OTHERS: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
    if (0x80..0xa0).contains(&byte) { OTHERS[usize::from(byte - 0x80)] } else { char::from(byte) }
}

impl Pots {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let size = 1_usize.checked_shl(u32::from(two(bytes, 30))).filter(|size| (512..=4096).contains(size))?;
        let small = 1_usize.checked_shl(u32::from(two(bytes, 32))).filter(|small| (8..=size).contains(small))?;
        let block = |number: u32| part(bytes, (number as usize).saturating_add(1).saturating_mul(size), size);
        // Which block comes after which.
        let most = bytes.len() / size + 1;
        let mut tables: Vec<u32> = (0..109).map(|at| four(bytes, 76 + at * 4)).collect();
        let mut more = four(bytes, 68);
        while more < 0xffff_fff0 && tables.len() < most + 109 {
            let own = block(more);
            tables.extend((0..size / 4 - 1).map(|at| four(own, at * 4)));
            more = four(own, size - 4);
            if own.is_empty() {
                break;
            }
        }
        let numbers = |bytes: &[u8]| bytes.as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]])).collect::<Vec<_>>();
        let next: Vec<u32> = tables.iter().filter(|table| **table < 0xffff_fff0).flat_map(|table| numbers(block(*table))).collect();
        let follow = |first: u32, next: &[u32], get: &dyn Fn(u32) -> Vec<u8>| {
            let (mut all, mut at, mut count) = (Vec::new(), first, 0);
            while at < 0xffff_fff0 && count <= next.len() {
                all.extend(get(at));
                at = next.get(at as usize).copied().unwrap_or(u32::MAX);
                count += 1;
            }
            all
        };
        let large = |first: u32| follow(first, &next, &|at| block(at).to_vec());
        let names = large(four(bytes, 48));
        let next_small = numbers(&large(four(bytes, 60)));
        let store = large(four(&names, 116));
        let limit = four(bytes, 56);
        let mut pots = HashMap::new();
        // Only what is at the top. Things inside of a document can have files of the same name.
        let mut waiting = vec![four(&names, 76)];
        let mut seen = 0;
        while let Some(at) = waiting.pop() {
            let own = part(&names, (at as usize).saturating_mul(128), 128);
            if at >= 0xffff_fff0 || own.len() < 128 || seen > names.len() / 128 {
                continue;
            }
            seen += 1;
            waiting.extend([four(own, 68), four(own, 72)]);
            if own[66] == 2 {
                let length = four(own, 120);
                let mut bytes = if length < limit { follow(four(own, 116), &next_small, &|at| part(&store, at as usize * small, small).to_vec()) } else { large(four(own, 116)) };
                bytes.truncate(length as usize);
                pots.insert(wide(part(own, 0, usize::from(two(own, 64)).saturating_sub(2).min(62))), bytes);
            }
        }
        Some(Self { pots })
    }

    pub fn has(&self, name: &str) -> bool {
        self.pots.contains_key(name)
    }

    pub fn get(&self, name: &str) -> &[u8] {
        self.pots.get(name).map_or(&[], Vec::as_slice)
    }
}

/// The pictures in Office's own drawings. Those that only Windows can draw are left out.
pub fn picture(bytes: &[u8]) -> Option<Vec<u8>> {
    let (kind, own, length) = (two(bytes, 2), two(bytes, 0) >> 4, four(bytes, 4) as usize);
    let body = part(bytes, 8, length);
    // The name is there once or twice before the picture.
    let skip = match (kind, own) {
        (0xf01d, 0x46a | 0x6e2) | (0xf02a, _) => 17,
        (0xf01d, _) => 33,
        (0xf01e, 0x6e0) | (0xf01f, 0x7a8) => 17,
        (0xf01e | 0xf01f, _) => 33,
        (0xf007, _) => return picture(part(body, 36 + usize::from(*body.get(33)?), body.len())),
        _ => return None,
    };
    let body = body.get(skip..)?;
    if kind == 0xf01f {
        // A Windows bitmap without the start of its file.
        let colours = match two(body, 14) {
            bits @ (1 | 4 | 8) => if four(body, 32) > 0 { four(body, 32) } else { 1 << bits },
            _ => 0,
        };
        let mut whole = b"BM".to_vec();
        whole.extend((body.len() as u32 + 14).to_le_bytes());
        whole.extend([0; 4]);
        whole.extend((14 + four(body, 0) + colours * 4).to_le_bytes());
        whole.extend(body);
        return super::plain::as_png(&whole);
    }
    Some(body.to_vec())
}
