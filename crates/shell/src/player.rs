//! Music and films from the main screen's side: starting the player, what is on,
//! and remembering where each was left.

use companion_core::log;
use crate::{
    app::App,
    pages::photos,
    parts::{Part, part},
};
use companion_core::{
    activity::Task,
    files::{Item, Kind},
    intent::{Page, Playing},
    player::{Command, Event, Kept, clock, is_disc_film, is_on_disc, said, words_beside},
    storage::Store,
};
use companion_platform as platform;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{Receiver, TryRecvError, channel},
    time::{Duration, Instant},
};

struct Running {
    folder: tempfile::TempDir,
    child: Child,
    commands: ChildStdin,
    events: Receiver<Event>,
}

/// What is on.
#[derive(Default)]
pub struct On {
    pub path: PathBuf,
    pub title: String,
    pub by: String,
    pub album: String,
    pub film: bool,
    pub opened: bool,
    pub playing: bool,
    pub at: f64,
    pub length: f64,
    pub sounds: Vec<String>,
    pub sound: usize,
    pub words: Vec<String>,
    pub word: usize,
    /// What is being said, and until when.
    pub saying: (String, f64),
    pub trouble: Option<String>,
    pub ended: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Films,
    Music,
    Unfinished,
}

/// When it stops by itself.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Rest {
    #[default]
    Never,
    AfterThis,
    At(Instant, u16),
}

pub struct Player {
    folder: PathBuf,
    /// Tests that do not need it leave it alone.
    possible: bool,
    pub silent: bool,
    running: Option<Running>,
    pub kept: Kept,
    kept_at: Instant,
    /// What comes after one another, and which of them is on.
    pub queue: Vec<PathBuf>,
    pub place: usize,
    /// What the songs on the music disc are called.
    pub disc: platform::DiscMusic,
    pub on: Option<On>,
    /// The page shows what is on, and not the list.
    pub open: bool,
    pub whole: bool,
    /// The mouse or a key was last used, while a film fills the screen.
    pub moved: Instant,
    pub picture: Option<TextureHandle>,
    pub cover: Option<TextureHandle>,
    pub tab: Tab,
    pub album: Option<String>,
    pub sought: String,
    pub rest: Rest,
    /// Turned down while Companion speaks.
    hushed: bool,
    /// It was playing before Companion began to listen.
    waiting: bool,
    awake: bool,
    stills: HashMap<PathBuf, Option<PathBuf>>,
    drawing: Option<Receiver<(PathBuf, Option<PathBuf>)>>,
}

impl Player {
    pub fn new(store: &Store, folder: PathBuf, possible: bool) -> Self {
        Self {
            folder,
            possible,
            silent: false,
            running: None,
            kept: store.load("player").0,
            kept_at: Instant::now(),
            queue: Vec::new(),
            place: 0,
            disc: platform::DiscMusic::default(),
            on: None,
            open: false,
            whole: false,
            moved: Instant::now(),
            picture: None,
            cover: None,
            tab: Tab::Films,
            album: None,
            sought: String::new(),
            rest: Rest::Never,
            hushed: false,
            waiting: false,
            awake: false,
            stills: HashMap::new(),
            drawing: None,
        }
    }

    pub fn is_possible(&self) -> bool {
        self.possible && (self.running.is_some() || part(Part::Player).is_some())
    }

