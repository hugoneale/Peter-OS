//! Reads a song a little ahead of where it is being played, so that a drive that
//! has to stop and think is never heard.

use crate::{Drive, PIECE, Song};
use std::{
    collections::BTreeMap,
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
};

/// Drives give at most 64 KB at a time.
const AT_ONCE: u32 = 26;
const LUMP: u64 = AT_ONCE as u64 * PIECE as u64;
/// Lumps kept ready, about ten seconds.
const READY: u64 = 30;
const START: u64 = 44;

#[derive(Default)]
struct Shared {
    lumps: BTreeMap<u64, Arc<[u8]>>,
    wanted: u64,
    /// Why no more can be read.
    failed: Option<io::ErrorKind>,
    left: bool,
}

type Both = Arc<(Mutex<Shared>, Condvar)>;

fn hold(both: &Both) -> MutexGuard<'_, Shared> {
    both.0.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wait<'a>(both: &'a Both, shared: MutexGuard<'a, Shared>) -> MutexGuard<'a, Shared> {
    both.1.wait(shared).unwrap_or_else(PoisonError::into_inner)
}

/// One song, as if it were a ".wav" file.
pub struct Wave {
    start: [u8; START as usize],
    sound: u64,
    at: u64,
    both: Both,
}

impl Wave {
    pub fn new(drive: impl Drive, song: &Song) -> Self {
        let both = Both::default();
        let (theirs, first, pieces) = (both.clone(), song.start, song.pieces);
        std::thread::spawn(move || fetch(drive, first, pieces, &theirs));
        let sound = song.pieces * PIECE as u32;
        Self { start: beginning(sound), sound: sound.into(), at: 0, both }
    }

    pub fn length(&self) -> u64 {
        START + self.sound
    }
}

impl Drop for Wave {
    fn drop(&mut self) {
        hold(&self.both).left = true;
        self.both.1.notify_all();
    }
}

