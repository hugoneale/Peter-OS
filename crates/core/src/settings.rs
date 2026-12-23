use serde::{Deserialize, Serialize};

/// Starting points for the accessibility settings. Every setting can still be
/// changed on its own afterwards.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Profile {
    #[default]
    Standard,
    LowVision,
    Hearing,
    Guided,
}

impl Profile {
    pub const ALL: [Self; 4] = [Self::Standard, Self::LowVision, Self::Hearing, Self::Guided];

    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::LowVision => "Low vision",
            Self::Hearing => "Hearing support",
            Self::Guided => "Guided",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Standard => "Large, comfortable text",
            Self::LowVision => "Very large text, high contrast, spoken aloud",
            Self::Hearing => "Everything is shown in writing, never only spoken",
            Self::Guided => "Fewer choices, with instructions on every screen",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StartMode {
    /// Full screen over the normal Windows desktop. Works on every edition.
    #[default]
    OverWindows,
    /// Companion is started by Windows instead of Explorer.
    InsteadOfWindows,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub setup_done: bool,
    pub name: String,
    pub profile: Profile,
    pub text_scale: f32,
    pub high_contrast: bool,
    pub animations: bool,
    pub picture: bool,
    pub speak: bool,
    /// -10 (slowest) to 10 (fastest).
    pub speech_rate: i32,
    pub guided: bool,
    pub start_mode: StartMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            setup_done: false,
            name: String::new(),
            profile: Profile::Standard,
            text_scale: 1.0,
            high_contrast: false,
            animations: true,
            picture: true,
            speak: false,
            speech_rate: -2,
            guided: false,
            start_mode: StartMode::OverWindows,
        }
    }
}

impl Settings {
    pub const TEXT_SIZES: [(&'static str, f32); 4] = [
        ("Large", 1.0),
        ("Larger", 1.15),
        ("Very large", 1.3),
        ("Largest", 1.5),
    ];

    pub fn apply_profile(&mut self, profile: Profile) {
        self.profile = profile;
        self.text_scale = 1.0;
        self.high_contrast = false;
        self.speak = false;
        self.guided = false;
        match profile {
            Profile::Standard => {}
            Profile::LowVision => {
                self.text_scale = 1.3;
                self.high_contrast = true;
                self.speak = true;
            }
            Profile::Hearing => self.text_scale = 1.15,
            Profile::Guided => {
                self.text_scale = 1.15;
                self.guided = true;
            }
        }
    }

    /// Moves the text size one step. Returns false when already at the end.
    pub fn step_text(&mut self, bigger: bool) -> bool {
        let sizes = Self::TEXT_SIZES.map(|(_, size)| size);
        let now = sizes
            .iter()
            .position(|size| *size >= self.text_scale - 0.01)
            .unwrap_or(sizes.len() - 1);
        let next = if bigger {
            (now + 1).min(sizes.len() - 1)
        } else {
            now.saturating_sub(1)
        };
        self.text_scale = sizes[next];
        next != now
    }

    /// Values from a hand-edited or older file are brought back into range.
    pub fn cleaned(mut self) -> Self {
        self.text_scale = if self.text_scale.is_finite() {
            self.text_scale.clamp(1.0, 1.5)
        } else {
            1.0
        };
        self.speech_rate = self.speech_rate.clamp(-10, 10);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_steps_stop_at_the_ends() {
        let mut settings = Settings::default();
        assert!(!settings.step_text(false));
        while settings.step_text(true) {}
        assert_eq!(settings.text_scale, 1.5);
    }

    #[test]
    fn older_files_still_load() {
        let settings: Settings = serde_json::from_str(r#"{"setup_done":true}"#).unwrap();
        assert!(settings.setup_done && settings.animations);
    }
}
