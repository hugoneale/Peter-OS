//! Films on discs made for a television player. The small ".IFO" files say which
//! films there are and which stretches of the large ".VOB" files each is made of.
//! Only discs that are not locked can be read. Nothing here opens a lock.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// A disc is read in blocks of this many bytes, and each says what is in it.
pub const BLOCK: usize = 2048;
pub type Block = [u8; BLOCK];
/// Anything shorter is a warning or a moving picture behind a list.
const SHORTEST: f64 = 4.0;

#[derive(Clone, PartialEq, Debug)]
pub struct Title {
    /// What the player is told to open. There is no such file.
    pub path: PathBuf,
    pub seconds: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// As nearly all discs from shops are.
    Locked,
    Unreadable,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoundKind {
    Dolby,
    Mpeg,
    Plain,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sound {
    pub kind: SoundKind,
    /// How its blocks are marked.
    pub mark: u8,
    /// Two letters, or nothing.
    pub language: String,
}

/// One stretch of a film, from one block to another, both included.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Cell {
    first: u32,
    last: u32,
    seconds: f64,
}

#[derive(Debug)]
pub struct Film {
    parts: Vec<(File, u32)>,
    cells: Vec<Cell>,
    pub seconds: f64,
    pub sounds: Vec<Sound>,
    /// Some of its sounds are of a kind that is not known here.
    pub lacks_sound: bool,
    at: (usize, u32),
    /// Many blocks are read at once, as a disc is slow to start.
    held: Vec<u8>,
    held_from: Option<u32>,
}

// ---- The small files ----------------------------------------------------------

struct Info(Vec<u8>);

impl Info {
    fn read(folder: &Path, name: &str) -> io::Result<Self> {
        let mut bytes = Vec::new();
        // A damaged disc can claim any size.
        let open = |ending: &str| File::open(folder.join(format!("{name}.{ending}"))).and_then(|file| file.take(16_000_000).read_to_end(&mut bytes));
        // There is a second copy of each, for when the first is scratched.
        let mut open = open;
        if open("IFO").is_err() {
            open("BUP")?;
        }
        if bytes.starts_with(b"DVDVIDEO-") { Ok(Self(bytes)) } else { Err(io::ErrorKind::InvalidData.into()) }
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    fn short(&self, at: usize) -> Option<usize> {
        Some(u16::from_be_bytes(*self.0.get(at..)?.first_chunk()?).into())
    }

    fn long(&self, at: usize) -> Option<usize> {
        Some(u32::from_be_bytes(*self.0.get(at..)?.first_chunk()?) as usize)
    }

    /// Where a table begins, which is kept as a count of blocks.
    fn table(&self, at: usize) -> Option<usize> {
        self.long(at)?.checked_mul(BLOCK).filter(|at| *at > 0)
    }

    /// Hours, minutes, seconds and pictures, each written as two figures.
    fn time(&self, at: usize) -> Option<f64> {
        let two = |byte: u8| f64::from(byte >> 4) * 10.0 + f64::from(byte & 15);
        let last = self.byte(at + 3)?;
        let rate = if last >> 6 == 3 { 29.97 } else { 25.0 };
        Some(two(self.byte(at)?) * 3600.0 + two(self.byte(at + 1)?) * 60.0 + two(self.byte(at + 2)?) + two(last & 0x3f) / rate)
    }
}

/// Which set of files each film is in, and which film of that set it is.
fn listed(folder: &Path) -> io::Result<Vec<(u8, usize)>> {
    let info = Info::read(folder, "VIDEO_TS")?;
    let read = || {
        let table = info.table(0xc4)?;
        let count = info.short(table)?.min(99);
        (0..count).map(|index| Some((info.byte(table + 8 + index * 12 + 6)?, usize::from(info.byte(table + 8 + index * 12 + 7)?)))).collect::<Option<Vec<_>>>()
    };
    read().ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Where in the file of its set a film is described.
fn chain(info: &Info, film: usize) -> Option<usize> {
    let films = info.table(0xc8)?;
    let first = films + info.long(films + 8 + film.checked_sub(1)? * 4)?;
    let chains = info.table(0xcc)?;
    let number = info.short(first)?.checked_sub(1)?;
    if number >= info.short(chains)? { None } else { Some(chains + info.long(chains + 8 + number * 8 + 4)?) }
}

fn cells(info: &Info, chain: usize) -> Option<Vec<Cell>> {
    let count = usize::from(info.byte(chain + 3)?);
    let table = chain + info.short(chain + 0xe8)?;
    let mut cells = Vec::new();
    for at in (0..count).map(|index| table + index * 24) {
        // Some scenes are filmed from several places, and the first is shown.
        let kind = info.byte(at)?;
        if kind >> 4 & 3 == 1 && kind >> 6 > 1 {
            continue;
        }
        let cell = Cell { seconds: info.time(at + 4)?, first: info.long(at + 8)? as u32, last: info.long(at + 20)? as u32 };
        if cell.last >= cell.first {
            cells.push(cell);
        }
    }
    (!cells.is_empty()).then_some(cells)
}

fn sounds(info: &Info, chain: usize) -> (Vec<Sound>, bool) {
    let mut lacks = false;
    let count = info.short(0x202).unwrap_or(0).min(8);
    let sounds = (0..count).filter_map(|index| {
        let used = info.short(chain + 0x0c + index * 2)?;
        if used & 0x8000 == 0 {
            return None;
        }
        let (about, number) = (0x204 + index * 8, (used >> 8 & 7) as u8);
        let (kind, mark) = match info.byte(about)? >> 5 {
            0 => (SoundKind::Dolby, 0x80 + number),
            2 | 3 => (SoundKind::Mpeg, 0xc0 + number),
            4 => (SoundKind::Plain, 0xa0 + number),
            _ => {
                lacks = true;
                return None;
            }
        };
        let language = [info.byte(about + 2)?, info.byte(about + 3)?];
        let language = if language.iter().all(u8::is_ascii_lowercase) { language.iter().map(|letter| char::from(*letter)).collect() } else { String::new() };
        Some(Sound { kind, mark, language })
    });
    (sounds.collect(), lacks)
}

/// Tells this disc from the next one, whose films have the same numbers.
fn fingerprint(folder: &Path) -> io::Result<String> {
    let info = Info::read(folder, "VIDEO_TS")?;
    let mut sum = 0x811c_9dc5u32;
    let first = Info::read(folder, "VTS_01_0").map(|info| info.0).unwrap_or_default();
    for byte in info.0.iter().chain(&first) {
        sum = (sum ^ u32::from(*byte)).wrapping_mul(0x0100_0193);
    }
    Ok(format!("{sum:08x}"))
}

/// The folder of a disc, and the number of a film on it, from what `films` gave.
fn parts_of(path: &Path) -> Option<(&Path, usize)> {
    let number = path.file_stem()?.to_str()?.strip_prefix("Film ")?.split(' ').next()?.parse().ok()?;
    is_film(path).then_some((path.parent()?, number))
}

pub fn is_film(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == "dvd")
}

/// The films on the disc that is open here. This can take some seconds.
pub fn films(root: &Path) -> Result<Vec<Title>, Trouble> {
    let folder = root.join("VIDEO_TS");
    let unreadable = |_| Trouble::Unreadable;
    let (listed, sum) = (listed(&folder).map_err(unreadable)?, fingerprint(&folder).map_err(unreadable)?);
    let mut titles: Vec<Title> = Vec::new();
    let mut seen: Vec<(u8, Vec<Cell>)> = Vec::new();
    for (index, (set, _)) in listed.iter().enumerate() {
        let path = folder.join(format!("Film {} ({sum}).dvd", index + 1));
        let Ok(mut film) = Film::open(&path) else { continue };
        // The same one can be listed twice.
        if film.seconds < SHORTEST || seen.contains(&(*set, film.cells.clone())) {
            continue;
        }
        if film.is_locked() {
            return Err(Trouble::Locked);
        }
        seen.push((*set, film.cells.clone()));
        titles.push(Title { path, seconds: film.seconds });
    }
    if titles.is_empty() { Err(Trouble::Unreadable) } else { Ok(titles) }
}

// ---- The large files ----------------------------------------------------------

/// Whether this block is locked. The bits that say so are in the clear.
pub fn is_locked(block: &Block) -> bool {
    block.starts_with(&[0, 0, 1, 0xba]) && block[14..17] == [0, 0, 1] && matches!(block[17], 0xbd | 0xc0..=0xef) && block[20] & 0x30 != 0
}

/// When the pictures after this block are shown, for the blocks that say so. It
/// counts 90,000 to the second, and starts again in places.
pub fn starts_at(block: &Block) -> Option<u32> {
    // A block of directions has two packets, after a header of a fixed size.
    let is = block[0x0e..0x12] == [0, 0, 1, 0xbb] && block[0x26..0x2a] == [0, 0, 1, 0xbf] && block[0x2c] == 0;
    is.then(|| u32::from_be_bytes([block[0x39], block[0x3a], block[0x3b], block[0x3c]]))
}

const AT_ONCE: u32 = 64;

impl Film {
    pub fn open(path: &Path) -> io::Result<Self> {
        let wrong = || io::Error::from(io::ErrorKind::InvalidData);
        let (folder, number) = parts_of(path).ok_or_else(wrong)?;
        let (set, film) = *listed(folder)?.get(number.wrapping_sub(1)).ok_or_else(wrong)?;
        // Another disc may have been put in since.
        if !path.to_string_lossy().ends_with(&format!("({}).dvd", fingerprint(folder)?)) {
            return Err(io::ErrorKind::NotFound.into());
        }
        let info = Info::read(folder, &format!("VTS_{set:02}_0"))?;
        let chain = chain(&info, film).ok_or_else(wrong)?;
        let cells = cells(&info, chain).ok_or_else(wrong)?;
        let (sounds, lacks_sound) = sounds(&info, chain);
        let mut parts = Vec::new();
        for part in 1..=9 {
            let Ok(file) = File::open(folder.join(format!("VTS_{set:02}_{part}.VOB"))) else { break };
            let blocks = (file.metadata()?.len() / BLOCK as u64) as u32;
            parts.push((file, blocks));
        }
        if parts.is_empty() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let at = (0, cells[0].first);
        Ok(Self { parts, seconds: cells.iter().map(|cell| cell.seconds).sum(), cells, sounds, lacks_sound, at, held: Vec::new(), held_from: None })
    }

