//! The letters documents are written in. Companion carries free ones with the same
//! widths as those of Word, so that lines and pages end in the same places on
//! every computer. Others are used if the computer has them.

use skrifa::{FontRef, GlyphId, MetadataProvider, instance::{LocationRef, Size}, outline::{DrawSettings, OutlinePen}};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    rc::Rc,
};
use tiny_skia::{Path, PathBuilder};

const PACKED: &[u8] = include_bytes!("../fonts/fonts.zip");

pub struct Face {
    font: FontRef<'static>,
    bytes: &'static [u8],
    index: u32,
    /// Compared with the size of the letters.
    pub ascent: f64,
    pub descent: f64,
    pub gap: f64,
    glyphs: RefCell<HashMap<char, Option<(u16, f64)>>>,
    paths: RefCell<HashMap<u16, Option<Rc<Path>>>>,
    pub(crate) masks: RefCell<HashMap<(u16, u32, u8), Rc<crate::canvas::Stamp>>>,
    print: OnceCell<Option<krilla::text::Font>>,
}

impl Face {
    fn new(bytes: Vec<u8>, index: u32) -> Option<Self> {
        // Each face is loaded once and used until the end.
        let bytes: &'static [u8] = bytes.leak();
        let font = FontRef::from_index(bytes, index).ok()?;
        let sizes = font.metrics(Size::new(1.0), LocationRef::default());
        Some(Self {
            font,
            bytes,
            index,
            ascent: f64::from(sizes.ascent),
            descent: f64::from(-sizes.descent),
            gap: f64::from(sizes.leading.max(0.0)),
            glyphs: RefCell::default(),
            paths: RefCell::default(),
            masks: RefCell::default(),
            print: OnceCell::new(),
        })
    }

    /// The shape for a letter, and how wide it is when letters are 1 tall.
    pub fn glyph(&self, letter: char) -> Option<(u16, f64)> {
        *self.glyphs.borrow_mut().entry(letter).or_insert_with(|| {
            let glyph = self.font.charmap().map(letter).filter(|glyph| glyph.to_u32() != 0)?;
            let wide = self.font.glyph_metrics(Size::new(1.0), LocationRef::default()).advance_width(glyph)?;
            Some((u16::try_from(glyph.to_u32()).ok()?, f64::from(wide)))
        })
    }

    /// The outline when letters are 1 tall, with down being larger.
    pub fn path(&self, glyph: u16) -> Option<Rc<Path>> {
        self.paths
            .borrow_mut()
            .entry(glyph)
            .or_insert_with(|| {
                let mut pen = Pen(PathBuilder::new());
                let outline = self.font.outline_glyphs().get(GlyphId::new(u32::from(glyph)))?;
                outline.draw(DrawSettings::unhinted(Size::new(1.0), LocationRef::default()), &mut pen).ok()?;
                pen.0.finish().map(Rc::new)
            })
            .clone()
    }

    pub fn print(&self) -> Option<krilla::text::Font> {
        self.print.get_or_init(|| krilla::text::Font::new(self.bytes.to_vec().into(), self.index)).clone()
    }
}

struct Pen(PathBuilder);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, -b, x, -y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, -b, c, -d, x, -y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// One that belongs to the computer.
struct Other {
    family: String,
    bold: bool,
    italic: bool,
    path: PathBuf,
    index: u32,
}

#[derive(Default)]
struct Shelf {
    /// By name, or by file for those of the computer.
    loaded: HashMap<String, Option<Rc<Face>>>,
    chosen: HashMap<(String, bool, bool), Rc<Face>>,
    spare: HashMap<char, Option<Rc<Face>>>,
    others: Option<Rc<Vec<Other>>>,
}

thread_local! {
    static SHELF: RefCell<Shelf> = RefCell::default();
}

/// Ours that has the same widths as this one, if it is a well-known one.
fn known(name: &str) -> Option<&'static str> {
    Some(match name {
        "arial" | "helvetica" | "liberation sans" | "arimo" | "helvetica neue" | "arial unicode ms" | "microsoft sans serif" | "sans-serif" | "nimbus sans" => "LiberationSans",
        "times new roman" | "times" | "liberation serif" | "tinos" | "serif" | "cg times" => "LiberationSerif",
        "courier new" | "courier" | "liberation mono" | "cousine" | "monospace" => "LiberationMono",
        "calibri" | "carlito" | "aptos" | "calibri light" | "aptos display" => "Carlito",
        "cambria" | "caladea" | "cambria math" => "Caladea",
        _ => return None,
    })
}

