use crate::browse::{Cookies, PageColours};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Starting points for the accessibility settings. Every setting can still be
/// changed on its own afterwards.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Profile {
    #[default]
    Standard,
    LowVision,
    Hearing,
    Guided,
    Steady,
    Reading,
}

impl Profile {
    pub const ALL: [Self; 6] = [Self::Standard, Self::LowVision, Self::Hearing, Self::Guided, Self::Steady, Self::Reading];

    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::LowVision => "Low vision",
            Self::Hearing => "Hearing support",
            Self::Guided => "Guided",
            Self::Steady => "Shaky hands",
            Self::Reading => "Help with reading",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Standard => "Large, comfortable text",
            Self::LowVision => "Very large text, high contrast, spoken aloud",
            Self::Hearing => "Everything is shown in writing, never only spoken",
            Self::Guided => "Fewer choices, with instructions on every screen",
            Self::Steady => "Things further apart, and a shake never presses twice",
            Self::Reading => "Letters that are easier to tell apart, and a band to follow the line",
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

/// The colours of the whole program.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Theme {
    Evening,
    /// Writing paper, ink and book cloth, as in the 1940s.
    #[default]
    Paper,
    Daylight,
    Strong,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Background {
    #[default]
    Farm,
    Plain,
    /// A picture chosen by the user, kept in `own_picture`.
    Own,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lettering {
    /// Atkinson Hyperlegible, made for people with low vision.
    #[default]
    Clear,
    Familiar,
    Dyslexia,
}

/// How much room is left between things.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Spacing {
    Close,
    #[default]
    Normal,
    Roomy,
}

/// How the list on the left is coloured. Pictures and words are always there too.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MenuColours {
    #[default]
    Pastel,
    /// Only blues and yellows, which look different with every kind of colour blindness.
    ColourBlind,
    Plain,
}

/// How much a shaking hand is steadied. A second press that comes sooner than
/// this is not counted.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Steady {
    #[default]
    Off,
    Some,
    Most,
}

impl Steady {
    pub fn seconds(self) -> f64 {
        match self {
            Self::Off => 0.0,
            Self::Some => 0.35,
            Self::Most => 0.8,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pointer {
    #[default]
    Normal,
    Large,
    VeryLarge,
}

/// Help with seeing, moving and reading that works on every screen.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Needs {
    pub steady: Steady,
    /// Seconds of holding the pointer still that count as a press. 0 is never.
    pub rest_to_press: f32,
    pub pointer: Pointer,
    /// Everything but a band around the pointer is made darker.
    pub band: bool,
    /// Reads out whatever is pointed at or moved to with the keyboard.
    pub point_to_hear: bool,
    pub page_colours: PageColours,
}

/// Help with typing, which works in every box.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Typing {
    /// A box is shown large, above everything, while it is typed in.
    pub large: bool,
    /// Words are offered while typing.
    pub words: bool,
    pub spelling: bool,
    /// Earlier searches and pages are remembered and offered.
    pub searches: bool,
    /// What is typed in a search of the internet is sent on while it is being
    /// typed, to be given ideas. Only when somebody has asked for that.
    pub live: bool,
}

impl Default for Typing {
    fn default() -> Self {
        Self { large: true, words: true, spelling: true, searches: true, live: false }
    }
}

/// The colours of a document while it is being read.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tint {
    #[default]
    Printed,
    Stronger,
    Dark,
}

/// How documents are shown. Kept, so it only has to be chosen once.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Reading {
    /// Only the words, set out again.
    pub words: bool,
    pub size: f32,
    pub tint: Tint,
    pub spaced: bool,
}

