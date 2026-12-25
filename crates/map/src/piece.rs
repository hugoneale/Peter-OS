//! Reads a vector tile. The rules are at <https://github.com/mapbox/vector-tile-spec>.
//! It comes from the internet, so nothing in it is trusted: every length is
//! checked, and anything that does not fit is left out.

use std::{collections::HashMap, io::Read};

/// More than any real piece has, so that a false one can't fill the memory.
const MOST_BYTES: u64 = 24_000_000;
const MOST_FEATURES: usize = 200_000;
const MOST_POINTS: usize = 3_000_000;

/// Only what is drawn or read out is kept.
const WANTED: [&str; 13] = ["water", "waterway", "landcover", "landuse", "park", "building", "aeroway", "transportation", "transportation_name", "place", "poi", "water_name", "housenumber"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Points,
    Lines,
    Areas,
}

#[derive(Debug)]
pub struct Feature {
    pub shape: Shape,
    /// From 0 to 1 across the piece. Some reaches a little over the edges.
    pub parts: Vec<Vec<[f32; 2]>>,
    /// The least and the most of each.
    pub around: [f32; 4],
    tags: Vec<(u32, u32)>,
}

#[derive(Debug, Default)]
pub struct Layer {
    pub features: Vec<Feature>,
    keys: HashMap<String, u32>,
    values: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Words(String),
    Number(f64),
}

/// One square of the world, ready to draw.
#[derive(Debug, Default)]
pub struct Piece {
    layers: HashMap<String, Layer>,
}

impl Piece {
    pub fn layer(&self, name: &str) -> Option<&Layer> {
        self.layers.get(name)
    }
}

impl Layer {
    fn value(&self, feature: &Feature, key: &str) -> Option<&Value> {
        let key = self.keys.get(key)?;
        let (_, value) = feature.tags.iter().find(|(known, _)| known == key)?;
        self.values.get(*value as usize)
    }

    pub fn words(&self, feature: &Feature, key: &str) -> Option<&str> {
        match self.value(feature, key)? {
            Value::Words(words) => Some(words),
            Value::Number(_) => None,
        }
    }

    pub fn number(&self, feature: &Feature, key: &str) -> Option<f64> {
        match self.value(feature, key)? {
            Value::Number(number) => Some(*number),
            Value::Words(_) => None,
        }
    }
}

/// `None` when it is not a piece of a map at all.
pub fn open(bytes: &[u8]) -> Option<Piece> {
    let mut larger = Vec::new();
    // Most are squeezed, whether or not the answer says so.
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        let read = flate2::read::MultiGzDecoder::new(bytes).take(MOST_BYTES + 1).read_to_end(&mut larger).ok()?;
        (read as u64 <= MOST_BYTES).then_some(&larger[..])?
    } else {
        bytes
    };
    let mut piece = Piece::default();
    let mut room = Room { features: MOST_FEATURES, points: MOST_POINTS };
    for field in Fields(bytes) {
        if let (3, Field::Bytes(layer)) = field?
            && let Some((name, layer)) = read_layer(layer, &mut room)?
        {
            piece.layers.insert(name, layer);
        }
    }
    Some(piece)
}

struct Room {
    features: usize,
    points: usize,
}

/// Protocol buffers: numbered fields, one after another.
struct Fields<'a>(&'a [u8]);

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Four([u8; 4]),
    Eight([u8; 8]),
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for shift in (0..64).step_by(7) {
        let (first, rest) = bytes.split_first()?;
        *bytes = rest;
        number |= u64::from(first & 0x7f) << shift;
        if first & 0x80 == 0 {
            return Some(number);
        }
    }
    None
}

impl<'a> Iterator for Fields<'a> {
    /// `None` inside when what is left can't be read.
    type Item = Option<(u64, Field<'a>)>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let field = self.read();
        if field.is_none() {
            self.0 = &[];
        }
        Some(field)
    }
}

