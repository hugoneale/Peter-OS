//! Takes the pictures and the sound of a film out of the blocks of a disc, on
//! two threads of its own: one waits for the disc, and one does the sums.

use companion_disc::film::{BLOCK, Block, Film, Sound, SoundKind, is_locked};
use filmcraft_mpeg2v::{Decoder, Picture};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc::sync_channel},
};
use symphonia_core::{
    audio::SampleBuffer,
    codecs::{CODEC_TYPE_MP2, CodecParameters, Decoder as _, DecoderOptions},
    formats::Packet,
};

/// All sound on these discs is counted this many times a second.
pub const RATE: u32 = 48_000;
/// Blocks read ahead, some five seconds of a film or more.
const BLOCKS: usize = 3_000;
/// When a picture or a sound does not say when it belongs.
const UNSAID: i64 = i64::MIN;

type Both = [f32; 2];

#[derive(Default)]
struct Ready {
    pictures: VecDeque<Picture>,
    /// Each with when it belongs, in seconds.
    sounds: VecDeque<(f64, Vec<Both>)>,
    done: bool,
    failed: bool,
    left: bool,
}

impl Ready {
    fn is_enough(&self, with_sound: bool) -> bool {
        let sound: usize = self.sounds.iter().map(|(_, sound)| sound.len()).sum();
        let (pictures, sound) = (self.pictures.len(), sound as f64 / f64::from(RATE));
        pictures >= 8 && (!with_sound || sound >= 0.5) || pictures >= 50 || sound >= 4.0
    }
}

type Shared = Arc<(Mutex<Ready>, Condvar)>;

fn hold(shared: &Shared) -> MutexGuard<'_, Ready> {
    shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A film on its way, from one moment on. Dropping it ends both threads.
pub struct Flow {
    shared: Shared,
    with_sound: bool,
}

impl Drop for Flow {
    fn drop(&mut self) {
        hold(&self.shared).left = true;
        self.shared.1.notify_all();
    }
}

