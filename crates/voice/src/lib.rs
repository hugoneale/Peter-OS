//! A realistic voice and speech recognition that run on this computer. Nothing
//! that is said is recorded, kept or sent anywhere by this part of the program.

pub mod download;
pub mod spoken;

#[cfg(target_os = "linux")]
mod ears;
#[cfg(target_os = "linux")]
mod mouth;
#[cfg(target_os = "linux")]
pub use engine::Speech;

#[cfg(not(target_os = "linux"))]
mod missing;
#[cfg(not(target_os = "linux"))]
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

#[cfg(target_os = "linux")]
mod engine {
    use crate::{Heard, VOICES, download, ears::Ears, mouth::Mouth};
    use std::{path::PathBuf, sync::Arc};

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

        /// Whether the voice files have been downloaded.
        pub fn is_ready(&self) -> bool {
            download::is_complete(&self.folder)
        }

        /// `rate` runs from -10, slow, to 10, fast.
        pub fn say(&self, text: &str, voice: &str, rate: i32) {
            let voice = VOICES.iter().find(|v| v.name == voice).unwrap_or(&VOICES[0]);
            let speed = 1.0 + rate.clamp(-10, 10) as f32 * 0.04;
            self.mouth.say(text, voice.id, speed);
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