/// The nearest of ours to one that is not here.
fn near(name: &str) -> &'static str {
    let has = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
    if has(&["mono", "consol", "courier", "typewriter", "terminal"]) {
        "LiberationMono"
    } else if has(&["serif"]) && !has(&["sans"]) || has(&["roman", "georgia", "garamond", "palatino", "baskerville", "bookman", "antiqua", "schoolbook", "bodoni", "didot", "constantia", "perpetua", "goudy", "caslon", "minion"]) {
        "LiberationSerif"
    } else if has(&["segoe", "candara", "corbel", "gill", "light", "narrow", "condensed"]) {
        "Carlito"
    } else {
        "LiberationSans"
    }
}

fn own(name: &str) -> Option<Rc<Face>> {
    if let Some(face) = SHELF.with_borrow(|shelf| shelf.loaded.get(name).cloned()) {
        return face;
    }
    let mut bytes = Vec::new();
    let read = zip::ZipArchive::new(std::io::Cursor::new(PACKED)).ok().and_then(|mut all| all.by_name(&format!("{name}.ttf")).ok()?.read_to_end(&mut bytes).ok());
    let face = read.and_then(|_| Face::new(bytes, 0)).map(Rc::new);
    SHELF.with_borrow_mut(|shelf| shelf.loaded.insert(name.into(), face.clone()));
    face
}

fn from_computer(other: &Other) -> Option<Rc<Face>> {
    let name = format!("{}#{}", other.path.display(), other.index);
    if let Some(face) = SHELF.with_borrow(|shelf| shelf.loaded.get(&name).cloned()) {
        return face;
    }
    let small = std::fs::metadata(&other.path).is_ok_and(|about| about.len() < 60_000_000);
    let face = small.then(|| std::fs::read(&other.path).ok()).flatten().and_then(|bytes| Face::new(bytes, other.index)).map(Rc::new);
    SHELF.with_borrow_mut(|shelf| shelf.loaded.insert(name, face.clone()));
    face
}

fn styled(name: &str, bold: bool, italic: bool) -> String {
    format!("{name}-{}", match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "BoldItalic",
    })
}

pub fn face(name: &str, bold: bool, italic: bool) -> Rc<Face> {
    let key = (name.trim().to_lowercase(), bold, italic);
    if let Some(face) = SHELF.with_borrow(|shelf| shelf.chosen.get(&key).cloned()) {
        return face;
    }
    let ours = known(&key.0).map(|name| styled(name, bold, italic));
    let face = ours.and_then(|name| own(&name)).or_else(|| {
        let others = others();
        let same = others.iter().filter(|other| other.family == key.0);
        same.min_by_key(|other| u8::from(other.bold != bold) + u8::from(other.italic != italic)).and_then(from_computer)
    });
    let face = face.or_else(|| own(&styled(near(&key.0), bold, italic))).expect("the letters are part of the program");
    SHELF.with_borrow_mut(|shelf| shelf.chosen.insert(key, face.clone()));
    face
}

/// Another that has this letter, for one that `face` does not have.
pub fn spare(letter: char) -> Option<Rc<Face>> {
    if let Some(face) = SHELF.with_borrow(|shelf| shelf.spare.get(&letter).cloned()) {
        return face;
    }
    const LIKELY: [&str; 16] = [
        "segoe ui symbol", "segoe ui emoji", "segoe ui", "nirmala ui", "microsoft yahei", "yu gothic", "malgun gothic", "leelawadee ui", "noto sans", "noto sans arabic", "noto sans devanagari", "noto sans bengali", "noto sans gurmukhi", "noto sans cjk jp",
        "droid sans fallback", "wenquanyi zen hei",
    ];
    let has = |face: &Rc<Face>| face.glyph(letter).is_some();
    let face = ["DejaVuSans", "LiberationSans-Regular", "Carlito-Regular"].iter().filter_map(|name| own(name)).find(has).or_else(|| {
        let others = others();
        let likely = LIKELY.iter().flat_map(|name| others.iter().filter(move |other| other.family == *name && !other.bold));
        likely.chain(others.iter().filter(|other| !other.bold && !other.italic).take(80)).filter_map(from_computer).find(has)
    });
    SHELF.with_borrow_mut(|shelf| shelf.spare.insert(letter, face.clone()));
    face
}

