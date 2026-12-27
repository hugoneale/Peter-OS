//! Listens. The microphone stays open for the whole conversation. A small model
//! notices when somebody has finished speaking, and another writes down the words.

#[cfg(windows)]
use crate::sherpa as sherpa_onnx;
use crate::{
    Heard,
    download::{DETECTOR, RECOGNISER},
    mouth::Mouth,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use sherpa_onnx::{
    LinearResampler, OfflineModelConfig, OfflineMoonshineModelConfig, OfflineRecognizer, OfflineRecognizerConfig,
    SileroVadModelConfig, VadModelConfig, VoiceActivityDetector,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

const RATE: i32 = 16_000;
/// How long a pause may be before the turn is over. Older people often pause
/// longer in the middle of a sentence, so this is generous.
const PAUSE: f32 = 1.1;
const LONGEST_SILENCE: Duration = Duration::from_secs(180);

pub struct Ears {
    heard: Receiver<Heard>,
    stop: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
}

impl Ears {
    pub fn open(folder: PathBuf, mouth: Arc<Mouth>, wake: impl Fn() + Send + 'static) -> Self {
        let (send, heard) = channel();
        let (stop, level) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (stopped, loudness) = (stop.clone(), level.clone());
        std::thread::spawn(move || {
            let tell = |heard| {
                let _ = send.send(heard);
                wake();
            };
            if let Err(why) = listen(&folder, &mouth, &stopped, &loudness, &tell) {
                tell(Heard::Trouble(why.into()));
            }
        });
        Self { heard, stop, level }
    }

    pub fn heard(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn load(folder: &Path) -> Option<(VoiceActivityDetector, OfflineRecognizer)> {
    let path = |path: PathBuf| Some(path.to_string_lossy().into_owned());
    let silero_vad = SileroVadModelConfig {
        model: path(folder.join(DETECTOR)),
        threshold: 0.5,
        min_silence_duration: PAUSE,
        min_speech_duration: 0.25,
        window_size: 512,
        max_speech_duration: 30.0,
    };
    let detector = VadModelConfig { silero_vad, sample_rate: RATE, num_threads: 1, ..Default::default() };
    let words = folder.join(RECOGNISER);
    let moonshine = OfflineMoonshineModelConfig {
        encoder: path(words.join("encoder_model.ort")),
        merged_decoder: path(words.join("decoder_model_merged.ort")),
        ..Default::default()
    };
    let model_config = OfflineModelConfig { moonshine, tokens: path(words.join("tokens.txt")), num_threads: 2, ..Default::default() };
    let recogniser = OfflineRecognizer::create(&OfflineRecognizerConfig { model_config, ..Default::default() })?;
    Some((VoiceActivityDetector::create(&detector, 40.0)?, recogniser))
}

/// The words of the next thing that was said, once it is finished.
fn next_words(detector: &VoiceActivityDetector, recogniser: &OfflineRecognizer) -> Option<String> {
    while let Some(speech) = detector.front() {
        let recording = recogniser.create_stream();
        recording.accept_waveform(RATE, speech.samples());
        detector.pop();
        recogniser.decode(&recording);
        let words = recording.get_result().map(|result| result.text.trim().to_owned()).unwrap_or_default();
        // A cough or a door can come out as a single letter or a full stop.
        if words.chars().filter(|c| c.is_alphanumeric()).count() > 1 {
            return Some(words);
        }
    }
    None
}

/// What the listening would make of a recording, for trying it out without a microphone.
pub fn write_down(folder: &Path, samples: &[f32], rate: u32) -> Option<Vec<String>> {
    let (detector, recogniser) = load(folder)?;
    let mut sound = LinearResampler::create(rate as i32, RATE)?.resample(samples, true);
    // The quiet afterwards is what says that the speaker has finished.
    sound.extend(std::iter::repeat_n(0.0, (PAUSE * 2.0 * RATE as f32) as usize));
    let mut heard = Vec::new();
    for window in sound.as_chunks::<512>().0 {
        detector.accept_waveform(window);
        heard.extend(std::iter::from_fn(|| next_words(&detector, &recogniser)));
    }
    Some(heard)
}

fn listen(folder: &Path, mouth: &Mouth, stop: &AtomicBool, level: &AtomicU32, tell: &dyn Fn(Heard)) -> Result<(), &'static str> {
    const NO_MICROPHONE: &str = "I can't find a microphone. Please check it is plugged in. You can type instead.";
    let (detector, recogniser) = load(folder).ok_or("The listening files are damaged. Please download the voice again in Settings.")?;
    let device = cpal::default_host().default_input_device().ok_or(NO_MICROPHONE)?;
    let config = device.default_input_config().map_err(|_| NO_MICROPHONE)?.config();
    let resampler = LinearResampler::create(config.sample_rate as i32, RATE).ok_or(NO_MICROPHONE)?;
    let channels = usize::from(config.channels.max(1));
    let (send, sound) = channel::<Vec<f32>>();
    let hear = move |data: &[f32], _: &cpal::InputCallbackInfo| {
        let mono = data.chunks(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect();
        let _ = send.send(mono);
    };
    let stream = device.build_input_stream(config, hear, |_| {}, None).map_err(|_| NO_MICROPHONE)?;
    stream.play().map_err(|_| NO_MICROPHONE)?;
    tell(Heard::Ready);

    let mut chunk: Vec<f32> = Vec::new();
    let mut quiet_since = Instant::now();
    let mut spoke_at = None;
    while !stop.load(Ordering::Relaxed) {
        let Ok(samples) = sound.recv_timeout(Duration::from_millis(500)) else {
            if quiet_since.elapsed() > LONGEST_SILENCE {
                return Err("The microphone has stopped sending sound. Please check it, then try again.");
            }
            continue;
        };
        if mouth.is_speaking() {
            spoke_at = Some(Instant::now());
        }
        // The end of our own voice can still be echoing in the room.
        if spoke_at.is_some_and(|at| at.elapsed() < Duration::from_millis(350)) {
            chunk.clear();
            detector.reset();
            quiet_since = Instant::now();
            level.store(0, Ordering::Relaxed);
            continue;
        }
        let loudest = samples.iter().fold(0f32, |most, s| most.max(s.abs()));
        level.store((loudest * 2.5).min(1.0).to_bits(), Ordering::Relaxed);
        chunk.extend(resampler.resample(&samples, false));
        while chunk.len() >= 512 {
            let window: Vec<f32> = chunk.drain(..512).collect();
            detector.accept_waveform(&window);
        }
        if detector.detected() {
            quiet_since = Instant::now();
        }
        while let Some(words) = next_words(&detector, &recogniser) {
            if !stop.load(Ordering::Relaxed) {
                tell(Heard::Words(words));
            }
        }
        if quiet_since.elapsed() > LONGEST_SILENCE {
            tell(Heard::Silence);
            return Ok(());
        }
    }
    Ok(())
}
