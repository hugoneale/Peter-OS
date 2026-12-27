//! The loudspeaker, which is also the clock of the film.

use super::unpack::RATE;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

type Both = [f32; 2];

/// What waits to be heard, and when in the film it belongs.
struct Waiting {
    sound: VecDeque<Both>,
    /// How many of those, where they begin, and how much of the film passes with each.
    spans: VecDeque<(usize, f64, f64)>,
    running: bool,
    /// What was last handed to the loudspeaker: from, until, when that is heard, and how fast.
    heard: (f64, f64, Instant, f64),
    rate: u32,
}

impl Waiting {
    fn new(rate: u32, at: f64) -> Self {
        Self { sound: VecDeque::new(), spans: VecDeque::new(), running: true, heard: (at, at, Instant::now(), 0.0), rate }
    }

    /// Fills this much for the loudspeaker, which is heard after `late`.
    fn fill(&mut self, count: usize, late: Duration, mut put: impl FnMut(usize, Both)) {
        let mut done = 0;
        if self.running {
            let first = self.spans.front().map(|(_, at, each)| (*at, *each));
            let mut until = None;
            while done < count {
                let Some((left, at, each)) = self.spans.front_mut() else { break };
                let some = (*left).min(count - done);
                for sound in self.sound.drain(..some) {
                    put(done, sound);
                    done += 1;
                }
                *left -= some;
                *at += some as f64 * *each;
                until = Some(*at);
                if *left == 0 {
                    self.spans.pop_front();
                }
            }
            if let (Some((from, each)), Some(until)) = (first, until) {
                self.heard = (from, until, Instant::now() + late, each * f64::from(self.rate));
            }
        }
        (done..count).for_each(|index| put(index, [0.0; 2]));
    }
}

type Shared = Arc<Mutex<Waiting>>;

fn hold(shared: &Shared) -> MutexGuard<'_, Waiting> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Speaker {
    shared: Shared,
    stream: Option<cpal::Stream>,
    /// The loudspeaker was taken away.
    lost: Arc<AtomicBool>,
    /// Ends the thread that stands in for a loudspeaker.
    left: Arc<AtomicBool>,
    /// The last one given, and how far on from it the next one for the loudspeaker is.
    last: Both,
    part: f64,
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.left.store(true, Relaxed);
    }
}

impl Speaker {
    pub fn new(silent: bool, at: f64) -> Self {
        let shared = Arc::new(Mutex::new(Waiting::new(RATE, at)));
        let mut speaker = Self { shared, stream: None, lost: Arc::default(), left: Arc::default(), last: [0.0; 2], part: 0.0 };
        if silent || !speaker.open() {
            speaker.pretend();
        }
        speaker
    }

    fn open(&mut self) -> bool {
        let (shared, lost) = (self.shared.clone(), Arc::new(AtomicBool::new(false)));
        let make = || {
            let device = cpal::default_host().default_output_device()?;
            let config = device.default_output_config().ok()?.config();
            let (channels, rate) = (usize::from(config.channels.max(1)), config.sample_rate);
            let gone = lost.clone();
            let play = move |out: &mut [f32], about: &cpal::OutputCallbackInfo| {
                let times = about.timestamp();
                let late = times.playback.duration_since(times.callback);
                let count = out.len() / channels;
                hold(&shared).fill(count, late.min(Duration::from_millis(400)), |index, [left, right]| {
                    let frame = &mut out[index * channels..][..channels];
                    match frame {
                        [one] => *one = (left + right) / 2.0,
                        [first, second, rest @ ..] => {
                            (*first, *second) = (left, right);
                            rest.fill(0.0);
                        }
                        [] => {}
                    }
                });
            };
            let stream = device.build_output_stream(config, play, move |_| gone.store(true, Relaxed), None).ok()?;
            stream.play().ok()?;
            Some((stream, rate))
        };
        let Some((stream, rate)) = make() else { return false };
        hold(&self.shared).rate = rate;
        (self.stream, self.lost) = (Some(stream), lost);
        true
    }

    /// Without a loudspeaker the film still has to go on, at its own pace.
    fn pretend(&mut self) {
        let (shared, left) = (self.shared.clone(), self.left.clone());
        hold(&shared).rate = RATE;
        std::thread::spawn(move || {
            let (start, mut given) = (Instant::now(), 0u64);
            while !left.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let due = (start.elapsed().as_secs_f64() * f64::from(RATE)) as u64;
                hold(&shared).fill((due - given) as usize, Duration::ZERO, |_, _| {});
                given = due;
            }
        });
    }

    /// Finds another one when headphones are pulled out.
    pub fn mend(&mut self) {
        if self.lost.swap(false, Relaxed) {
            self.stream = None;
            if !self.open() {
                self.pretend();
            }
        }
    }

    pub fn run(&self, on: bool) {
        let mut waiting = hold(&self.shared);
        let now = place(&waiting);
        waiting.running = on;
        waiting.heard = (now, now, Instant::now(), 0.0);
    }

    /// Forgets what was waiting, and goes on from here.
    pub fn begin(&self, at: f64) {
        let mut waiting = hold(&self.shared);
        waiting.sound.clear();
        waiting.spans.clear();
        waiting.heard = (at, at, Instant::now(), 0.0);
    }

    /// How many seconds of sound are waiting.
    pub fn ready(&self) -> f64 {
        let waiting = hold(&self.shared);
        waiting.sound.len() as f64 / f64::from(waiting.rate)
    }

    /// Where the film is, by what is being heard now.
    pub fn now(&self) -> f64 {
        place(&hold(&self.shared))
    }

    /// `sound` begins at `from`, and the film goes `speed` times as fast as it was made.
    pub fn give(&mut self, sound: &[Both], from: f64, speed: f64) {
        let mut waiting = hold(&self.shared);
        let step = f64::from(RATE) / f64::from(waiting.rate);
        let before = waiting.sound.len();
        // Loudspeakers often count 44,100 to the second, so new ones are made between.
        for next in sound {
            while self.part < 1.0 {
                let near = self.part as f32;
                let between = [0, 1].map(|side| self.last[side] + (next[side] - self.last[side]) * near);
                waiting.sound.push_back(between);
                self.part += step;
            }
            self.part -= 1.0;
            self.last = *next;
        }
        let (count, rate) = (waiting.sound.len() - before, f64::from(waiting.rate));
        if count > 0 {
            waiting.spans.push_back((count, from, speed / rate));
        }
    }
}

