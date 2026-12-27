//! Music discs. A song on one is not a file: it is a stretch of the disc, found
//! in a list at its beginning. Windows shows each as a tiny ".cda" file with no
//! sound in it, so the sound is read from the drive here, and given out as if it
//! were a ".wav" file. Linux does the same by itself.
//!
//! Films on discs that are not locked are read by `film`.

mod ahead;
pub mod film;
#[cfg(windows)]
mod windows;

pub use ahead::Wave;
#[cfg(windows)]
pub use windows::{is_music, open, songs};

use std::path::{Path, PathBuf};

/// The sound on a disc comes in pieces of this many bytes, 75 for each second.
pub const PIECE: usize = 2352;
pub const PIECES_A_SECOND: u32 = 75;
/// How the end of the disc is numbered in its list.
const END: u8 = 0xaa;
/// What lies between the songs and the files on a disc that has both.
const BETWEEN: u32 = 11_400;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Song {
    pub number: u8,
    /// Where it begins, and how long it is, in pieces.
    pub start: u32,
    pub pieces: u32,
    /// Empty on the many discs that do not say.
    pub title: String,
    pub by: String,
}

impl Song {
    pub fn seconds(&self) -> u32 {
        self.pieces / PIECES_A_SECOND
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Disc {
    pub title: String,
    pub by: String,
    pub songs: Vec<Song>,
}

/// Where sound is read from: a drive, or a pretend one in the tests.
pub trait Drive: Send + 'static {
    /// Fills `into`, a whole number of pieces, from the one at `at`.
    fn read(&mut self, at: u32, into: &mut [u8]) -> std::io::Result<()>;
    /// Whether the same disc is still in it.
    fn is_there(&mut self) -> bool;
}

/// The number of the song that a ".cda" file stands for.
pub fn number(path: &Path) -> Option<u8> {
    let ending = path.extension()?.to_str()?;
    let name = path.file_stem()?.to_str()?;
    if !ending.eq_ignore_ascii_case("cda") {
        return None;
    }
    let digits = name.trim_start_matches(|letter: char| !letter.is_ascii_digit());
    digits.parse().ok().filter(|number| (1..=99).contains(number))
}

/// The name Windows gives to that song.
pub fn path_of(root: &Path, number: u8) -> PathBuf {
    root.join(format!("Track{number:02}.cda"))
}

/// Makes sense of the list at the beginning of a disc, as the drive gives it.
pub fn listed(toc: &[u8]) -> Vec<Song> {
    let Some(length) = toc.first_chunk().map(|length| u16::from_be_bytes(*length) as usize + 2) else { return Vec::new() };
    let rows: Vec<(u8, bool, u32)> = toc[..length.min(toc.len())]
        .get(4..)
        .unwrap_or_default()
        .as_chunks::<8>()
        .0
        .iter()
        .map(|[_, about, number, _, _, minutes, seconds, parts]| {
            let at = (u32::from(*minutes) * 60 + u32::from(*seconds)) * PIECES_A_SECOND + u32::from(*parts);
            // The first two seconds of a disc are not counted.
            (*number, about & 4 != 0, at.saturating_sub(2 * PIECES_A_SECOND))
        })
        .collect();
    rows.windows(2)
        .filter(|pair| !pair[0].1 && pair[0].0 != END)
        .filter_map(|pair| {
            let ((number, _, start), (next, files, end)) = (pair[0], pair[1]);
            let pieces = end.checked_sub(start)?;
            let pieces = if files && next != END { pieces.checked_sub(BETWEEN).unwrap_or(pieces) } else { pieces };
            (pieces > 0).then(|| Song { number, start, pieces, title: String::new(), by: String::new() })
        })
        .collect()
}

/// Adds the names, which some discs carry in a corner of their own ("CD-Text").
pub fn named(songs: Vec<Song>, text: &[u8]) -> Disc {
    let packs = text.get(4..).unwrap_or_default().as_chunks::<18>().0;
    // Each kind of name runs on from one pack to the next, with a zero after each.
    let names = |kind: u8| -> Vec<(u8, String)> {
        // A disc can say it all again in another language, and the first is enough.
        let packs: Vec<_> = packs.iter().filter(|pack| pack[0] == kind && pack[3] & 0x70 == 0).collect();
        // Two bytes to a letter is for languages with thousands of them.
        if packs.iter().any(|pack| pack[3] & 0x80 != 0) {
            return Vec::new();
        }
        let first = packs.first().map_or(0, |pack| pack[1] & 0x7f);
        let letters: Vec<u8> = packs.iter().flat_map(|pack| pack[4..16].iter().copied()).collect();
        let mut names: Vec<(u8, String)> = Vec::new();
        for (index, name) in letters.split(|letter| *letter == 0).enumerate().take(100) {
            let name: String = match name {
                // The same as the one before.
                b"\t" => names.last().map(|(_, name)| name.clone()).unwrap_or_default(),
                name => name.iter().map(|letter| char::from(*letter)).filter(|letter| !letter.is_control()).collect::<String>().trim().to_owned(),
            };
            names.push((first.saturating_add(index as u8), name));
        }
        names
    };
    let (titles, people) = (names(0x80), names(0x81));
    let find = |names: &[(u8, String)], number: u8| names.iter().find(|(of, _)| *of == number).map(|(_, name)| name.clone()).unwrap_or_default();
    let songs = songs.into_iter().map(|song| Song { title: find(&titles, song.number), by: find(&people, song.number), ..song }).collect();
    Disc { title: find(&titles, 0), by: find(&people, 0), songs }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toc(rows: &[(u8, u8, [u8; 3])]) -> Vec<u8> {
        let mut toc = ((rows.len() * 8 + 2) as u16).to_be_bytes().to_vec();
        toc.extend([1, rows.len() as u8 - 1]);
        for (number, about, [minutes, seconds, parts]) in rows {
            toc.extend([0, *about, *number, 0, 0, *minutes, *seconds, *parts]);
        }
        toc
    }

    /// Names, cut into packs as they are on a disc.
    fn packs(kind: u8, first: u8, names: &str) -> Vec<u8> {
        names.bytes().collect::<Vec<_>>().chunks(12).enumerate().flat_map(|(index, part)| {
            let mut pack = vec![kind, if index == 0 { first } else { 9 }, index as u8, 0];
            pack.extend(part);
            pack.resize(18, 0);
            pack
        }).collect()
    }

    #[test]
    fn songs_are_found_in_the_list() {
        let mut list = toc(&[(1, 0x10, [0, 2, 0]), (2, 0x10, [3, 2, 0]), (END, 0x10, [5, 2, 37])]);
        // Drives leave room for a hundred, and what is after the list means nothing.
        list.resize(804, 0xff);
        let songs = listed(&list);
        assert_eq!(songs.iter().map(|song| (song.number, song.start, song.pieces)).collect::<Vec<_>>(), [(1, 0, 13_500), (2, 13_500, 9_037)]);
        assert_eq!(songs[0].seconds(), 180);
        assert!(listed(&[]).is_empty() && listed(&[0, 9, 1]).is_empty());
    }

    #[test]
    fn files_on_a_disc_are_not_songs() {
        let after = listed(&toc(&[(1, 0, [0, 2, 0]), (2, 4, [10, 2, 0]), (END, 0, [20, 2, 0])]));
        assert_eq!(after.iter().map(|song| (song.number, song.pieces)).collect::<Vec<_>>(), [(1, 45_000 - BETWEEN)]);
        let before = listed(&toc(&[(1, 4, [0, 2, 0]), (2, 0, [10, 2, 0]), (END, 0, [20, 2, 0])]));
        assert_eq!(before.iter().map(|song| (song.number, song.pieces)).collect::<Vec<_>>(), [(2, 45_000)]);
        assert!(listed(&toc(&[(1, 4, [0, 2, 0]), (END, 4, [20, 2, 0])])).is_empty());
    }

    #[test]
    fn names_are_read_when_a_disc_has_them() {
        let songs = listed(&toc(&[(1, 0, [0, 2, 0]), (2, 0, [3, 2, 0]), (3, 0, [6, 2, 0]), (END, 0, [9, 2, 0])]));
        let mut text = vec![0; 4];
        text.extend(packs(0x80, 0, "Evenings by the Sea\0Blue Skies\0Caf\0The Long Way Home\0"));
        text.extend(packs(0x81, 0, "The Band\0The Band\0\t\0Vera\0"));
        let disc = named(songs.clone(), &text);
        assert_eq!((disc.title.as_str(), disc.by.as_str()), ("Evenings by the Sea", "The Band"));
        assert_eq!(disc.songs.iter().map(|song| (song.title.as_str(), song.by.as_str())).collect::<Vec<_>>(), [("Blue Skies", "The Band"), ("Caf", "The Band"), ("The Long Way Home", "Vera")]);
        assert_eq!(named(songs.clone(), &[]).songs, songs);
    }

    #[test]
    fn the_small_files_say_which_song_they_are() {
        assert_eq!(number(Path::new("Track07.cda")), Some(7));
        assert_eq!(number(&path_of(Path::new("D"), 12)), Some(12));
        assert_eq!(number(Path::new("track1.CDA")), Some(1));
        assert_eq!(number(Path::new("Track07.mp3")), None);
        assert_eq!(number(Path::new("Song.cda")), None);
    }
}
