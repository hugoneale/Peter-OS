//! Keeps an eye on the internet, the sound and the brightness, and changes them.

use crate::{app::App, paper::{away, ready}, sheets::Sheet};
use companion_core::intent::Sound;
use companion_platform::{self as platform, Network, Online};
use eframe::egui::Context;
use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

/// How often the computer is asked how things are.
const EVERY: Duration = Duration::from_secs(20);
/// How much louder or brighter one press makes it.
pub const STEP: u8 = 10;

#[derive(Clone, Default, Debug)]
pub struct Status {
    pub online: Online,
    pub volume: Option<(u8, bool)>,
    pub brightness: Option<u8>,
}

#[derive(Default)]
pub struct Around {
    /// Most tests leave the real computer alone.
    pub possible: bool,
    pub now: Option<Status>,
    asking: Option<Receiver<Status>>,
    asked: Option<Instant>,
    /// How many times in a row the internet has not worked.
    cut_off: u8,
    pub found: Vec<Network>,
    looking: Option<Receiver<Result<Vec<Network>, String>>>,
    pub joining: Option<Network>,
    pub password: String,
    trying: Option<Receiver<Result<(), String>>>,
    pub trouble: Option<String>,
}

impl Around {
    pub fn new(possible: bool) -> Self {
        Self { possible, ..Self::default() }
    }

    /// Only after two looks, so that a short gap worries nobody.
    pub fn is_cut_off(&self) -> bool {
        self.cut_off > 1
    }

    pub fn is_looking(&self) -> bool {
        self.looking.is_some()
    }

    pub fn is_trying(&self) -> bool {
        self.trying.is_some()
    }

    pub fn ask_again(&mut self) {
        self.asked = None;
    }
}

impl App {
    pub fn around_work(&mut self, ctx: &Context) {
        let around = &mut self.around;
        if let Some(status) = ready(&mut around.asking) {
            let online = &status.online;
            let cut_off = !online.works && (online.has_wifi || online.cable);
            around.cut_off = if cut_off { around.cut_off.saturating_add(1) } else { 0 };
            around.now = Some(status);
        }
        if around.possible && around.asking.is_none() && around.asked.is_none_or(|at| at.elapsed() > EVERY) {
            around.asked = Some(Instant::now());
            around.asking = Some(away(|| Status { online: platform::online(), volume: platform::volume(), brightness: platform::brightness() }, ctx));
        }
        if let Some(found) = ready(&mut around.looking) {
            match found {
                Ok(found) => around.found = found,
                Err(why) => around.trouble = Some(why),
            }
        }
        if let Some(tried) = ready(&mut around.trying) {
            around.ask_again();
            around.cut_off = 0;
            let name = around.joining.as_ref().map_or_else(String::new, |network| network.name.clone());
            match tried {
                Ok(()) => {
                    (around.joining, around.trouble) = (None, None);
                    around.password.clear();
                    if self.sheets.last() == Some(&Sheet::Join) {
                        self.close_sheets(ctx);
                    }
                    self.say(format!("You are connected to “{name}”."));
                    self.look_for_networks(ctx);
                }
                Err(why) => {
                    self.around.trouble = Some(why.clone());
                    self.say(why);
                }
            }
        }
    }

    pub fn look_for_networks(&mut self, ctx: &Context) {
        if self.around.possible && self.around.looking.is_none() {
            self.around.trouble = None;
            self.around.looking = Some(away(|| platform::networks(true), ctx));
        }
    }

    /// Joins it, or asks for its password first.
    pub fn choose_network(&mut self, network: Network, ctx: &Context) {
        if network.needs_helper {
            return self.say(format!("“{}” belongs to an office or a college, and somebody there has to set it up.", network.name));
        }
        let ask = network.needs_password && !network.known;
        self.around.trouble = None;
        self.around.password.clear();
        self.around.joining = Some(network);
        if ask { self.open_sheet(Sheet::Join) } else { self.try_network(ctx) }
    }

    pub fn try_network(&mut self, ctx: &Context) {
        let Some(network) = self.around.joining.clone().filter(|_| self.around.trying.is_none()) else { return };
        let password = std::mem::take(&mut self.around.password);
        self.around.trouble = None;
        self.say(format!("I am joining “{}”. This can take half a minute.", network.name));
        self.around.trying = Some(away(move || platform::join_network(&network, &password), ctx));
    }

    /// A volume key. The keys go up and down in small steps, as they do in Windows.
    pub fn sound_key(&mut self, pressed: platform::Pressed) {
        companion_core::log::note("a volume key was pressed");
        let Some((loud, off)) = platform::volume() else { return };
        match pressed {
            platform::Pressed::Louder => self.set_sound(loud.saturating_add(4).min(100), false),
            platform::Pressed::Quieter => self.set_sound(loud.saturating_sub(4), off),
            platform::Pressed::Mute => self.set_sound(loud, !off),
        }
    }

    pub fn change_sound(&mut self, sound: Sound) {
        let Some((loud, off)) = self.around.now.as_ref().and_then(|now| now.volume).or_else(|| self.around.possible.then(platform::volume).flatten()) else {
            return self.say("I can't find any speakers or headphones to change.");
        };
        let (to, quiet) = match sound {
            Sound::Louder => (loud.saturating_add(STEP).min(100), false),
            Sound::Quieter => (loud.saturating_sub(STEP), off),
            Sound::Off => (loud, true),
            Sound::On => (loud.max(20), false),
        };
        self.set_sound(to, quiet);
    }

    pub fn set_sound(&mut self, loud: u8, off: bool) {
        match platform::set_volume(loud, off) {
            Ok(()) => {
                if let Some(now) = &mut self.around.now {
                    now.volume = Some((loud, off));
                }
                self.say(if off { "The sound is off.".to_owned() } else { format!("The sound is at {loud}%.") });
            }
            Err(why) => self.say(why),
        }
    }

    pub fn set_bright(&mut self, bright: u8) {
        match platform::set_brightness(bright) {
            Ok(()) => {
                if let Some(now) = &mut self.around.now {
                    now.brightness = Some(bright);
                }
                self.show(format!("The screen is at {bright}%."));
            }
            Err(why) => self.say(why),
        }
    }
}
