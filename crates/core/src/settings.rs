use crate::browse::{Cookies, PageColours};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What versions before 0.19 chose one of. Read so that whoever chose one keeps
/// it, and still written so that going back a version keeps it too.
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

/// Something that is hard for somebody. More than one can be true at once.
/// Each only gives a start: every setting can still be changed on its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    Seeing,
    Blind,
    Hearing,
    Memory,
    Hands,
    OneButton,
    Speaking,
    Reading,
    New,
}

impl Need {
    pub const ALL: [Self; 9] = [Self::Seeing, Self::Blind, Self::Hearing, Self::Memory, Self::Hands, Self::OneButton, Self::Speaking, Self::Reading, Self::New];

    pub fn name(self) -> &'static str {
        match self {
            Self::Seeing => "Seeing small things",
            Self::Blind => "Seeing the screen at all",
            Self::Hearing => "Hearing",
            Self::Memory => "Remembering, or making sense of things",
            Self::Hands => "Keeping my hands steady",
            Self::OneButton => "Using a mouse or a keyboard",
            Self::Speaking => "Speaking",
            Self::Reading => "Reading",
            Self::New => "Computers. I am new to them",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Seeing => "Very large writing in black and white, a bigger pointer, and I read aloud",
            Self::Blind => "I read everything out, and every place has a key of its own",
            Self::Hearing => "The screen lights up for reminders, and I can write down what people say",
            Self::Memory => "A simpler Home that shows the day, what is next, and a few large buttons",
            Self::Hands => "Things further apart, and a shake never presses twice",
            Self::OneButton => "Each choice lights up in turn. Press one key when it is the right one",
            Self::Speaking => "I say aloud what you type or press",
            Self::Reading => "Letters that are easier to tell apart, and a band to follow the line",
            Self::New => "Instructions on every screen",
        }
    }
}

/// Which of those are true. Kept by name, so that a version that does not know
/// one of them leaves it alone.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct Hard {
    pub seeing: bool,
    pub blind: bool,
    pub hearing: bool,
    pub memory: bool,
    pub hands: bool,
    pub one_button: bool,
    pub speaking: bool,
    pub reading: bool,
    pub new: bool,
}

impl Hard {
    pub fn is(self, need: Need) -> bool {
        let mut all = self;
        *all.place(need)
    }

    fn place(&mut self, need: Need) -> &mut bool {
        match need {
            Need::Seeing => &mut self.seeing,
            Need::Blind => &mut self.blind,
            Need::Hearing => &mut self.hearing,
            Need::Memory => &mut self.memory,
            Need::Hands => &mut self.hands,
            Need::OneButton => &mut self.one_button,
            Need::Speaking => &mut self.speaking,
            Need::Reading => &mut self.reading,
            Need::New => &mut self.new,
        }
    }
}

/// Home with only the day, what is next, and a few large buttons.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct Simple {
    pub on: bool,
    /// The names of the places on it, in order. One that is not known is passed over.
    pub places: Vec<String>,
}

impl Simple {
    /// More than this and it is no longer simple.
    pub const MOST: usize = 6;
}