impl Read for Wave {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if into.is_empty() || self.at >= self.length() {
            return Ok(0);
        }
        let count = if self.at < START {
            (&self.start[self.at as usize..]).read(into)?
        } else {
            let (lump, from) = ((self.at - START) / LUMP, ((self.at - START) % LUMP) as usize);
            let mut shared = hold(&self.both);
            if shared.wanted != lump {
                shared.wanted = lump;
                self.both.1.notify_all();
            }
            let bytes = loop {
                if let Some(bytes) = shared.lumps.get(&lump) {
                    break bytes.clone();
                }
                if let Some(why) = shared.failed {
                    return Err(why.into());
                }
                shared = wait(&self.both, shared);
            };
            drop(shared);
            (&bytes[from..]).read(into)?
        };
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Wave {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(to) => Some(to),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.length().checked_add_signed(by),
        };
        self.at = to.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// What a ".wav" file says before its sound: two sides, 44,100 times a second.
fn beginning(sound: u32) -> [u8; START as usize] {
    let mut start = [0; START as usize];
    let parts: [&[u8]; 13] = [
        b"RIFF",
        &(sound + START as u32 - 8).to_le_bytes(),
        b"WAVE",
        b"fmt ",
        &16u32.to_le_bytes(),
        &1u16.to_le_bytes(),
        &2u16.to_le_bytes(),
        &44_100u32.to_le_bytes(),
        &176_400u32.to_le_bytes(),
        &4u16.to_le_bytes(),
        &16u16.to_le_bytes(),
        b"data",
        &sound.to_le_bytes(),
    ];
    start.copy_from_slice(&parts.concat());
    start
}

/// Keeps the next lumps ready until nobody wants them.
fn fetch(mut drive: impl Drive, first: u32, pieces: u32, both: &Both) {
    let last = u64::from(pieces.div_ceil(AT_ONCE));
    loop {
        let next = {
            let mut shared = hold(both);
            loop {
                if shared.left {
                    return;
                }
                let near = shared.wanted..(shared.wanted + READY).min(last);
                // One is kept from before, as the reader can go back a little.
                shared.lumps.retain(|lump, _| near.contains(lump) || lump + 1 == near.start);
                if let Some(next) = near.clone().find(|lump| !shared.lumps.contains_key(lump)) {
                    break next;
                }
                shared = wait(both, shared);
            }
        };
        let from = next as u32 * AT_ONCE;
        let mut bytes = vec![0; (pieces - from).min(AT_ONCE) as usize * PIECE];
        let read = lump(&mut drive, first + from, &mut bytes);
        let mut shared = hold(both);
        match read {
            Ok(()) => drop(shared.lumps.insert(next, bytes.into())),
            Err(why) => shared.failed = Some(why.kind()),
        }
        both.1.notify_all();
        if shared.failed.is_some() {
            return;
        }
    }
}

/// A scratch is passed over in silence, but a disc that was taken out is not.
fn lump(drive: &mut impl Drive, at: u32, bytes: &mut [u8]) -> io::Result<()> {
    let Err(why) = drive.read(at, bytes).or_else(|_| drive.read(at, bytes)) else { return Ok(()) };
    if !drive.is_there() {
        return Err(why);
    }
    let mut bad = 0;
    for (index, piece) in bytes.chunks_mut(PIECE).enumerate() {
        // Each bad one can take seconds, so the rest of a deep scratch is not tried.
        if bad >= 3 || drive.read(at + index as u32, piece).is_err() {
            piece.fill(0);
            bad += 1;
        }
    }
    if bad > 0 && !drive.is_there() { Err(why) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    /// Every piece is full of its own number, and some are scratched.
    struct Pretend {
        scratched: std::ops::Range<u32>,
        gone: Arc<AtomicBool>,
    }

    impl Drive for Pretend {
        fn read(&mut self, at: u32, into: &mut [u8]) -> io::Result<()> {
            assert!(into.len() <= 65_536 && into.len() % PIECE == 0);
            let all = at..at + (into.len() / PIECE) as u32;
            if self.gone.load(Relaxed) || all.clone().any(|piece| self.scratched.contains(&piece)) {
                return Err(io::ErrorKind::Other.into());
            }
            into.chunks_mut(PIECE).zip(all).for_each(|(piece, number)| piece.fill(number as u8));
            Ok(())
        }

        fn is_there(&mut self) -> bool {
            !self.gone.load(Relaxed)
        }
    }

    fn song(pieces: u32) -> Song {
        Song { number: 1, start: 100, pieces, title: String::new(), by: String::new() }
    }

    fn wave(pieces: u32, scratched: std::ops::Range<u32>) -> (Wave, Arc<AtomicBool>) {
        let gone = Arc::new(AtomicBool::new(false));
        (Wave::new(Pretend { scratched, gone: gone.clone() }, &song(pieces)), gone)
    }

    #[test]
    fn a_song_is_read_whole_and_in_order() {
        let (mut wave, _) = wave(1_000, 0..0);
        let mut all = Vec::new();
        wave.read_to_end(&mut all).unwrap();
        assert_eq!(all.len() as u64, wave.length());
        assert_eq!(all.len(), 44 + 1_000 * PIECE);
        assert!(all.starts_with(b"RIFF") && all[8..16] == *b"WAVEfmt " && all[36..40] == *b"data");
        assert_eq!(u32::from_le_bytes(all[40..44].try_into().unwrap()) as usize, 1_000 * PIECE);
        for (index, piece) in all[44..].chunks(PIECE).enumerate() {
            assert!(piece.iter().all(|byte| *byte == (100 + index) as u8), "piece {index}");
        }
    }

    #[test]
    fn it_can_go_anywhere_in_a_song() {
        let (mut wave, _) = wave(5_000, 0..0);
        for piece in [4_999u64, 0, 2_500, 2_480, 10] {
            wave.seek(SeekFrom::Start(START + piece * PIECE as u64)).unwrap();
            let mut byte = [0];
            wave.read_exact(&mut byte).unwrap();
            assert_eq!(byte[0], (100 + piece) as u8);
        }
        wave.seek(SeekFrom::End(0)).unwrap();
        assert_eq!(wave.read(&mut [0; 8]).unwrap(), 0);
        assert!(wave.seek(SeekFrom::Current(-20_000_000)).is_err());
    }

    #[test]
    fn a_scratch_is_silent_and_the_rest_is_heard() {
        let (mut wave, _) = wave(200, 130..132);
        let mut all = Vec::new();
        wave.read_to_end(&mut all).unwrap();
        let first = |piece: usize| all[44 + piece * PIECE];
        assert_eq!([first(29), first(30), first(31), first(32), first(199)], [129, 0, 0, 132, 43]);
    }

    #[test]
    fn a_disc_taken_out_ends_it() {
        let (mut wave, gone) = wave(20_000, 0..0);
        wave.read_exact(&mut [0; 100]).unwrap();
        gone.store(true, Relaxed);
        wave.seek(SeekFrom::Start(START + 15_000 * PIECE as u64)).unwrap();
        assert!(wave.read(&mut [0; 8]).is_err());
    }
}