impl Flow {
    pub fn start(mut film: Film, sound: usize, from: f64) -> Self {
        let shared = Shared::default();
        let sound = film.sounds.get(sound).cloned();
        let with_sound = sound.is_some();
        let (send, blocks) = sync_channel::<(Option<Clock>, Block)>(BLOCKS);
        let (reader, worker) = (shared.clone(), shared.clone());
        std::thread::spawn(move || {
            film.go(from);
            let mut last = None;
            loop {
                match film.next_block() {
                    Ok(Some((cell, block))) => {
                        let clock = (last != Some(cell)).then(|| film.counts_from(cell).map(|counts_from| Clock { begins: film.begins(cell), counts_from })).flatten();
                        last = Some(cell);
                        if is_locked(&block) {
                            hold(&reader).failed = true;
                            return;
                        }
                        if send.send((clock, block)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => return,
                    Err(_) => {
                        hold(&reader).failed = true;
                        return;
                    }
                }
            }
        });
        std::thread::spawn(move || {
            let mut unpack = Unpack::new(sound, from);
            for (clock, block) in blocks {
                unpack.block(clock, &block);
                if !unpack.hand_over(&worker, with_sound) {
                    return;
                }
            }
            unpack.end();
            unpack.hand_over(&worker, with_sound);
            hold(&worker).done = true;
        });
        Self { shared, with_sound }
    }

    /// The next picture that is due by then.
    pub fn picture(&self, by: f64) -> Option<Picture> {
        let mut ready = hold(&self.shared);
        let due = ready.pictures.front().is_some_and(|picture| picture.pts as f64 / 1e6 <= by);
        let picture = due.then(|| ready.pictures.pop_front()).flatten();
        self.shared.1.notify_all();
        picture
    }

    /// The next stretch of sound. `next` is where it should begin, and is moved on.
    /// Where the film has none there is silence, so that time does not stop.
    pub fn sound(&self, next: &mut f64) -> Option<Vec<Both>> {
        let mut ready = hold(&self.shared);
        let silence = |seconds: f64| vec![[0.0; 2]; (seconds * f64::from(RATE)) as usize];
        let found = loop {
            let Some((at, mut sound)) = ready.sounds.pop_front() else {
                // Pictures are there, so it is not the disc that is slow.
                let last = ready.pictures.back().map(|picture| picture.pts as f64 / 1e6);
                let quiet = last.is_some_and(|last| last > *next && (!self.with_sound || ready.done || last > *next + 1.5));
                break quiet.then(|| silence(0.04));
            };
            let gap = at - *next;
            if gap > 0.04 {
                ready.sounds.push_front((at, sound));
                break Some(silence(gap.min(0.1)));
            }
            if gap < -0.04 {
                let late = ((-gap * f64::from(RATE)) as usize).min(sound.len());
                sound.drain(..late);
                if sound.is_empty() {
                    continue;
                }
            }
            break Some(sound);
        };
        *next += found.as_ref().map_or(0.0, |sound| sound.len() as f64 / f64::from(RATE));
        self.shared.1.notify_all();
        found
    }

    /// Whether nothing more comes after this moment.
    pub fn is_over(&self, next: f64) -> bool {
        let ready = hold(&self.shared);
        ready.done && ready.sounds.is_empty() && ready.pictures.back().is_none_or(|picture| picture.pts as f64 / 1e6 <= next)
    }

    /// What came before the fault is still shown.
    pub fn has_failed(&self) -> bool {
        let ready = hold(&self.shared);
        ready.failed && ready.pictures.is_empty()
    }
}

/// Turns the disc's own counting, which starts again in places, into the time in the film.
#[derive(Clone, Copy, Debug)]
struct Clock {
    begins: f64,
    counts_from: u32,
}

impl Clock {
    fn at(self, count: u32) -> f64 {
        self.begins + f64::from(count.wrapping_sub(self.counts_from) as i32) / 90_000.0
    }
}

/// Bytes that go on from one block to the next, and when some of them belong.
#[derive(Default)]
struct Stream {
    bytes: Vec<u8>,
    times: VecDeque<(usize, i64)>,
}

impl Stream {
    fn add(&mut self, bytes: &[u8], from: usize, time: Option<i64>) {
        if let Some(time) = time {
            self.times.push_back((self.bytes.len() + from, time));
        }
        self.bytes.extend_from_slice(bytes);
    }

    /// Takes this many bytes. The time is the one said for what begins at `mark`.
    fn take(&mut self, count: usize, mark: usize) -> (Vec<u8>, i64) {
        let mut time = UNSAID;
        while let Some((_, said)) = self.times.pop_front_if(|(at, _)| *at <= mark) {
            time = said;
        }
        self.times.iter_mut().for_each(|(at, _)| *at = at.saturating_sub(count));
        let rest = self.bytes.split_off(count);
        (std::mem::replace(&mut self.bytes, rest), time)
    }
}

struct Unpack {
    from: f64,
    clock: Option<Clock>,
    seen: Stream,
    /// How far the pictures have been looked through, and where the first one begins.
    looked: usize,
    picture: Option<usize>,
    video: Decoder,
    last_picture: i64,
    want: Option<Sound>,
    heard: Stream,
    dolby: filmcraft_ac3::Decoder,
    mpeg: Option<symphonia_bundle_mp3::MpaDecoder>,
    /// When the next sound belongs, if it does not say.
    next_sound: f64,
    pictures: Vec<Picture>,
    sounds: Vec<(f64, Vec<Both>)>,
}

impl Unpack {
    fn new(want: Option<Sound>, from: f64) -> Self {
        let mpeg = want.as_ref().filter(|sound| sound.kind == SoundKind::Mpeg).and_then(|_| {
            let mut about = CodecParameters::new();
            about.for_codec(CODEC_TYPE_MP2).with_sample_rate(RATE);
            symphonia_bundle_mp3::MpaDecoder::try_new(&about, &DecoderOptions::default()).ok()
        });
        Self { from, clock: None, seen: Stream::default(), looked: 0, picture: None, video: Decoder::new(), last_picture: UNSAID, want, heard: Stream::default(), dolby: filmcraft_ac3::Decoder::new(), mpeg, next_sound: from, pictures: Vec::new(), sounds: Vec::new() }
    }

    /// Gives what is ready to the screen's side, and waits when there is enough.
    /// `false` when nobody wants it any more.
    fn hand_over(&mut self, shared: &Shared, with_sound: bool) -> bool {
        let mut ready = hold(shared);
        ready.pictures.extend(self.pictures.drain(..));
        ready.sounds.extend(self.sounds.drain(..));
        while !ready.left && ready.is_enough(with_sound) {
            ready = shared.1.wait(ready).unwrap_or_else(PoisonError::into_inner);
        }
        !ready.left
    }

    fn block(&mut self, clock: Option<Clock>, block: &Block) {
        if let Some(new) = clock {
            // A small step is only rounding, and following it would be heard.
            let same = self.clock.is_some_and(|old| (old.at(new.counts_from) - new.begins).abs() < 0.5);
            if !same {
                self.clock = Some(new);
            }
        }
        if !block.starts_with(&[0, 0, 1, 0xba]) {
            return;
        }
        let mut at = 14 + usize::from(block[13] & 7);
        while at + 9 <= BLOCK && block[at..at + 3] == [0, 0, 1] {
            let end = (at + 6 + usize::from(u16::from_be_bytes([block[at + 4], block[at + 5]]))).min(BLOCK);
            let kind = block[at + 3];
            if matches!(kind, 0xbd | 0xc0..=0xc7 | 0xe0) {
                let time = (block[at + 7] & 0x80 != 0 && at + 14 <= BLOCK).then(|| {
                    let p = &block[at + 9..at + 14];
                    u32::from(p[0] >> 1 & 3) << 30 | u32::from(p[1]) << 22 | u32::from(p[2] >> 1) << 15 | u32::from(p[3]) << 7 | u32::from(p[4] >> 1)
                });
                let bytes = block.get(at + 9 + usize::from(block[at + 8])..end).unwrap_or_default();
                self.packet(kind, time, bytes);
            }
            at = end;
        }
    }

    fn packet(&mut self, kind: u8, count: Option<u32>, bytes: &[u8]) {
        let time = count.map(|count| (self.clock.get_or_insert(Clock { begins: self.from, counts_from: count }).at(count) * 1e6) as i64);
        if kind == 0xe0 {
            self.seen.add(bytes, 0, time);
            return self.look(false);
        }
        let Some(want) = &self.want else { return };
        let (mark, plain) = (want.mark, want.kind == SoundKind::Plain);
        if kind != 0xbd {
            if kind == mark {
                self.heard.add(bytes, 0, time);
                self.mpeg();
            }
            return;
        }
        // Several kinds share a number, and each says which it is in front.
        let [which, _, high, low, sound @ ..] = bytes else { return };
        if *which != mark {
            return;
        }
        // Where in it the first piece of sound that begins here is.
        let first = usize::from(u16::from_be_bytes([*high, *low])).saturating_sub(1);
        if plain {
            self.plain(sound, first.saturating_sub(3), time);
        } else {
            self.heard.add(sound, first, time);
            self.dolby();
        }
    }

    // ---- Pictures ---------------------------------------------------------------

    /// Finds where each picture ends, which is where the next one begins.
    fn look(&mut self, last: bool) {
        while let Some(at) = self.seen.bytes.get(self.looked..).and_then(|rest| rest.windows(4).position(|four| four[..3] == [0, 0, 1])).map(|at| at + self.looked) {
            let code = self.seen.bytes[at + 3];
            // A picture, or something that is said before one.
            if self.picture.is_some() && matches!(code, 0x00 | 0xb3 | 0xb8) {
                self.whole(at);
                continue;
            }
            if code == 0x00 {
                self.picture = Some(at);
            }
            self.looked = at + 4;
        }
        self.looked = self.looked.max(self.seen.bytes.len().saturating_sub(3));
        if last && self.picture.is_some() {
            self.whole(self.seen.bytes.len());
        }
        // Nothing true is this long.
        if self.seen.bytes.len() > 8_000_000 {
            (self.seen, self.looked, self.picture) = (Stream::default(), 0, None);
        }
    }

    fn whole(&mut self, end: usize) {
        let (bytes, time) = self.seen.take(end, self.picture.take().unwrap_or(0));
        self.looked = 0;
        // A damaged picture is left out, and the last one stays a little longer.
        let pictures = self.video.decode(&bytes, time).unwrap_or_default();
        self.keep(pictures);
    }

    fn keep(&mut self, pictures: Vec<Picture>) {
        for mut picture in pictures {
            let (up, down) = picture.info.frame_rate.filter(|(up, down)| *up > 0 && *down > 0).unwrap_or((25, 1));
            let mut lasts = 1e6 * f64::from(down) / f64::from(up);
            if picture.repeat_first_field {
                lasts *= 1.5;
            }
            if picture.pts == UNSAID {
                picture.pts = if self.last_picture == UNSAID { (self.from * 1e6) as i64 } else { self.last_picture };
            }
            self.last_picture = picture.pts + lasts as i64;
            // Those before the moment that was asked for are only needed for the sums.
            if self.last_picture as f64 / 1e6 > self.from {
                self.pictures.push(picture);
            }
        }
    }

    // ---- Sound ------------------------------------------------------------------

    fn hear(&mut self, time: i64, sound: Vec<Both>) {
        let at = if time == UNSAID { self.next_sound } else { time as f64 / 1e6 };
        self.next_sound = at + sound.len() as f64 / f64::from(RATE);
        if self.next_sound > self.from {
            self.sounds.push((at, sound));
        }
    }

    fn dolby(&mut self) {
        loop {
            let Some(skip) = self.heard.bytes.windows(2).position(|two| two == [0x0b, 0x77]) else { return };
            if skip > 0 {
                self.heard.take(skip, 0);
            }
            if self.heard.bytes.len() < 8 {
                return;
            }
            let Ok(about) = filmcraft_ac3::parse_header(&self.heard.bytes) else {
                self.heard.take(2, 0);
                continue;
            };
            if self.heard.bytes.len() < about.frame_bytes {
                return;
            }
            let (bytes, time) = self.heard.take(about.frame_bytes.max(2), 0);
            let sound = match self.dolby.decode(&bytes) {
                Ok(sound) if sound.header.sample_rate == RATE => two_sides(&sound.channels, about.acmod, about.lfeon),
                _ => vec![[0.0; 2]; about.samples()],
            };
            self.hear(time, sound);
        }
    }

    fn mpeg(&mut self) {
        const KILOBITS: [usize; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
        loop {
            let Some(skip) = self.heard.bytes.windows(2).position(|two| two[0] == 0xff && two[1] & 0xfe == 0xfc) else { return };
            if skip > 0 {
                self.heard.take(skip, 0);
            }
            let Some(third) = self.heard.bytes.get(2).copied() else { return };
            let length = KILOBITS.get(usize::from(third >> 4)).map_or(0, |kilobits| 144 * kilobits * 1000 / RATE as usize);
            // Only 48,000 times a second is allowed on a disc.
            if length == 0 || third >> 2 & 3 != 1 {
                self.heard.take(1, 0);
                continue;
            }
            if self.heard.bytes.len() < length {
                return;
            }
            let (bytes, time) = self.heard.take(length, 0);
            let sound = self.mpeg.as_mut().and_then(|mpeg| {
                let heard = mpeg.decode(&Packet::new_from_boxed_slice(0, 0, 1152, bytes.into())).ok()?;
                let channels = heard.spec().channels.count().max(1);
                let mut all = SampleBuffer::<f32>::new(heard.capacity() as u64, *heard.spec());
                all.copy_interleaved_ref(heard);
                Some(all.samples().chunks_exact(channels).map(|one| [one[0], one[channels.min(2) - 1]]).collect())
            });
            self.hear(time, sound.unwrap_or_else(|| vec![[0.0; 2]; 1152]));
        }
    }

    /// Sound that was not made smaller, as whole numbers. A block can end in the
    /// middle of one, so what is left over is held for the next block.
    fn plain(&mut self, sound: &[u8], first: usize, time: Option<i64>) {
        let [_, about, _, sound @ ..] = sound else { return };
        let (whole, moments) = whole(*about);
        let mut held = std::mem::take(&mut self.heard.bytes);
        // After a jump, or when something was lost, what was held goes with nothing.
        let expected = self.next_sound + (held.len() / whole * moments) as f64 / f64::from(RATE);
        let is_new = time.is_some_and(|time| (time as f64 / 1e6 - expected).abs() > 0.005);
        let mut skip = 0;
        if is_new {
            held.clear();
            skip = first % whole;
        }
        held.extend_from_slice(sound.get(skip..).unwrap_or_default());
        // Some programs that make discs do not say truly where it begins. The wrong
        // place gives a loud hiss, which goes up and down far more.
        let rough = |held: &[u8]| plain(held, *about).windows(2).map(|two| (two[1][0] - two[0][0]).abs()).sum::<f32>();
        if moments == 2 && held.len() > whole && rough(&held[whole / 2..]) * 2.0 < rough(&held) {
            held.drain(..whole / 2);
        }
        self.heard.bytes = held.split_off(held.len() - held.len() % whole);
        self.hear(time.filter(|_| is_new).unwrap_or(UNSAID), plain(&held, *about));
    }

    fn end(&mut self) {
        self.look(true);
        let rest = self.video.flush();
        self.keep(rest);
    }
}

/// How many bytes of plain sound belong together, and how many moments they are.
fn whole(about: u8) -> (usize, usize) {
    let channels = usize::from(about & 7) + 1;
    match about >> 6 {
        0 => (channels * 2, 1),
        1 => (channels * 5, 2),
        _ => (channels * 6, 2),
    }
}

/// Twice as many moments in a second as the others have.
fn is_quick(about: u8) -> bool {
    about >> 4 & 3 == 1
}

/// Sound that is only numbers. In fine sound two moments come together: the larger
/// parts of all their numbers, and then the smallest parts, which nobody would hear.
fn plain(sound: &[u8], about: u8) -> Vec<Both> {
    let channels = usize::from(about & 7) + 1;
    let part = |two: &[u8]| f32::from(i16::from_be_bytes([two[0], two[1]])) / 32_768.0;
    let (whole, moments) = whole(about);
    let moments = sound.chunks_exact(whole).flat_map(|all| all[..channels * 2 * moments].chunks_exact(channels * 2));
    moments.step_by(if is_quick(about) { 2 } else { 1 }).map(|one| [part(one), part(&one[(channels.min(2) - 1) * 2..])]).collect()
}

/// Puts the sound for a whole room into two loudspeakers. Voices are in the middle.
fn two_sides(channels: &[Vec<f32>], mode: u8, low: bool) -> Vec<Both> {
    const SIDE: f32 = 0.707;
    let (left, right, both) = ([1.0, 0.0], [0.0, 1.0], [SIDE, SIDE]);
    // In the order that they come: left, right, middle, low, and then those behind.
    let mut parts: Vec<Both> = match mode {
        0 | 2 => vec![left, right],
        1 => vec![[1.0, 1.0]],
        3 => vec![left, right, both],
        4 => vec![left, right, [0.5, 0.5]],
        5 => vec![left, right, both, [0.5, 0.5]],
        6 => vec![left, right, [SIDE, 0.0], [0.0, SIDE]],
        _ => vec![left, right, both, [SIDE, 0.0], [0.0, SIDE]],
    };
    if low {
        // Small loudspeakers only rattle with it.
        parts.insert(match mode { 1 => 1, 3 | 5 | 7 => 3, _ => 2 }, [0.0, 0.0]);
    }
    let less = if parts.len() > 2 { 0.75 } else { 1.0 };
    let count = channels.iter().map(Vec::len).min().unwrap_or(0);
    (0..count)
        .map(|index| channels.iter().zip(&parts).fold([0.0; 2], |sum, (channel, part)| [sum[0] + channel[index] * part[0] * less, sum[1] + channel[index] * part[1] * less]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn titles() -> Vec<companion_disc::film::Title> {
        companion_disc::film::films(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../disc/tests/film")).unwrap()
    }

    /// Everything from one moment on: when each picture is, and the sound.
    fn all(title: usize, sound: usize, from: f64) -> (Vec<f64>, Vec<Both>) {
        let flow = Flow::start(Film::open(&titles()[title].path).unwrap(), sound, from);
        let (mut pictures, mut sounds, mut next) = (Vec::new(), Vec::new(), from);
        while !flow.is_over(f64::NEG_INFINITY) {
            assert!(!flow.has_failed());
            pictures.extend(flow.picture(f64::INFINITY).map(|picture| picture.pts as f64 / 1e6));
            sounds.extend(flow.sound(&mut next).unwrap_or_default());
        }
        (pictures, sounds)
    }

    /// How high a plain tone is, by counting how often it goes up through nothing.
    fn height(sound: &[Both]) -> f64 {
        let part = &sound[sound.len() / 4..sound.len() * 3 / 4];
        part.windows(2).filter(|two| two[0][0] < 0.0 && two[1][0] >= 0.0).count() as f64 / (part.len() as f64 / f64::from(RATE))
    }

    #[test]
    fn a_whole_film_comes_out_in_order() {
        for (title, sound, tone) in [(0, 0, 440.0), (0, 1, 880.0), (1, 0, 300.0), (1, 1, 600.0)] {
            let (pictures, heard) = all(title, sound, 0.0);
            assert!((pictures.len() as i32 - 300).abs() <= 2, "{}", pictures.len());
            assert!(pictures.windows(2).all(|two| (two[1] - two[0] - 0.04).abs() < 0.021), "{title}: {pictures:?}");
            assert!(pictures[0] < 0.6 && (heard.len() as f64 / f64::from(RATE) - 12.0).abs() < 0.8, "{} {}", pictures[0], heard.len());
            assert!((height(&heard) - tone).abs() < 6.0, "{title} {sound}: {}", height(&heard));
        }
    }

    #[test]
    fn it_begins_where_it_is_told() {
        for title in [0, 1] {
            for from in [0.7, 4.0, 7.3, 11.0] {
                let (pictures, heard) = all(title, 0, from);
                assert!((pictures[0] - from).abs() < 0.09, "{from}: {}", pictures[0]);
                assert!((heard.len() as f64 / f64::from(RATE) - (12.0 - from)).abs() < 0.8, "{from}: {}", heard.len());
            }
        }
    }

    #[test]
    fn plain_sound_is_read_whatever_its_fineness() {
        let large = [0x40, 0, 0xc0, 0, 0x20, 0, 0xe0, 0];
        for (about, small) in [(0x01, 0), (0x41, 2), (0x81, 4)] {
            let sound = [&large[..], &[7; 4][..small]].concat().repeat(3);
            assert_eq!(plain(&sound, about), [[0.5, -0.5], [0.25, -0.25]].repeat(3), "{about}");
        }
        assert_eq!(plain(&[0x40, 0, 0x20, 0], 0x00), [[0.5; 2], [0.25; 2]], "one loudspeaker is heard on both sides");
        // A block can end in the middle, and one can be lost to a scratch.
        let want = Sound { kind: SoundKind::Plain, mark: 0xa0, language: String::new() };
        let mut unpack = Unpack::new(Some(want), 0.0);
        let all = large.repeat(4);
        for (first, part, time) in [(0, &all[..13], 0), (3, &all[13..19], 60), (1, &all[27..], 90_000)] {
            unpack.plain(&[&[0, 0x01, 0x80], part].concat(), first, Some(time));
        }
        let heard: Vec<Both> = unpack.sounds.iter().flat_map(|(_, sound)| sound.clone()).collect();
        assert_eq!(heard, [[0.5, -0.5], [0.25, -0.25], [0.5, -0.5], [0.25, -0.25], [0.25, -0.25]]);
        assert_eq!(unpack.sounds.last().unwrap().0, 0.09);
    }

    #[test]
    fn voices_in_the_middle_are_heard_on_both_sides() {
        let middle = [vec![0.0; 4], vec![0.0; 4], vec![1.0; 4], vec![1.0; 4], vec![0.0; 4], vec![0.0; 4]];
        let heard = two_sides(&middle, 7, true);
        assert!(heard.len() == 4 && heard.iter().all(|both| both[0] == both[1] && both[0] > 0.5 && both[0] < 0.6), "the low one is left out");
        assert_eq!(two_sides(&[vec![0.5], vec![-0.5]], 2, false), [[0.5, -0.5]]);
    }
}