    fn block(&mut self, number: u32) -> io::Result<Block> {
        let inside = |from: u32, held: &[u8]| number.checked_sub(from).and_then(|index| held.get(index as usize * BLOCK..)?.first_chunk::<BLOCK>().copied());
        if let Some(block) = self.held_from.and_then(|from| inside(from, &self.held)) {
            return Ok(block);
        }
        let mut from = number;
        for (file, blocks) in &mut self.parts {
            if from < *blocks {
                file.seek(SeekFrom::Start(u64::from(from) * BLOCK as u64))?;
                self.held.resize(AT_ONCE.min(*blocks - from) as usize * BLOCK, 0);
                self.held_from = None;
                if let Err(why) = file.read_exact(&mut self.held) {
                    // One scratch must not lose the blocks before it.
                    self.held.truncate(BLOCK);
                    file.seek(SeekFrom::Start(u64::from(from) * BLOCK as u64))?;
                    file.read_exact(&mut self.held).map_err(|_| why)?;
                }
                self.held_from = Some(number);
                return inside(number, &self.held).ok_or_else(|| io::ErrorKind::UnexpectedEof.into());
            }
            from -= *blocks;
        }
        Err(io::ErrorKind::UnexpectedEof.into())
    }

    /// The next block, with which stretch of the film it is in. A few that can't be
    /// read are passed over. `None` is the end.
    pub fn next_block(&mut self) -> io::Result<Option<(usize, Block)>> {
        let mut bad = 0;
        loop {
            let (index, number) = self.at;
            let Some(cell) = self.cells.get(index) else { return Ok(None) };
            if number > cell.last {
                self.at = (index + 1, self.cells.get(index + 1).map_or(0, |cell| cell.first));
                continue;
            }
            match self.block(number) {
                Ok(block) => {
                    self.at.1 += 1;
                    return Ok(Some((index, block)));
                }
                Err(why) if bad >= 40 => return Err(why),
                Err(_) => {
                    bad += 1;
                    self.at.1 += 16;
                }
            }
        }
    }