fn place(waiting: &Waiting) -> f64 {
    let (from, until, when, speed) = waiting.heard;
    let passed = match Instant::now().checked_duration_since(when) {
        Some(since) => since.as_secs_f64(),
        None => -(when - Instant::now()).as_secs_f64(),
    };
    (from + passed * speed).min(until).max(from - 0.5).max(0.0)
}

/// Makes sound slower or quicker without making it deeper or higher: short pieces
/// are laid over each other where they fit best.
#[derive(Default)]
pub struct Stretch {
    held: Vec<Both>,
    tail: Vec<Both>,
    /// Where in the film what is held begins.
    at: f64,
    part: f64,
}

const PIECE: usize = 1_920;
const OVER: usize = 480;
const SEEK: usize = 720;

impl Stretch {
    /// Changes the sound, which ends at `end` in the film. Says where the new sound
    /// begins, and how fast the film goes with it.
    pub fn pass(&mut self, sound: &mut Vec<Both>, end: f64, speed: f64) -> (f64, f64) {
        let start = end - sound.len() as f64 / f64::from(RATE);
        if (speed - 1.0).abs() < 0.01 {
            // What was held from before goes first.
            let held = std::mem::take(&mut self.held);
            self.tail.clear();
            let start = start - held.len() as f64 / f64::from(RATE);
            sound.splice(..0, held);
            return (start, 1.0);
        }
        if self.held.is_empty() {
            self.at = start;
        }
        self.held.append(sound);
        let from = self.at;
        while self.held.len() >= PIECE + SEEK + (speed * PIECE as f64) as usize {
            let best = if self.tail.is_empty() { 0 } else { self.best() };
            let piece = &self.held[best..best + PIECE];
            for (index, new) in piece[..OVER].iter().enumerate() {
                let near = index as f32 / OVER as f32;
                let old = self.tail.get(index).unwrap_or(new);
                sound.push([0, 1].map(|side| old[side] * (1.0 - near) + new[side] * near));
            }
            sound.extend_from_slice(&piece[OVER..PIECE - OVER]);
            self.tail = piece[PIECE - OVER..].to_vec();
            let step = (PIECE - OVER) as f64 * speed + self.part;
            self.part = step.fract();
            self.held.drain(..step as usize);
            self.at += step.trunc() / f64::from(RATE);
        }
        (from, speed)
    }

    /// Where the next piece is most like the end of the last one.
    fn best(&self) -> usize {
        let alike = |from: usize| {
            let (mut both, mut size) = (0f32, 1e-6f32);
            for index in (0..OVER).step_by(4) {
                let (old, new) = (self.tail[index], self.held[from + index]);
                let (old, new) = (old[0] + old[1], new[0] + new[1]);
                both += old * new;
                size += new * new;
            }
            both / size.sqrt()
        };
        (0..SEEK).step_by(4).max_by(|a, b| alike(*a).total_cmp(&alike(*b))).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slower_sound_is_as_high_as_before() {
        for speed in [0.75, 1.5] {
            let mut stretch = Stretch::default();
            let (mut out, mut end, mut last) = (Vec::new(), 0.0, 0.0);
            for block in 0..200usize {
                let mut sound: Vec<Both> = (0..1_152).map(|index| [(((block * 1_152 + index) as f32) * 0.05).sin() * 0.5; 2]).collect();
                end += sound.len() as f64 / f64::from(RATE);
                let (from, as_fast) = stretch.pass(&mut sound, end, speed);
                assert!(as_fast == speed && (sound.is_empty() || (from - last).abs() < 0.001), "{from} {last}");
                last += sound.len() as f64 * speed / f64::from(RATE);
                out.extend(sound);
            }
            let ups = out.windows(2).filter(|two| two[0][0] < 0.0 && two[1][0] >= 0.0).count() as f64;
            let height = ups / out.len() as f64 * std::f64::consts::TAU;
            assert!((height - 0.05).abs() < 0.002, "{speed}: {height}");
            let much = 200.0 * 1_152.0 / out.len() as f64;
            assert!((much - speed).abs() < 0.05, "{speed}: {much}");
        }
    }

    #[test]
    fn the_clock_goes_by_what_is_heard() {
        let mut waiting = Waiting::new(1_000, 5.0);
        waiting.sound.extend([[0.1; 2]; 300]);
        waiting.spans.extend([(100, 5.0, 0.001), (200, 5.1, 0.002)]);
        let mut count = 0;
        waiting.fill(200, Duration::ZERO, |_, sound| count += usize::from(sound[0] > 0.0));
        assert!(count == 200 && (waiting.heard.0, waiting.heard.1) == (5.0, 5.3), "{:?}", waiting.heard);
        waiting.running = false;
        waiting.fill(50, Duration::ZERO, |_, sound| assert_eq!(sound, [0.0; 2]));
        assert_eq!(waiting.sound.len(), 100, "nothing is lost while it waits");
    }
}
