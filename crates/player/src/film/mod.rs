//! Plays films from discs that were made for a television player and are not
//! locked, such as family films. Neither Windows nor every Linux has what they
//! need, so all of it is here. The film goes by the clock of its sound.

pub mod picture;
mod sound;
mod unpack;

use crate::{language, say, shape::Shape};
use companion_core::player::{Command, Event};
use companion_disc::film::{Film, is_film};
use filmcraft_mpeg2v::Picture;
use sound::{Speaker, Stretch};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use unpack::{Flow, RATE};

/// Sound that is ready to be heard, in seconds. More would make every press late.
const AHEAD: f64 = 0.2;

struct On {
    path: PathBuf,
    flow: Flow,
    length: f64,
    sounds: usize,
    sound: usize,
    playing: bool,
    ended: bool,
    /// Where the next sound belongs.
    next: f64,
    shown: bool,
    waiting: Option<Picture>,
    told: Option<(f64, bool)>,
}

/// The player for these films. Everything else is left to the other one.
pub struct Disc {
    folder: PathBuf,
    silent: bool,
    speaker: Option<Speaker>,
    stretch: Stretch,
    shape: Shape,
    speed: f64,
    loud: f32,
    clear: bool,
    bright: f32,
    room: (u32, u32),
    busy: bool,
    on: Option<On>,
}

impl Disc {
    pub fn new(folder: PathBuf, silent: bool) -> Self {
        Self { folder, silent, speaker: None, stretch: Stretch::default(), shape: Shape::new(2, RATE), speed: 1.0, loud: 1.0, clear: false, bright: 0.0, room: (1280, 720), busy: false, on: None }
    }

    pub fn is_on(&self) -> bool {
        self.on.is_some()
    }

    /// Whether this was for a film on a disc. If not, the other player is told.
    pub fn takes(&mut self, command: &Command) -> bool {
        match command {
            Command::Open { path, at, .. } => {
                self.on = None;
                self.speaker = None;
                if !is_film(path) {
                    return false;
                }
                self.open(path, *at);
                return true;
            }
            Command::Speed(speed) => self.speed = speed.clamp(0.5, 2.0),
            // Ears judge loudness by its cube, more or less.
            Command::Loud(loud) => self.loud = loud.clamp(0.0, 1.5).powi(3) as f32,
            Command::Clear(on) => self.clear = *on,
            Command::Bright(more) => self.bright = more.clamp(0.0, 1.0) as f32,
            Command::Room(width, height) => self.room = ((*width).clamp(160, 1920), (*height).clamp(120, 1080)),
            _ => {}
        }
        let Some(on) = &mut self.on else { return false };
        match command {
            Command::Play | Command::Pause => {
                on.playing = *command == Command::Play && !on.ended;
                if let Some(speaker) = &self.speaker {
                    speaker.run(on.playing);
                }
            }
            Command::Go(to) => self.go(*to),
            Command::Sound(which) if *which < on.sounds => {
                on.sound = *which;
                let now = self.now();
                self.go(now);
            }
            // The other one may have shown the last picture, so it is told as well.
            Command::Taken => self.busy = false,
            Command::Close => (self.on, self.speaker) = (None, None),
            _ => {}
        }
        // Loudness and the like are remembered by both.
        !matches!(command, Command::Taken | Command::Speed(_) | Command::Loud(_) | Command::Clear(_) | Command::Bright(_) | Command::Room(..))
    }

    fn open(&mut self, path: &Path, at: f64) {
        let film = match Film::open(path) {
            Ok(film) => film,
            Err(_) => return say(&Event::Failed(UNREADABLE.into())),
        };
        let mut names: Vec<String> = Vec::new();
        for sound in &film.sounds {
            let name = if sound.language.is_empty() { format!("Sound {}", names.len() + 1) } else { language(&sound.language) };
            let again = names.iter().filter(|other| other.starts_with(&name)).count();
            names.push(if again == 0 { name } else { format!("{name} {}", again + 1) });
        }
        let (length, lacks) = (film.seconds, film.sounds.is_empty() && film.lacks_sound);
        let at = if at < length - 1.0 { at } else { 0.0 };
        self.busy = false;
        self.speaker = Some(Speaker::new(self.silent, at));
        self.stretch = Stretch::default();
        let flow = Flow::start(film, 0, at);
        self.on = Some(On { path: path.into(), flow, length, sounds: names.len(), sound: 0, playing: true, ended: false, next: at, shown: false, waiting: None, told: None });
        say(&Event::Opened { length, film: true, sounds: names, words: Vec::new() });
        if lacks {
            say(&Event::Missing("sound".into()));
        }
    }

    fn go(&mut self, to: f64) {
        let Some(on) = &mut self.on else { return };
        let to = to.clamp(0.0, (on.length - 0.2).max(0.0));
        let Ok(film) = Film::open(&on.path) else { return self.fail() };
        on.flow = Flow::start(film, on.sound, to);
        (on.next, on.shown, on.waiting, on.ended, on.told) = (to, false, None, false, None);
        self.stretch = Stretch::default();
        if let Some(speaker) = &self.speaker {
            speaker.begin(to);
        }
    }

    fn now(&self) -> f64 {
        self.speaker.as_ref().map_or(0.0, Speaker::now)
    }

    fn fail(&mut self) {
        (self.on, self.speaker) = (None, None);
        say(&Event::Failed(UNREADABLE.into()));
    }

    /// Everything that is due. To be called many times a second.
    pub fn work(&mut self) {
        let Some(on) = &mut self.on else { return };
        let Some(speaker) = &mut self.speaker else { return };
        speaker.mend();
        while on.playing && speaker.ready() < AHEAD {
            let Some(mut sound) = on.flow.sound(&mut on.next) else { break };
            // Slower or quicker speech keeps its own height.
            let (from, speed) = self.stretch.pass(&mut sound, on.next, self.speed);
            if !sound.is_empty() {
                self.shape.pass(sound.as_flattened_mut(), self.clear, self.loud);
                speaker.give(&sound, from, speed);
            }
        }
        let now = speaker.now().min(on.length);
        // The first picture is shown even while it waits.
        while let Some(picture) = on.flow.picture(if on.shown { now } else { f64::INFINITY }) {
            on.waiting = Some(picture);
            if !std::mem::replace(&mut on.shown, true) {
                break;
            }
        }
        if !self.busy && let Some(picture) = on.waiting.take() {
            let (width, height, pixels) = picture::shown(&picture, self.room, self.bright);
            let written = File::options().write(true).create(true).truncate(false).open(self.folder.join("picture")).and_then(|mut file| file.seek(SeekFrom::Start(0)).and_then(|_| file.write_all(&pixels)));
            if written.is_ok() {
                self.busy = true;
                say(&Event::Frame { width, height });
            }
        }
        if on.flow.has_failed() {
            return self.fail();
        }
        if on.playing && on.flow.is_over(on.next) && speaker.ready() <= 0.0 {
            (on.playing, on.ended) = (false, true);
            speaker.run(false);
            say(&Event::End);
        }
        let new = (now, on.playing);
        if on.told.is_none_or(|told| told.1 != new.1 || (told.0 - new.0).abs() >= 0.2) {
            on.told = Some(new);
            say(&Event::At { seconds: new.0, playing: new.1 });
        }
    }
}

const UNREADABLE: &str = "I can't read this disc. Take it out, wipe it from the middle outwards with a soft cloth, and put it in again.";
