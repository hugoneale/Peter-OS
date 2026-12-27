//! A realistic voice and speech recognition that run on this computer. Nothing
//! that is said is recorded, kept or sent anywhere by this part of the program.
// The Windows stand-in for the speech crate has only the settings that are used.
#![cfg_attr(windows, allow(clippy::needless_update))]

pub mod download;
pub mod spoken;

#[cfg(any(target_os = "linux", windows))]
mod ears;
#[cfg(any(target_os = "linux", windows))]
mod mouth;
#[cfg(windows)]
mod sherpa;
#[cfg(any(target_os = "linux", windows))]
pub use engine::Speech;

#[cfg(not(any(target_os = "linux", windows)))]
mod missing;
#[cfg(not(any(target_os = "linux", windows)))]
pub use missing::Speech;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Heard {
    /// The microphone is open. The person can speak now.
    Ready,
    Words(String),
    /// Nobody has spoken for a long time, so listening has ended.
    Silence,
    /// Listening cannot work, with a plain reason.
    Trouble(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VoiceChoice {
    pub name: &'static str,
    pub about: &'static str,
    id: i32,
}

/// British voices from Kokoro.
pub const VOICES: [VoiceChoice; 4] = [
    VoiceChoice { name: "Emma", about: "A warm woman's voice", id: 21 },
    VoiceChoice { name: "Isabella", about: "A bright woman's voice", id: 22 },
    VoiceChoice { name: "George", about: "A calm man's voice", id: 26 },
    VoiceChoice { name: "Fable", about: "A lively man's voice", id: 25 },
];

#[cfg(any(target_os = "linux", windows))]
mod engine {
    use crate::{Heard, VOICES, download, ears, ears::Ears, mouth, mouth::Mouth};
    use std::{path::PathBuf, sync::Arc};

    fn chosen(voice: &str, rate: i32) -> (i32, f32) {
        let voice = VOICES.iter().find(|v| v.name == voice).unwrap_or(&VOICES[0]);
        // Whoever listens all day follows speech at twice the usual speed.
        let step = if rate > 0 { 0.1 } else { 0.04 };
        (voice.id, 1.0 + rate.clamp(-10, 10) as f32 * step)
    }

    pub struct Speech {
        folder: PathBuf,
        mouth: Arc<Mouth>,
        ears: Option<Ears>,
    }

    impl Speech {
        pub const POSSIBLE: bool = true;

        pub fn new(folder: PathBuf) -> Self {
            Self { mouth: Arc::new(Mouth::new(folder.clone())), folder, ears: None }
        }

        /// Whether the voice files have been downloaded, and can be used.
        pub fn is_ready(&self) -> bool {
            let downloaded = download::is_complete(&self.folder);
            #[cfg(windows)]
            let downloaded = downloaded && crate::sherpa::load(&download::library(&self.folder));
            downloaded
        }

        /// The files may only just have arrived, with nothing having asked yet.
        fn load_library(&self) {
            #[cfg(windows)]
            self.is_ready();
        }

        /// False when the files are here but this computer will not load the speech
        /// library, so the computer's own voice and hearing must be used instead.
        pub fn is_possible(&self) -> bool {
            self.is_ready() || !download::is_complete(&self.folder)
        }

        /// `rate` runs from -10, slow, to 10, fast.
        pub fn say(&self, text: &str, voice: &str, rate: i32) {
            self.load_library();
            let (voice, speed) = chosen(voice, rate);
            self.mouth.say(text, voice, speed);
        }

        /// What `say` would play, as sound at `hertz`, for trying the voice out.
        pub fn render(&self, text: &str, voice: &str, rate: i32, hertz: u32) -> Option<Vec<f32>> {
            let (voice, speed) = chosen(voice, rate);
            self.is_ready().then(|| mouth::render(&self.folder, text, voice, speed, hertz))?
        }

        /// What the listening makes of a recording, for trying it out without a microphone.
        pub fn write_down(&self, samples: &[f32], hertz: u32) -> Option<Vec<String>> {
            self.is_ready().then(|| ears::write_down(&self.folder, samples, hertz))?
        }

        pub fn warm(&self) {
            if self.is_ready() {
                self.mouth.warm();
            }
        }

        pub fn stop(&self) {
            self.mouth.stop();
        }

        pub fn is_speaking(&self) -> bool {
            self.mouth.is_speaking()
        }

        /// How loud the conversation is right now, from 0 to 1.
        pub fn level(&self) -> f32 {
            if self.is_speaking() { self.mouth.level() } else { self.ears.as_ref().map_or(0.0, Ears::level) }
        }

        /// Opens the microphone until `stop_listening`. It is ignored while the
        /// assistant speaks, so it never answers itself.
        pub fn listen(&mut self, wake: impl Fn() + Send + 'static) {
            self.load_library();
            self.ears = Some(Ears::open(self.folder.clone(), self.mouth.clone(), wake));
        }

        pub fn stop_listening(&mut self) {
            self.ears = None;
        }

        pub fn heard(&self) -> Option<Heard> {
            self.ears.as_ref()?.heard()
        }
    }
}
