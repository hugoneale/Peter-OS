//! Speaks. Sentences are made one at a time and played as soon as each is ready.

#[cfg(windows)]
use crate::sherpa as sherpa_onnx;
use crate::{download::VOICE, spoken};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use loqui_g2p::{Dialect, G2p, OovFallback};
use sherpa_onnx::{
    GenerationConfig, LinearResampler, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig, OfflineTtsModelConfig,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

struct Order {
    text: String,
    voice: i32,
    speed: f32,
    number: u64,
}

#[derive(Default)]
struct Shared {
    /// Sound waiting to be played.
    waiting: Mutex<VecDeque<f32>>,
    /// Counts up with every request. Work for an older number is abandoned.
    newest: AtomicU64,
    speaking: AtomicBool,
    level: AtomicU32,
}

pub struct Mouth {
    orders: Sender<Order>,
    shared: Arc<Shared>,
}

impl Mouth {
    pub fn new(folder: PathBuf) -> Self {
        let (orders, receive) = channel();
        let shared = Arc::<Shared>::default();
        let inside = shared.clone();
        std::thread::spawn(move || {
            work(&folder, &receive, &inside);
            inside.speaking.store(false, Ordering::Relaxed);
        });
        Self { orders, shared }
    }

    pub fn say(&self, text: &str, voice: i32, speed: f32) {
        self.stop();
        self.shared.speaking.store(true, Ordering::Relaxed);
        let number = self.shared.newest.load(Ordering::Relaxed);
        if self.orders.send(Order { text: text.to_owned(), voice, speed, number }).is_err() {
            self.shared.speaking.store(false, Ordering::Relaxed);
        }
    }

    /// Gets the voice ready, so the first words are not kept waiting.
    pub fn warm(&self) {
        let number = self.shared.newest.load(Ordering::Relaxed);
        let _ = self.orders.send(Order { text: String::new(), voice: 0, speed: 1.0, number });
    }

    pub fn stop(&self) {
        self.shared.newest.fetch_add(1, Ordering::Relaxed);
        self.shared.waiting.lock().unwrap().clear();
        self.shared.speaking.store(false, Ordering::Relaxed);
    }

    pub fn is_speaking(&self) -> bool {
        self.shared.speaking.load(Ordering::Relaxed)
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }
}

fn load(folder: &Path) -> Option<OfflineTts> {
    let file = |name: &str| Some(folder.join(VOICE).join(name).to_string_lossy().into_owned());
    let kokoro = OfflineTtsKokoroModelConfig {
        model: file("model.onnx"),
        voices: file("voices.bin"),
        tokens: file("tokens.txt"),
        lexicon: file("lexicon-gb-en.txt"),
        length_scale: 1.0,
        ..Default::default()
    };
    // Leaves some of the computer free, so the screen keeps moving.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).clamp(2, 6);
    let model = OfflineTtsModelConfig { kokoro, num_threads: threads as i32, ..Default::default() };
    OfflineTts::create(&OfflineTtsConfig { model, ..Default::default() })
}

/// One sentence as sound at `rate`, with a short pause after it. Empty if it could not be made.
fn make(tts: &OfflineTts, sounds: &G2p, sentence: &str, voice: i32, speed: f32, rate: u32) -> Vec<f32> {
    let phonemes = sounds.phonemize(sentence).chars().map(|c| c as i32).collect();
    let options = GenerationConfig { sid: voice, speed, phoneme_codepoints: Some(vec![phonemes]), ..Default::default() };
    let Some(audio) = tts.generate_with_config("", &options, None::<fn(&[f32], f32) -> bool>) else { return Vec::new() };
    let resampled = LinearResampler::create(audio.sample_rate(), rate as i32).map(|r| r.resample(audio.samples(), true));
    let mut samples = resampled.unwrap_or_default();
    samples.extend(std::iter::repeat_n(0.0, rate as usize / 7));
    samples
}

/// The same sound as `say` plays, kept instead, for trying the voice out.
pub fn render(folder: &Path, text: &str, voice: i32, speed: f32, rate: u32) -> Option<Vec<f32>> {
    let (tts, sounds) = load(folder).zip(G2p::new(Dialect::British, OovFallback::Neural).ok())?;
    Some(spoken::sentences(text).iter().flat_map(|sentence| make(&tts, &sounds, sentence, voice, speed, rate)).collect())
}

fn work(folder: &Path, orders: &Receiver<Order>, shared: &Arc<Shared>) {
    let mut tools: Option<(OfflineTts, G2p)> = None;
    let mut speaker: Option<(cpal::Stream, u32)> = None;
    loop {
        let order = match orders.recv_timeout(Duration::from_secs(8)) {
            Ok(order) => order,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // Lets go of the speakers, so a change of headphones is noticed.
                speaker = None;
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let current = || shared.newest.load(Ordering::Relaxed) == order.number;
        let finish = || {
            if current() {
                shared.speaking.store(false, Ordering::Relaxed);
            }
        };
        if !current() {
            continue;
        }
        if tools.is_none() {
            tools = load(folder).zip(G2p::new(Dialect::British, OovFallback::Neural).ok());
        }
        if speaker.is_none() {
            speaker = open_speaker(shared);
        }
        let (Some((tts, sounds)), Some((_, rate))) = (&tools, &speaker) else {
            finish();
            continue;
        };
        for sentence in spoken::sentences(&order.text) {
            if !current() {
                break;
            }
            let samples = make(tts, sounds, &sentence, order.voice, order.speed, *rate);
            // Checked with the queue held, so stopped speech can never slip in.
            let mut waiting = shared.waiting.lock().unwrap();
            if current() {
                waiting.extend(samples);
                waiting.extend(std::iter::repeat_n(0.0, *rate as usize / 7));
            }
        }
        while current() && !shared.waiting.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(30));
        }
        finish();
    }
}

fn open_speaker(shared: &Arc<Shared>) -> Option<(cpal::Stream, u32)> {
    let device = cpal::default_host().default_output_device()?;
    let config = device.default_output_config().ok()?.config();
    let channels = usize::from(config.channels.max(1));
    let shared = shared.clone();
    let play = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
        let mut waiting = shared.waiting.lock().unwrap();
        let mut loudest = 0f32;
        for frame in out.chunks_mut(channels) {
            let sample = waiting.pop_front().unwrap_or(0.0);
            loudest = loudest.max(sample.abs());
            frame.fill(sample);
        }
        shared.level.store((loudest * 1.6).min(1.0).to_bits(), Ordering::Relaxed);
    };
    let stream = device.build_output_stream(config, play, |_| {}, None).ok()?;
    stream.play().ok()?;
    Some((stream, config.sample_rate))
}