    /// When a stretch begins, in seconds from the beginning of the film.
    pub fn begins(&self, cell: usize) -> f64 {
        self.cells.iter().take(cell).map(|cell| cell.seconds).sum()
    }

    /// What the counting of a stretch begins with.
    pub fn counts_from(&mut self, cell: usize) -> Option<u32> {
        let cell = *self.cells.get(cell)?;
        self.directions(cell.first, cell.last).map(|(_, start)| start)
    }

    /// The first directions at or after a block, and what they say.
    fn directions(&mut self, from: u32, last: u32) -> Option<(u32, u32)> {
        // They come at least once a second.
        (from..=last.min(from.saturating_add(1_500))).find_map(|number| Some((number, starts_at(&self.block(number).ok()?)?)))
    }

    /// Goes to a little before this many seconds, where a picture begins afresh.
    pub fn go(&mut self, to: f64) {
        let index = (0..self.cells.len()).rev().find(|index| self.begins(*index) <= to).unwrap_or(0);
        let (cell, wanted) = (self.cells[index], to - self.begins(index));
        self.at = (index, cell.first);
        let Some((_, start)) = self.directions(cell.first, cell.last) else { return };
        let (mut low, mut high) = ((cell.first, 0.0), (cell.last, cell.seconds.max(0.1)));
        // Films are not even, so each guess is made from the one before.
        for _ in 0..8 {
            if wanted - low.1 < 1.2 || high.0 <= low.0 + 1 {
                break;
            }
            let part = ((wanted - 0.6 - low.1) / (high.1 - low.1)).clamp(0.02, 0.98);
            let guess = low.0 + ((high.0 - low.0) as f64 * part) as u32;
            match self.directions(guess.max(low.0 + 1), high.0) {
                Some((number, at)) if f64::from(at.wrapping_sub(start)) / 90_000.0 <= wanted => low = (number, f64::from(at.wrapping_sub(start)) / 90_000.0),
                Some((_, at)) => high = (guess, (f64::from(at.wrapping_sub(start)) / 90_000.0).min(high.1)),
                None => high.0 = guess,
            }
        }
        self.at.1 = low.0;
    }