fn others() -> Rc<Vec<Other>> {
    if let Some(found) = SHELF.with_borrow(|shelf| shelf.others.clone()) {
        return found;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut folders: Vec<(PathBuf, u8)> = if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").map(|folder| PathBuf::from(folder).join("Fonts"));
        let person = std::env::var_os("LOCALAPPDATA").map(|folder| PathBuf::from(folder).join("Microsoft/Windows/Fonts"));
        system.into_iter().chain(person).map(|folder| (folder, 0)).collect()
    } else {
        ["/usr/share/fonts", "/usr/local/share/fonts"].iter().map(PathBuf::from).chain(home.map(|home| home.join(".local/share/fonts"))).map(|folder| (folder, 0)).collect()
    };
    let mut found = Vec::new();
    while let Some((folder, depth)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 5 {
                    folders.push((path, depth + 1));
                }
            } else if path.extension().and_then(|ending| ending.to_str()).is_some_and(|ending| ["ttf", "otf", "ttc"].contains(&ending.to_ascii_lowercase().as_str())) && found.len() < 4000 {
                about(&path, &mut found);
            }
        }
    }
    let found = Rc::new(found);
    SHELF.with_borrow_mut(|shelf| shelf.others = Some(found.clone()));
    found
}

/// Reads only the names in a file of letters, which can be very large.
fn about(path: &std::path::Path, found: &mut Vec<Other>) -> Option<()> {
    let mut file = File::open(path).ok()?;
    let mut read = |from: u64, size: usize| -> Option<Vec<u8>> {
        let mut bytes = vec![0; size];
        file.seek(SeekFrom::Start(from)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    };
    let four = |bytes: &[u8], at: usize| bytes.get(at..at + 4).map(|part| u32::from_be_bytes([part[0], part[1], part[2], part[3]]));
    let two = |bytes: &[u8], at: usize| bytes.get(at..at + 2).map(|part| usize::from(u16::from_be_bytes([part[0], part[1]])));
    let start = read(0, 12)?;
    let starts: Vec<u32> = if start.starts_with(b"ttcf") {
        let count = four(&start, 8)?.min(16);
        let list = read(12, count as usize * 4)?;
        (0..count as usize).filter_map(|at| four(&list, at * 4)).collect()
    } else {
        vec![0]
    };
    for (index, start) in starts.into_iter().enumerate() {
        let head = read(u64::from(start), 12)?;
        let tables = read(u64::from(start) + 12, two(&head, 4)?.min(64) * 16)?;
        let table = tables.as_chunks::<16>().0.iter().find(|table| table.starts_with(b"name"))?;
        let names = read(u64::from(four(table, 8)?), (four(table, 12)? as usize).min(400_000))?;
        let words = two(&names, 4)?;
        let mut family: [Option<String>; 2] = Default::default();
        let mut style = String::new();
        for record in 0..two(&names, 2)?.min(500) {
            let at = 6 + record * 12;
            let (system, language, id) = (two(&names, at)?, two(&names, at + 4)?, two(&names, at + 6)?);
            if system != 3 || language != 0x409 || !matches!(id, 1 | 2 | 16) {
                continue;
            }
            let from = words + two(&names, at + 10)?;
            let text = names.get(from..from + two(&names, at + 8)?)?;
            let text: String = char::decode_utf16(text.as_chunks::<2>().0.iter().map(|two| u16::from_be_bytes(*two))).filter_map(Result::ok).collect();
            match id {
                2 => style = text.to_lowercase(),
                id => family[usize::from(id == 16)] = Some(text.to_lowercase()),
            }
        }
        for family in family.into_iter().flatten() {
            found.push(Other { family, bold: style.contains("bold"), italic: style.contains("italic") || style.contains("oblique"), path: path.into(), index: index as u32 });
        }
    }
    Some(())
}

/// The pictures that Word puts beside lists are letters of its own kind.
pub fn plain_symbol(letter: char) -> char {
    match letter as u32 {
        0xf0b7 | 0xb7 => '•',
        0xf0a7 | 0xf06e => '▪',
        0xf0d8 => '➢',
        0xf0fc => '✓',
        0xf0fe => '☑',
        0xf0a8 | 0xf06f | 0xf071 => '□',
        0xf076 => '❖',
        0xf0e0 | 0xf0ae => '→',
        0xf04a => '☺',
        code @ 0xf020..=0xf07e => char::from_u32(code - 0xf000).unwrap_or('•'),
        0xf000..=0xf0ff => '•',
        _ => letter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_letters_are_as_wide_as_those_of_word() {
        // The widths of "n" in Arial and Calibri.
        assert!((face("Arial", false, false).glyph('n').unwrap().1 - 0.556).abs() < 0.001);
        assert!((face("Calibri", false, false).glyph('n').unwrap().1 - 0.525).abs() < 0.001);
        assert!((face("Courier New", true, true).glyph('n').unwrap().1 - 0.6).abs() < 0.001);
        assert!(face("No such letters", false, false).glyph('£').is_some());
        assert!(spare('✓').is_some());
    }
}