    pub fn title_of(&self, path: &Path) -> String {
        let song = self.disc.songs.iter().find(|song| song.path == path);
        song.map_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), |song| song.title.clone())
    }

    pub fn is_playing(&self) -> bool {
        self.on.as_ref().is_some_and(|on| on.playing)
    }

    fn start(&mut self, ctx: &Context) -> bool {
        if self.running.is_some() {
            return true;
        }
        let Some(mut command) = self.possible.then(|| part(Part::Player)).flatten() else { return false };
        // Each picture goes through memory, where there is a place for that.
        let memory = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|folder| folder.is_dir());
        let Ok(folder) = tempfile::Builder::new().prefix("companion-player-").tempdir_in(memory.unwrap_or_else(std::env::temp_dir)) else { return false };
        command.arg(folder.path()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if self.silent {
            command.env("COMPANION_SILENT", "1");
        }
        let Ok(mut child) = command.spawn().inspect_err(log::because("starting the player")) else { return false };
        let (Some(commands), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return false };
        let (send, events) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for event in BufReader::new(out).lines().map_while(Result::ok).filter_map(|line| serde_json::from_str(&line).ok()) {
                if send.send(event).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            drop(send);
            ctx.request_repaint();
        });
        self.running = Some(Running { folder, child, commands, events });
        true
    }

    pub fn tell(&mut self, command: &Command) {
        if let Some(running) = &mut self.running {
            let line = serde_json::to_string(command).unwrap_or_default();
            let _ = writeln!(running.commands, "{line}").and_then(|()| running.commands.flush());
        }
    }

    pub fn loudness(&mut self) {
        let loud = f64::from(self.kept.loud) / 100.0 * if self.hushed { 0.45 } else { 1.0 };
        self.tell(&Command::Loud(loud));
    }

    /// Everything that was chosen, told to a player that has just begun.
    fn tell_all(&mut self) {
        self.loudness();
        self.tell(&Command::Clear(self.kept.clear));
        self.tell(&Command::Speed(f64::from(self.kept.speed) / 100.0));
        self.tell(&Command::Bright(f64::from(self.kept.bright) / 100.0));
    }

    /// Remembers how far the one that is on has got.
    fn leave(&mut self) {
        if let Some(on) = self.on.as_ref().filter(|on| on.opened) {
            self.kept.leave(&on.path, if on.ended { on.length } else { on.at }, on.length, chrono::Utc::now().timestamp());
        }
    }

    fn painted(&mut self, width: u32, height: u32, ctx: &Context) {
        let mut pixels = vec![0; width as usize * height as usize * 4];
        let read = self.running.as_ref().is_some_and(|running| {
            File::open(running.folder.path().join("picture")).and_then(|mut file| file.seek(SeekFrom::Start(0)).and_then(|_| file.read_exact(&mut pixels))).is_ok()
        });
        if read {
            // Films have nothing to see through, so this is already as it should be.
            let image = ColorImage::from_rgba_premultiplied([width as usize, height as usize], &pixels);
            match &mut self.picture {
                Some(picture) => picture.set(image, TextureOptions::LINEAR),
                None => self.picture = Some(ctx.load_texture("film", image, TextureOptions::LINEAR)),
            }
        }
        self.tell(&Command::Taken);
    }

    fn found_cover(&mut self, ctx: &Context) {
        let Some(path) = self.running.as_ref().map(|running| running.folder.path().join("cover")) else { return };
        self.cover = photos::read(&path, 700).map(|image| ctx.load_texture("cover", image, TextureOptions::LINEAR));
    }

    /// A picture from the film for the list, once there is one.
    pub fn still(&mut self, item: &Item, ctx: &Context) -> Option<PathBuf> {
        if let Some((path, made)) = self.drawing.as_ref().and_then(|drawing| drawing.try_recv().ok()) {
            self.stills.insert(path, made);
            self.drawing = None;
        }
        if let Some(known) = self.stills.get(&item.path) {
            return known.clone();
        }
        let to = self.folder.join(format!("{:016x}.jpg", crate::typing::sum((&item.path, item.changed.timestamp()))));
        if to.is_file() {
            self.stills.insert(item.path.clone(), Some(to.clone()));
            return Some(to);
        }
        // One at a time, so the computer stays quick.
        if self.drawing.is_none() && !item.online_only && !self.is_playing() && self.is_possible() {
            let mut program = part(Part::Player)?;
            let (send, receive) = channel();
            let (film, folder, ctx) = (item.path.clone(), self.folder.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = std::fs::create_dir_all(folder);
                let part = to.with_extension("part");
                let done = program.arg("still").arg(&film).arg(&part).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
                let made = done.is_ok_and(|status| status.success()) && std::fs::rename(&part, &to).is_ok();
                let _ = send.send((film, made.then_some(to)));
                ctx.request_repaint();
            });
            self.drawing = Some(receive);
        }
        None
    }

    fn stop(&mut self) {
        if let Some(Running { mut child, commands, .. }) = self.running.take() {
            drop(commands);
            for _ in 0..40 {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// How far each press goes.
pub const BACK: f64 = 10.0;
pub const ON: f64 = 30.0;

impl App {
    /// Opens one, with the others that belong to it after it.
    pub fn play(&mut self, queue: Vec<PathBuf>, place: usize, ctx: &Context) {
        if queue.is_empty() {
            return;
        }
        if self.page != Page::Player {
            self.go(Page::Player, ctx);
        }
        self.player.queue = queue;
        self.player.rest = Rest::Never;
        self.player.open = true;
        self.play_place(place, ctx);
    }

    pub fn play_place(&mut self, place: usize, ctx: &Context) {
        let Some(path) = self.player.queue.get(place).cloned() else { return };
        self.keep_place();
        self.player.place = place;
        let film = Kind::of(&path) == Some(Kind::Film) || is_disc_film(&path);
        let title = self.player.title_of(&path);
        self.player.picture = None;
        self.player.cover = None;
        let mut on = On { path: path.clone(), title: title.clone(), film, ..On::default() };
        if let Some(song) = self.player.disc.songs.iter().find(|song| song.path == path) {
            on.by = if song.by.is_empty() { self.player.disc.by.clone() } else { song.by.clone() };
            on.album.clone_from(&self.player.disc.title);
        }
        // Not every song on a disc is shown as a file, and the player says if one is gone.
        if !is_on_disc(&path) && !path.exists() {
            on.trouble = Some("I can't find this any more. It may have been moved, or be on something that has been taken out.".into());
        } else if !self.player.start(ctx) {
            on.trouble = Some("The part that plays music and films is not on this computer yet.".into());
        }
        let trouble = on.trouble.clone();
        self.player.on = Some(on);
        if let Some(trouble) = trouble {
            return self.say(trouble);
        }
        let at = self.player.kept.from(&path);
        self.player.tell_all();
        self.player.tell(&Command::Open { path: path.clone(), at, words: film.then(|| words_beside(&path)).flatten() });
        if !is_on_disc(&path) {
            self.note(Task::File(path), format!("{} “{title}”", if film { "watching" } else { "listening to" }));
        }
        if at > 0.0 {
            self.say(format!("Going on with “{title}” from {}.", said(at)));
        } else {
            self.show(format!("Playing “{title}”."));
        }
    }

    /// Plays or waits.
    pub fn play_or_wait(&mut self, play: bool, ctx: &Context) {
        let Some(on) = &mut self.player.on else { return };
        if play && (on.ended || on.trouble.is_some()) {
            let place = self.player.place;
            return self.play_place(place, ctx);
        }
        on.playing = play;
        self.player.waiting = false;
        self.player.tell(if play { &Command::Play } else { &Command::Pause });
        self.keep_place();
    }

    pub fn play_from(&mut self, to: f64) {
        let Some(on) = self.player.on.as_mut().filter(|on| on.opened) else { return };
        let to = to.clamp(0.0, (on.length - 1.0).max(0.0));
        on.at = to;
        on.saying = Default::default();
        let ended = std::mem::take(&mut on.ended);
        on.playing |= ended;
        self.player.tell(&Command::Go(to));
        if ended {
            self.player.tell(&Command::Play);
        }
    }

    pub fn play_next(&mut self, step: isize, ctx: &Context) {
        // Going back a little way into one starts that one again.
        if step < 0 && self.player.on.as_ref().is_some_and(|on| on.at > 5.0) {
            return self.play_from(0.0);
        }
        if let Some(place) = self.player.place.checked_add_signed(step).filter(|place| *place < self.player.queue.len()) {
            self.play_place(place, ctx);
        }
    }

    pub fn player_louder(&mut self, by: i32) {
        let loud = (i32::from(self.player.kept.loud) + by).clamp(10, 150) as u16;
        self.player.kept.loud = loud;
        self.player.loudness();
        self.keep_player();
    }

    pub fn keep_player(&mut self) {
        self.player.kept_at = Instant::now();
        let _ = self.store.save("player", &self.player.kept);
    }

    fn keep_place(&mut self) {
        self.player.leave();
        self.keep_player();
    }

    /// Puts it away altogether.
    pub fn stop_playing(&mut self) {
        self.keep_place();
        self.player.tell(&Command::Close);
        (self.player.on, self.player.picture, self.player.cover) = (None, None, None);
        (self.player.open, self.player.whole) = (false, false);
    }

    /// Another page was opened. Music goes on, and a film that can't be seen waits.
    pub fn leave_player(&mut self) {
        self.player.whole = false;
        self.player.album = None;
        self.player.sought.clear();
        if let Some(on) = self.player.on.as_mut().filter(|on| on.film && on.playing) {
            on.playing = false;
            self.player.tell(&Command::Pause);
        }
        self.keep_place();
    }

    /// "Pause", "carry on" and the like, said or typed anywhere.
    pub fn told_to_play(&mut self, what: &Playing, ctx: &Context) {
        if let Playing::Some(sought) = what {
            return self.play_something(sought, ctx);
        }
        let Some((title, playing)) = self.player.on.as_ref().map(|on| (on.title.clone(), on.playing)) else {
            return self.say("Nothing is playing. Say what you would like, such as “play some music”.");
        };
        match what {
            Playing::Pause if playing => {
                self.play_or_wait(false, ctx);
                self.show(format!("“{title}” is waiting for you."));
            }
            Playing::Pause => self.say("It is not playing now."),
            Playing::GoOn => {
                self.play_or_wait(true, ctx);
                self.show(format!("Going on with “{title}”."));
            }
            Playing::Next => self.play_next(1, ctx),
            Playing::Before => self.play_next(-1, ctx),
            Playing::Stop => {
                self.stop_playing();
                self.say(format!("I have stopped “{title}”."));
            }
            Playing::Some(_) => {}
        }
    }

    /// Finds music or a film by words from its name, and plays it.
    fn play_something(&mut self, sought: &str, ctx: &Context) {
        let words: Vec<String> = sought.split_whitespace().map(str::to_lowercase).collect();
        const DISCS: [&str; 4] = ["disc", "disk", "cd", "dvd"];
        if words.iter().any(|word| DISCS.contains(&word.as_str())) && words.iter().all(|word| DISCS.contains(&word.as_str()) || ["whole", "in", "computer"].contains(&word.as_str())) {
            if !self.play_disc(ctx) {
                self.say("There is no disc in the computer. Put one in with the printed side up, and wait a moment.");
            }
            return;
        }
        let fits = |item: &&Item| {
            let name = format!("{} {}", item.name, item.folder).to_lowercase();
            words.iter().all(|word| name.contains(word.as_str()))
        };
        let (music, films): (Vec<Item>, Vec<Item>) = self.files.iter().filter(|item| matches!(item.kind, Kind::Film | Kind::Music)).filter(fits).cloned().partition(|item| item.kind == Kind::Music);
        if let Some(film) = films.first().filter(|_| !words.is_empty() && music.is_empty()) {
            return self.play(vec![film.path.clone()], 0, ctx);
        }
        if music.is_empty() {
            if words.is_empty() && self.play_disc(ctx) {
                return;
            }
            // It may be on one of the services instead.
            if self.watch.shelf.on && !words.is_empty() {
                let wanted = companion_core::watch::Wanted { words: sought.to_owned(), ..Default::default() };
                return self.told_to_watch(companion_core::watch::Watching::Find(wanted), ctx);
            }
            self.go(Page::Player, ctx);
            let none = !self.files.iter().any(|item| matches!(item.kind, Kind::Film | Kind::Music));
            return self.say(if none { "I found no music or films on this computer yet. A stick or a disc with some on it can be plugged in.".to_owned() } else { format!("I found nothing called “{sought}”. Here is what there is.") });
        }
        let mut paths: Vec<PathBuf> = music.into_iter().map(|item| item.path).collect();
        paths.sort();
        if words.is_empty() {
            mix(&mut paths);
        }
        self.play(paths, 0, ctx);
    }

    pub fn player_work(&mut self, ctx: &Context) {
        let mut events = Vec::new();
        let mut gone = false;
        if let Some(running) = &self.player.running {
            loop {
                match running.events.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        for event in events {
            self.player_said(event, ctx);
        }
        if gone {
            log::note("FAILED the player closed by itself");
            self.player.leave();
            self.player.stop();
            if let Some(on) = self.player.on.as_mut().filter(|on| on.trouble.is_none()) {
                on.playing = false;
                on.trouble = Some("The player stopped. This file may be damaged. Press Try again, or choose another.".into());
                self.say("The player stopped by itself. Nothing is lost.");
            }
        }
        if self.player.on.is_none() {
            return self.stay_awake(false);
        }

        // Companion can always be heard, and hears nothing but the user.
        let speaking = self.is_speaking();
        if speaking != self.player.hushed {
            self.player.hushed = speaking;
            self.player.loudness();
        }
        let listening = self.is_talking();
        if listening && self.player.is_playing() && !self.player.waiting {
            if let Some(on) = &mut self.player.on {
                on.playing = false;
            }
            self.player.waiting = true;
            self.player.tell(&Command::Pause);
        } else if !listening && std::mem::take(&mut self.player.waiting) {
            if let Some(on) = &mut self.player.on {
                on.playing = true;
            }
            self.player.tell(&Command::Play);
        }

        if let Rest::At(when, _) = self.player.rest {
            if Instant::now() >= when {
                self.player.rest = Rest::Never;
                self.play_or_wait(false, ctx);
                self.show("It has stopped, as you asked.");
            } else {
                ctx.request_repaint_after(when - Instant::now());
            }
        }
        if self.player.is_playing() && self.player.kept_at.elapsed() > Duration::from_secs(20) {
            self.keep_place();
        }
        self.stay_awake(self.player.on.as_ref().is_some_and(|on| on.film && on.playing));
    }

    /// The screen must not go dark in the middle of a film.
    fn stay_awake(&mut self, on: bool) {
        if self.player.awake != on && !self.player.silent {
            self.player.awake = on;
            platform::keep_awake(on);
        }
    }

    fn player_said(&mut self, event: Event, ctx: &Context) {
        if let Event::Frame { width, height } = event {
            return self.player.painted(width, height, ctx);
        }
        let Some(on) = &mut self.player.on else { return };
        match event {
            Event::Opened { length, film, sounds, words } => {
                (on.opened, on.playing) = (true, true);
                (on.length, on.film, on.sounds, on.words) = (length, film, sounds, words);
                if !self.player.kept.words {
                    self.player.tell(&Command::Words(None));
                }
            }
            Event::About { title, by, album, cover } => {
                if !title.is_empty() {
                    on.title = title;
                }
                (on.by, on.album) = (by, album);
                if cover && self.player.cover.is_none() {
                    self.player.found_cover(ctx);
                }
            }
            Event::Failed(why) => {
                on.playing = false;
                on.trouble = Some(why.clone());
                self.say(why);
            }
            Event::Missing(what) => self.say(format!("This computer can't play the {what} of this one. A helper can add what is missing.")),
            Event::At { seconds, playing } => {
                // What was pressed since is not undone by news from before it.
                if !on.ended {
                    on.at = seconds;
                }
                if !playing {
                    on.playing = false;
                }
                if seconds > on.saying.1 || seconds + 30.0 < on.saying.1 {
                    on.saying = Default::default();
                }
            }
            Event::Say { text, until } => on.saying = (text, until),
            Event::End => {
                (on.ended, on.playing, on.at) = (true, false, on.length);
                self.keep_place();
                let next = self.player.place + 1;
                if self.player.rest == Rest::AfterThis {
                    self.player.rest = Rest::Never;
                } else if next < self.player.queue.len() {
                    self.play_place(next, ctx);
                } else if self.player.kept.again {
                    self.play_place(0, ctx);
                } else {
                    self.player.whole = false;
                }
            }
            Event::Frame { .. } => {}
        }
    }

    /// Such as "Playing Blue Skies", for the button on Home.
    pub fn player_about(&self) -> String {
        match &self.player.on {
            Some(on) if on.playing => format!("Playing {}", on.title),
            Some(on) if !on.ended => format!("{} is waiting", on.title),
            _ => self.player.kept.unfinished().first().map_or_else(|| "And your films".to_owned(), |(path, _)| format!("Go on with {}", path.file_stem().unwrap_or_default().to_string_lossy())),
        }
    }
}

/// How a film or a song is described under its name.
pub fn about(item: &Item, kept: &Kept) -> String {
    match kept.left.get(&item.path) {
        Some(left) => format!("{} of {}", clock(left.at), clock(left.length)),
        None => item.taken.format("%-d %B %Y").to_string(),
    }
}

/// Puts them in an order nobody could guess.
pub fn mix(paths: &mut [PathBuf]) {
    let mut seed = chrono::Utc::now().timestamp_subsec_nanos() as usize | 1;
    for at in (1..paths.len()).rev() {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        paths.swap(at, (seed >> 33) % (at + 1));
    }
}

/// Films and music that are in one folder, such as an album.
pub fn beside(files: &[Item], path: &Path) -> Vec<PathBuf> {
    let kind = Kind::of(path);
    let mut all: Vec<PathBuf> = files.iter().filter(|item| Some(item.kind) == kind && item.path.parent() == path.parent()).map(|item| item.path.clone()).collect();
    all.sort();
    if all.is_empty() { vec![path.into()] } else { all }
}