impl<'a> Fields<'a> {
    fn read(&mut self) -> Option<(u64, Field<'a>)> {
        let key = varint(&mut self.0)?;
        let field = match key & 7 {
            0 => Field::Number(varint(&mut self.0)?),
            1 => Field::Eight(self.take(8)?.try_into().ok()?),
            2 => {
                let length = usize::try_from(varint(&mut self.0)?).ok()?;
                Field::Bytes(self.take(length)?)
            }
            5 => Field::Four(self.take(4)?.try_into().ok()?),
            _ => return None,
        };
        Some((key >> 3, field))
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (first, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(first)
    }
}

fn read_layer(bytes: &[u8], room: &mut Room) -> Option<Option<(String, Layer)>> {
    let mut name = "";
    let mut extent = 4096;
    for field in Fields(bytes) {
        match field? {
            (1, Field::Bytes(text)) => name = std::str::from_utf8(text).ok()?,
            (5, Field::Number(number)) => extent = number,
            _ => {}
        }
    }
    if !WANTED.contains(&name) || !(1..=65_536).contains(&extent) {
        return Some(None);
    }
    let mut layer = Layer::default();
    let mut keys = 0;
    for field in Fields(bytes) {
        match field? {
            (2, Field::Bytes(feature)) => {
                room.features = room.features.checked_sub(1)?;
                layer.features.extend(read_feature(feature, extent as f32, room)?);
            }
            (3, Field::Bytes(key)) => {
                layer.keys.insert(String::from_utf8_lossy(key).into_owned(), keys);
                keys += 1;
            }
            (4, Field::Bytes(value)) => layer.values.push(read_value(value)?),
            _ => {}
        }
    }
    Some(Some((name.to_owned(), layer)))
}

fn read_value(bytes: &[u8]) -> Option<Value> {
    let mut value = Value::Number(0.0);
    for field in Fields(bytes) {
        value = match field? {
            // What is written on the map is one short line.
            (1, Field::Bytes(text)) => Value::Words(String::from_utf8_lossy(text).chars().filter(|c| !c.is_control()).take(120).collect()),
            (2, Field::Four(bytes)) => Value::Number(f64::from(f32::from_le_bytes(bytes))),
            (3, Field::Eight(bytes)) => Value::Number(f64::from_le_bytes(bytes)),
            (6, Field::Number(number)) => Value::Number(zigzag(number) as f64),
            (4 | 5 | 7, Field::Number(number)) => Value::Number(number as i64 as f64),
            _ => value,
        };
    }
    Some(value)
}

fn zigzag(number: u64) -> i64 {
    (number >> 1) as i64 ^ -((number & 1) as i64)
}

/// `Some(None)` for a kind of shape that is not known.
fn read_feature(bytes: &[u8], extent: f32, room: &mut Room) -> Option<Option<Feature>> {
    let (mut shape, mut tags, mut parts) = (None, Vec::new(), &[][..]);
    for field in Fields(bytes) {
        match field? {
            (2, Field::Bytes(mut list)) => {
                while !list.is_empty() {
                    let pair = (varint(&mut list)?, varint(&mut list)?);
                    tags.push((u32::try_from(pair.0).ok()?, u32::try_from(pair.1).ok()?));
                }
            }
            (3, Field::Number(number)) => {
                shape = match number {
                    1 => Some(Shape::Points),
                    2 => Some(Shape::Lines),
                    3 => Some(Shape::Areas),
                    _ => None,
                }
            }
            (4, Field::Bytes(list)) => parts = list,
            _ => {}
        }
    }
    let Some(shape) = shape else { return Some(None) };
    let parts = read_shape(parts, extent, room)?;
    let mut around = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for [x, y] in parts.iter().flatten() {
        around = [around[0].min(*x), around[1].min(*y), around[2].max(*x), around[3].max(*y)];
    }
    Some((!parts.is_empty()).then_some(Feature { shape, parts, around, tags }))
}

/// A pen that is moved, draws, and closes a ring.
fn read_shape(mut list: &[u8], extent: f32, room: &mut Room) -> Option<Vec<Vec<[f32; 2]>>> {
    let mut parts: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut at = (0i64, 0i64);
    while !list.is_empty() {
        let command = varint(&mut list)?;
        let (what, count) = (command & 7, (command >> 3) as usize);
        match what {
            1 | 2 => {
                room.points = room.points.checked_sub(count)?;
                for _ in 0..count {
                    let (x, y) = (varint(&mut list)?, varint(&mut list)?);
                    at = (at.0.checked_add(zigzag(x))?, at.1.checked_add(zigzag(y))?);
                    let point = [at.0 as f32 / extent, at.1 as f32 / extent];
                    // Far outside, a line could never be drawn.
                    if !point.iter().all(|side| (-8.0..=9.0).contains(side)) {
                        return Some(Vec::new());
                    }
                    if what == 1 {
                        parts.push(vec![point]);
                    } else {
                        parts.last_mut()?.push(point);
                    }
                }
            }
            7 => {
                let ring = parts.last_mut()?;
                ring.push(*ring.first()?);
            }
            _ => return None,
        }
    }
    Some(parts)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn number(mut value: u64, out: &mut Vec<u8>) {
        while value >= 0x80 {
            out.push(value as u8 | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    fn field(id: u64, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        number(id << 3 | 2, &mut out);
        number(bytes.len() as u64, &mut out);
        out.extend(bytes);
        out
    }

    fn numbers(list: &[u64]) -> Vec<u8> {
        let mut out = Vec::new();
        list.iter().for_each(|value| number(*value, &mut out));
        out
    }

    /// One layer with one feature, as somebody else would write it.
    pub fn layer(name: &str, shape: u64, parts: &[u64], tags: &[(&str, &str)]) -> Vec<u8> {
        let ids: Vec<u64> = (0..tags.len() as u64).flat_map(|id| [id, id]).collect();
        let feature = [field(2, &numbers(&ids)), numbers(&[3 << 3, shape]), field(4, &numbers(parts))].concat();
        let mut out = [field(1, name.as_bytes()), field(2, &feature)].concat();
        for (key, value) in tags {
            out.extend(field(3, key.as_bytes()));
            out.extend(field(4, &field(1, value.as_bytes())));
        }
        out.extend(numbers(&[5 << 3, 4096]));
        field(3, &out)
    }

    #[test]
    fn a_piece_is_read() {
        // To 2048,2048, then 1024 to the right.
        let line = [1 << 3 | 1, 4096, 4096, 1 << 3 | 2, 2048, 0];
        let bytes = [layer("transportation_name", 2, &line, &[("name", "Mill Lane")]), layer("secrets", 2, &line, &[])].concat();
        for bytes in [bytes.clone(), squeezed(&bytes)] {
            let piece = open(&bytes).unwrap();
            assert!(piece.layer("secrets").is_none());
            let layer = piece.layer("transportation_name").unwrap();
            let feature = &layer.features[0];
            assert_eq!((feature.shape, &feature.parts[0]), (Shape::Lines, &vec![[0.5, 0.5], [0.75, 0.5]]));
            assert_eq!((layer.words(feature, "name"), layer.words(feature, "class")), (Some("Mill Lane"), None));
        }
    }

    fn squeezed(bytes: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut file = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        file.write_all(bytes).unwrap();
        file.finish().unwrap()
    }

    #[test]
    fn a_damaged_or_false_piece_does_no_harm() {
        let good = layer("water", 3, &[1 << 3 | 1, 0, 0, 2 << 3 | 2, 100, 0, 0, 100, 1 << 3 | 7], &[("class", "lake")]);
        assert_eq!(open(&good).unwrap().layer("water").unwrap().features[0].parts[0].len(), 4);
        for end in 0..good.len() {
            let _ = open(&good[..end]);
            for change in [0, 1, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[end] = change;
                let _ = open(&bad);
            }
        }
        assert!(open(b"<html>Not found</html>").is_none());
        // A line of billions of points, in four bytes.
        assert!(open(&layer("water", 2, &[1 << 3 | 1, 0, 0, 0xffff_fff0 | 2], &[])).is_none());
        // A drawing with no beginning.
        assert!(open(&layer("water", 2, &[1 << 3 | 2, 2, 2], &[])).is_none());
        assert!(open(&[]).unwrap().layer("water").is_none());
    }
}