impl Default for Simple {
    fn default() -> Self {
        Self { on: false, places: ["Contacts", "Pictures", "Music and films", "Calendar"].map(String::from).to_vec() }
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
    /// The edge of the screen lights up when there is a reminder.
    pub flash: bool,
    /// Seconds that each choice lights up for, for somebody who can only press
    /// one button. 0 is never.
    pub take_turns: f32,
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
    /// A keyboard is shown under the large box, to press with a mouse or a finger.
    pub keys: bool,
}

impl Default for Typing {
    fn default() -> Self {
        Self { large: true, words: true, spelling: true, searches: true, live: false, keys: false }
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
    /// What the user said is hard for them.
    pub hard: Hard,
    pub simple: Simple,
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
            hard: Hard::default(),
            simple: Simple::default(),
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

    /// How everything starts for somebody with these needs.
    fn start_for(hard: Hard) -> Self {
        let mut all = Self { hard, ..Self::default() };
        if hard.hearing || hard.memory || hard.hands || hard.reading {
            all.text_scale = 1.15;
        }
        if hard.reading {
            all.lettering = Lettering::Dyslexia;
            all.needs.band = true;
        }
        if hard.hands || hard.reading {
            all.spacing = Spacing::Roomy;
        }
        if hard.hands {
            all.needs.steady = Steady::Some;
            all.needs.pointer = Pointer::Large;
        }
        if hard.seeing {
            all.text_scale = 1.3;
            all.needs.pointer = Pointer::Large;
            all.needs.page_colours = PageColours::Stronger;
        }
        if hard.seeing || hard.blind {
            all.theme = Theme::Strong;
            all.speak = true;
        }
        all.needs.point_to_hear = hard.blind;
        all.needs.flash = hard.hearing;
        all.guided = hard.memory || hard.new;
        all.simple.on = hard.memory;
        if hard.one_button {
            all.needs.take_turns = 2.0;
            all.typing.keys = true;
            all.typing.large = true;
        }
        all
    }

    /// Says that something is hard, or no longer is. Only what belongs to it
    /// changes, so anything set by hand for another reason stays as it was.
    pub fn set_need(&mut self, need: Need, on: bool) {
        let before = Self::start_for(self.hard);
        *self.hard.place(need) = on;
        let after = Self::start_for(self.hard);
        macro_rules! follow {
            ($($($part:ident).+),+) => { $(if before.$($part).+ != after.$($part).+ { self.$($part).+ = after.$($part).+; })+ };
        }
        follow!(text_scale, theme, lettering, spacing, speak, guided, simple.on, needs.steady, needs.pointer, needs.band, needs.point_to_hear, needs.page_colours, needs.flash, needs.take_turns, typing.keys, typing.large);
        self.profile = match self.hard {
            Hard { seeing: true, .. } | Hard { blind: true, .. } => Profile::LowVision,
            Hard { hearing: true, .. } => Profile::Hearing,
            Hard { memory: true, .. } | Hard { new: true, .. } => Profile::Guided,
            Hard { hands: true, .. } => Profile::Steady,
            Hard { reading: true, .. } => Profile::Reading,
            _ => Profile::Standard,
        };
    }

    /// Whoever chose one thing in an older version sees it ticked here. Nothing
    /// they see or hear is changed by it.
    fn begin_with_profile(&mut self) {
        if self.hard != Hard::default() {
            return;
        }
        match self.profile {
            Profile::Standard => {}
            Profile::LowVision => self.hard.seeing = true,
            Profile::Hearing => self.hard.hearing = true,
            Profile::Guided => self.hard.new = true,
            Profile::Steady => self.hard.hands = true,
            Profile::Reading => self.hard.reading = true,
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
        self.needs.take_turns = if self.needs.take_turns.is_finite() { self.needs.take_turns.clamp(0.0, 10.0) } else { 0.0 };
        self.simple.places.truncate(Simple::MOST);
        self.speech_rate = self.speech_rate.clamp(-10, 10);
        self.begin_with_profile();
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

    #[test]
    fn needs_add_up_and_leave_what_was_set_by_hand() {
        let mut settings = Settings { voice: "George".into(), ..Settings::default() };
        settings.set_need(Need::Hands, true);
        settings.set_need(Need::Hearing, true);
        assert!(settings.needs.flash && settings.needs.steady == Steady::Some && settings.spacing == Spacing::Roomy);
        settings.text_scale = 1.5;
        settings.set_need(Need::Hearing, false);
        assert!(!settings.needs.flash && settings.needs.steady == Steady::Some);
        assert_eq!((settings.text_scale, settings.voice.as_str()), (1.5, "George"));
        settings.set_need(Need::Seeing, true);
        settings.set_need(Need::Blind, true);
        settings.set_need(Need::Seeing, false);
        assert!(settings.speak && settings.theme == Theme::Strong, "still wanted by the other");
        for need in Need::ALL {
            settings.set_need(need, false);
        }
        let plain = Settings::default();
        assert_eq!((settings.needs, settings.typing, settings.simple, settings.theme), (plain.needs, plain.typing, plain.simple, plain.theme));
    }

    #[test]
    fn an_older_choice_is_ticked_and_changes_nothing_else() {
        let old: Settings = serde_json::from_str(r#"{"setup_done":true,"profile":"LowVision","text_scale":1.5,"theme":"Daylight"}"#).unwrap();
        let now = old.clone().cleaned();
        assert!(now.hard.is(Need::Seeing));
        assert_eq!(Settings { hard: old.hard, ..now }, old);
    }
}