impl Default for Reading {
    fn default() -> Self {
        Self { words: false, size: 26.0, tint: Tint::Printed, spaced: false }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub setup_done: bool,
    pub name: String,
    pub profile: Profile,
    pub text_scale: f32,
    /// The size of everything: writing, buttons and pictures together.
    pub zoom: f32,
    pub spacing: Spacing,
    pub theme: Theme,
    pub background: Background,
    pub own_picture: Option<PathBuf>,
    pub lettering: Lettering,
    pub menu: MenuColours,
    pub speak: bool,
    /// -10 (slowest) to 10 (fastest).
    pub speech_rate: i32,
    /// The name of the realistic voice.
    pub voice: String,
    pub guided: bool,
    /// Whether the AI may read ordinary web pages without asking each time.
    pub ai_reads_web: bool,
    /// Whether the AI may be sent a picture of a web page.
    pub ai_sees_web: bool,
    /// Websites whose passwords must not be offered to be kept.
    pub never_save: Vec<String>,
    /// Websites whose robot checks may keep cookies.
    pub robot_checks: Vec<String>,
    /// How websites' cookie questions are answered.
    pub cookies: Cookies,
    /// Web pages larger or smaller than usual. 1 is as the website meant.
    pub web_size: f32,
    /// Websites the user has signed in to. The AI must ask before it reads them.
    pub signed_in: Vec<String>,
    pub start_mode: StartMode,
    pub reading: Reading,
    pub needs: Needs,
    pub typing: Typing,
    /// Whether private screens lock as soon as they are left.
    pub lock_on_leaving: bool,
    /// Whether documents are read, on this computer, so that Home can answer
    /// questions about them.
    pub know_files: bool,
    /// Folders that the user added to the ones that are looked in, and those that
    /// must be left alone.
    pub look_in: Vec<PathBuf>,
    pub not_in: Vec<PathBuf>,
    /// Whether faces are looked for in photographs. Off until the user says yes.
    pub know_faces: bool,
    /// How many quiet minutes a private screen stays open.
    pub lock_minutes: u32,
    /// The user has been asked whether they want a PIN, and said not now.
    pub pin_offered: bool,
    /// The user has been shown the Paper theme, which came after they had chosen
    /// their colours, or has always had it.
    pub seen_paper: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            setup_done: false,
            name: String::new(),
            profile: Profile::Standard,
            text_scale: 1.0,
            zoom: 1.0,
            spacing: Spacing::Normal,
            theme: Theme::Paper,
            background: Background::Farm,
            own_picture: None,
            lettering: Lettering::Clear,
            menu: MenuColours::Pastel,
            speak: false,
            speech_rate: -2,
            voice: "Emma".into(),
            guided: false,
            ai_reads_web: true,
            ai_sees_web: false,
            never_save: Vec::new(),
            robot_checks: Vec::new(),
            cookies: Cookies::NotChosen,
            web_size: 1.0,
            signed_in: Vec::new(),
            start_mode: StartMode::OverWindows,
            reading: Reading::default(),
            needs: Needs::default(),
            typing: Typing::default(),
            lock_on_leaving: true,
            know_files: true,
            look_in: Vec::new(),
            not_in: Vec::new(),
            know_faces: false,
            lock_minutes: 2,
            pin_offered: false,
            seen_paper: false,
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

    pub const ZOOMS: [(&'static str, f32); 5] = [("Smaller", 0.85), ("Normal", 1.0), ("Bigger", 1.15), ("Much bigger", 1.35), ("Biggest", 1.6)];
    /// The furthest either size can be set by hand.
    pub const LEAST_AND_MOST: (f32, f32) = (0.8, 2.0);

    /// A size a little larger or smaller, for setting it by hand.
    pub fn nudge(size: f32, bigger: bool) -> f32 {
        let (least, most) = Self::LEAST_AND_MOST;
        (((size + if bigger { 0.05 } else { -0.05 }) * 20.0).round() / 20.0).clamp(least, most)
    }

    pub fn apply_profile(&mut self, profile: Profile) {
        self.profile = profile;
        self.text_scale = 1.0;
        self.theme = Theme::Paper;
        self.speak = false;
        self.guided = false;
        self.spacing = Spacing::Normal;
        self.lettering = Lettering::Clear;
        self.needs = Needs::default();
        match profile {
            Profile::Standard => {}
            Profile::LowVision => {
                self.text_scale = 1.3;
                self.theme = Theme::Strong;
                self.speak = true;
                self.needs.pointer = Pointer::Large;
                self.needs.page_colours = PageColours::Stronger;
            }
            Profile::Hearing => self.text_scale = 1.15,
            Profile::Guided => {
                self.text_scale = 1.15;
                self.guided = true;
            }
            Profile::Steady => {
                self.text_scale = 1.15;
                self.spacing = Spacing::Roomy;
                self.needs.steady = Steady::Some;
                self.needs.pointer = Pointer::Large;
            }
            Profile::Reading => {
                self.text_scale = 1.15;
                self.lettering = Lettering::Dyslexia;
                self.spacing = Spacing::Roomy;
                self.needs.band = true;
            }
        }
    }

    /// Moves the text size one step. Returns false when already at the end.
    pub fn step_text(&mut self, bigger: bool) -> bool {
        let sizes = Self::TEXT_SIZES.map(|(_, size)| size);
        // A size set by hand may lie between two of these, or past them.
        let next = if bigger { sizes.iter().find(|size| **size > self.text_scale + 0.01) } else { sizes.iter().rfind(|size| **size < self.text_scale - 0.01) };
        self.text_scale = next.copied().unwrap_or(self.text_scale);
        next.is_some()
    }

    /// Values from a hand-edited or older file are brought back into range.
    pub fn cleaned(mut self) -> Self {
        self.text_scale = if self.text_scale.is_finite() {
            self.text_scale.clamp(Self::LEAST_AND_MOST.0, Self::LEAST_AND_MOST.1)
        } else {
            1.0
        };
        self.zoom = if self.zoom.is_finite() { self.zoom.clamp(Self::LEAST_AND_MOST.0, Self::LEAST_AND_MOST.1) } else { 1.0 };
        self.web_size = if self.web_size.is_finite() { self.web_size.clamp(0.5, 3.0) } else { 1.0 };
        self.reading.size = if self.reading.size.is_finite() { self.reading.size.clamp(18.0, 70.0) } else { 26.0 };
        self.needs.rest_to_press = if self.needs.rest_to_press.is_finite() { self.needs.rest_to_press.clamp(0.0, 10.0) } else { 0.0 };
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
        assert!(settings.setup_done && settings.ai_reads_web);
    }
}