    /// Looks here and there, as a locked film has parts that are not.
    fn is_locked(&mut self) -> bool {
        let cells = self.cells.clone();
        let blocks: u64 = cells.iter().map(|cell| u64::from(cell.last - cell.first) + 1).sum();
        for step in 0..12u64 {
            let mut skip = blocks * step / 12;
            let Some(cell) = cells.iter().find(|cell| {
                let size = u64::from(cell.last - cell.first) + 1;
                let here = skip < size;
                if !here {
                    skip -= size;
                }
                here
            }) else {
                continue;
            };
            for number in (cell.first + skip as u32..=cell.last).take(48) {
                match self.block(number) {
                    Ok(block) if is_locked(&block) => return true,
                    Ok(_) => {}
                    // Windows does not hand out blocks that are locked at all.
                    Err(why) if cfg!(windows) && why.raw_os_error().is_some_and(|code| (305..=310).contains(&code)) => return true,
                    Err(_) => break,
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("film")
    }

    #[test]
    fn the_films_on_a_disc_are_found() {
        let films = films(&disc()).unwrap();
        assert_eq!(films.len(), 2);
        assert!((films[0].seconds - 12.0).abs() < 0.6 && (films[1].seconds - 12.0).abs() < 0.6, "{films:?}");
        let first = Film::open(&films[0].path).unwrap();
        assert_eq!(first.sounds.iter().map(|sound| (sound.kind, sound.mark, sound.language.as_str())).collect::<Vec<_>>(), [(SoundKind::Dolby, 0x80, "en"), (SoundKind::Dolby, 0x81, "cy")]);
        let second = Film::open(&films[1].path).unwrap();
        assert_eq!(second.sounds[1].mark, 0xc1);
        assert!(is_film(&films[0].path) && !is_film(Path::new("Film 1.mp4")));
    }

    #[test]
    fn another_disc_is_not_mistaken_for_this_one() {
        let path = disc().join("VIDEO_TS").join("Film 1 (00000000).dvd");
        assert_eq!(Film::open(&path).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(films(Path::new("/nowhere")), Err(Trouble::Unreadable));
    }

    #[test]
    fn it_goes_to_just_before_any_moment() {
        for title in films(&disc()).unwrap() {
            let mut film = Film::open(&title.path).unwrap();
            for wanted in [0.0, 0.3, 3.0, 5.2, 7.7, 11.0] {
                film.go(wanted);
                let (cell, block) = film.next_block().unwrap().unwrap();
                let here = starts_at(&block).expect("it begins with directions");
                film.go(film.begins(cell));
                let start = starts_at(&film.next_block().unwrap().unwrap().1).unwrap();
                let at = film.begins(cell) + f64::from(here - start) / 90_000.0;
                assert!(at <= wanted + 0.05 && wanted - at < 1.8, "{wanted} went to {at}");
            }
        }
    }

    #[test]
    fn every_block_comes_once() {
        let title = &films(&disc()).unwrap()[0];
        let mut film = Film::open(&title.path).unwrap();
        let mut count = 0;
        while film.next_block().unwrap().is_some() {
            count += 1;
        }
        assert_eq!(count, std::fs::metadata(disc().join("VIDEO_TS/VTS_01_1.VOB")).unwrap().len() / BLOCK as u64);
    }

    #[test]
    fn a_locked_disc_is_left_alone() {
        let folder = std::env::temp_dir().join(format!("companion-locked-{}", std::process::id()));
        let inside = folder.join("VIDEO_TS");
        std::fs::create_dir_all(&inside).unwrap();
        for entry in std::fs::read_dir(disc().join("VIDEO_TS")).unwrap().flatten() {
            let mut bytes = std::fs::read(entry.path()).unwrap();
            if entry.path().extension().is_some_and(|ending| ending == "VOB") {
                for block in bytes.as_chunks_mut::<BLOCK>().0 {
                    if block[17] == 0xe0 {
                        block[20] |= 0x10;
                    }
                }
            }
            std::fs::write(inside.join(entry.file_name()), bytes).unwrap();
        }
        let found = films(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, Err(Trouble::Locked));
    }
}
