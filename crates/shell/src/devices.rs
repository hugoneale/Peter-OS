//! Watching what is plugged in, and the slow work of opening, copying and
//! backing up, which all happens away from the screen.

use crate::app::App;
use companion_core::{
    albums::{self, Seen},
    backup::{self, Missing, Plan, Report, Source},
    copying::{Bring, Done, Job, Progress, same_file},
    files::{Item, Kind, scan},
    intent::{Page, today},
    log,
};
use companion_platform::{self as platform, Device, DeviceKind, DiscMusic, FilmDisc, JoinStep, Result, portable};
use eframe::egui::Context;
use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant, SystemTime},
};

/// One line in a folder on a device.
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    /// `None` for a folder.
    pub kind: Option<Kind>,
    /// Only for cameras and phones, which are shown newest first.
    pub changed: Option<SystemTime>,
}

pub struct Browse {
    pub device: Device,
    pub root: PathBuf,
    pub folder: PathBuf,
    /// `None` while it is being read, which is slow on phones.
    pub entries: Option<Vec<Entry>>,
    /// Which page of pictures is shown.
    pub page: usize,
    /// The songs, when it is a music disc.
    pub music: Option<DiscMusic>,
    /// The films, once they are known. `Some(None)` when it is not a film disc.
    pub films: Option<Option<Films>>,
}


#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// My Files itself, with what is plugged in at the top.
    #[default]
    Files,
    /// The list of everything connected.
    List,
    Browse,
}

pub enum Answer {
    Opened(Device, Result<PathBuf>),
    Removed(Device, Result<()>),
    /// The first folder worth showing, for the device that has this top.
    First(PathBuf, PathBuf),
    Folder(PathBuf, io::Result<Vec<Entry>>),
    /// A file from a camera is here now, and can be shown.
    Fetched(PathBuf, io::Result<PathBuf>),
    Music(PathBuf, Result<DiscMusic>),
    Films(PathBuf, Option<Films>),
    NewPhotos(Device, io::Result<Vec<PathBuf>>),
    Looking(Result<()>),
    Step(JoinStep, Sender<bool>),
    Joined(Device, Result<()>),
    Left(Device, Result<()>),
    BackedUp(std::io::Result<Report>),
    Missing(Option<Missing>),
    Restored(usize, usize),
}

/// What kind of film disc it is, and its films when they are not locked.
pub type Films = (FilmDisc, Option<DiscMusic>);

pub struct Copying {
    pub title: String,
    job: Job,
    /// Shown when it is finished, such as "in the folder “Christmas”".
    place: String,
}

pub struct Devices {
    pub list: Vec<Device>,
    news: Receiver<Vec<Device>>,
    look_again: Sender<()>,
    /// The first look only finds what was already there.
    settled: bool,
    pub screen: Screen,
    pub browse: Option<Browse>,
    /// Choosing files to put on this device.
    pub sending: Option<Device>,
    pub busy: Option<String>,
    /// It was asked for by name, so it plays as soon as its songs are known.
    play_disc: bool,
    /// The film disc that VLC is playing.
    film: Option<platform::Film>,
    answers: Receiver<Answer>,
    answer: Sender<Answer>,
    pub looking: Option<Instant>,
    pub step: Option<(JoinStep, Sender<bool>)>,
    pub copying: Option<Copying>,
    /// Made safe to pull out, so its going needs no warning.
    removed: Vec<String>,
    pub plan: Plan,
    pub backing: Option<Arc<Progress>>,
    pub missing: Option<Missing>,
    tried: Option<Instant>,
}

impl Devices {
    pub fn new(ctx: &Context, plan: Plan) -> Self {
        let (send, news) = channel();
        let (look_again, wanted) = channel();
        let (answer, answers) = channel();
        let ctx = ctx.clone();
        // The tests say what is connected, whatever computer they run on.
        if !cfg!(test) {
            std::thread::spawn(move || {
                let mut last = None;
                loop {
                    let now = platform::devices();
                    if last.as_ref() != Some(&now) {
                        last = Some(now.clone());
                        if send.send(now).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    if wanted.recv_timeout(Duration::from_secs(3)) == Err(std::sync::mpsc::RecvTimeoutError::Disconnected) {
                        return;
                    }
                }
            });
        }
        Self {
            list: Vec::new(),
            news,
            look_again,
            settled: false,
            screen: Screen::Files,
            browse: None,
            sending: None,
            busy: None,
            play_disc: false,
            film: None,
            answers,
            answer,
            looking: None,
            step: None,
            copying: None,
            removed: Vec::new(),
            plan,
            backing: None,
            missing: None,
            tried: None,
        }
    }

    pub fn storage(&self) -> impl Iterator<Item = &Device> {
        self.list.iter().filter(|device| device.kind.is_storage())
    }

    /// Runs something slow on another thread.
    pub fn away(&self, ctx: &Context, work: impl FnOnce() -> Answer + Send + 'static) {
        let (answer, ctx) = (self.answer.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = answer.send(work());
            ctx.request_repaint();
        });
    }

    pub fn is_busy(&self) -> bool {
        self.busy.is_some() || self.copying.is_some() || self.backing.is_some()
    }

    /// The chosen backup drive, if it is plugged in.
    pub fn backup_drive(&self) -> Option<&Device> {
        self.list.iter().find(|device| !self.plan.drive.is_empty() && device.drive.as_ref() == Some(&self.plan.drive))
    }
}

/// "12 GB free", counted the way shops do.
pub fn space(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => "less than 1 MB".into(),
        1_000_000..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ if bytes < 10_000_000_000 => format!("{:.1} GB", bytes as f64 / 1e9),
        _ => format!("{} GB", bytes / 1_000_000_000),
    }
}

pub fn about(device: &Device) -> String {
    let kind = device.kind.name();
    match (device.free, device.size) {
        _ if device.trouble.is_some() => format!("{kind}, can't be opened"),
        // The size of its songs says nothing to anybody.
        _ if device.kind == DeviceKind::MusicDisc => kind.to_owned(),
        (Some(free), _) if !device.read_only => format!("{kind}, {} free", space(free)),
        (_, Some(size)) => format!("{kind}, {}", space(size)),
        _ => kind.to_owned(),
    }
}

/// Without a folder of its own, so only `portable` can read it.
fn is_portable(device: &Device) -> bool {
    device.place.is_none() && matches!(device.kind, DeviceKind::Camera | DeviceKind::Phone)
}

fn stopped_answering(device: &Device) -> String {
    let check = if device.kind == DeviceKind::Phone { "Unlock the phone" } else { "Check that it is switched on" };
    format!("“{}” has stopped answering. {check}, and that the lead is in, then open it again. Nothing on it has been changed.", device.name)
}

/// Brings one file off a camera, for the copying in `companion_core`.
fn bring(from: &Path, to: &Path, progress: &Progress) -> io::Result<()> {
    portable::fetch(from, to, |count| {
        progress.bytes.fetch_add(count, Ordering::Relaxed);
        !progress.stop.load(Ordering::Relaxed)
    })
    .inspect_err(|why| {
        if why.kind() != io::ErrorKind::Interrupted {
            log::fault("copying from a camera or phone", why);
        }
    })
}

/// The photographs and films on a camera that are not among `here`.
fn new_on_camera(root: &Path, here: &[Item], scratch: &Path) -> io::Result<Vec<PathBuf>> {
    let found: Vec<Seen> = portable::every_file(root)?
        .into_iter()
        .filter(|one| matches!(Kind::of(&one.path), Some(Kind::Photo | Kind::Film)))
        .map(|one| Seen { path: one.path, size: one.size, changed: one.changed })
        .collect();
    let folder = tempfile::tempdir_in(scratch)?;
    let copy = folder.path().join("compare");
    let held = RefCell::new(PathBuf::new());
    albums::not_yet_brought(&found, here, |one, there| {
        if *held.borrow() != one {
            held.take();
            portable::fetch(one, &copy, |_| true)?;
            held.replace(one.to_owned());
        }
        Ok(same_file(&copy, there))
    })
}

/// A copy to look at. The one before it is not kept.
fn fetch_to_show(path: &Path, scratch: &Path) -> io::Result<PathBuf> {
    let folder = scratch.join("device");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    // A new place each time, because a film that is still playing can't be written over.
    let to = tempfile::tempdir_in(&folder)?.keep().join(path.file_name().unwrap_or_default());
    portable::fetch(path, &to, |_| true)?;
    Ok(to)
}

fn read_portable(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = portable::list(folder)?
        .into_iter()
        .filter_map(|one| {
            let kind = if one.folder { None } else { Some(Kind::of(&one.path)?) };
            Some(Entry { name: one.path.file_name()?.to_string_lossy().into_owned(), path: one.path, kind, changed: one.changed })
        })
        .collect();
    entries.sort_by_key(|entry| (entry.kind.is_some(), entry.kind.and(entry.changed).map(std::cmp::Reverse), entry.name.to_lowercase()));
    Ok(entries)
}

fn read_folder(folder: &Path) -> Vec<Entry> {
    let mut entries: Vec<Entry> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if name.starts_with('.') || name == "System Volume Information" || name == "$RECYCLE.BIN" || name == "lost+found" {
                return None;
            }
            // Links are not followed, as they can lead off the device.
            let kind = if entry.file_type().ok()?.is_dir() { None } else { Some(Kind::of(&path)?) };
            Some(Entry { name, path, kind, changed: None })
        })
        .collect();
    entries.sort_by_key(|entry| (entry.kind.is_some(), entry.name.to_lowercase()));
    entries
}

impl App {
    pub fn device_work(&mut self, ctx: &Context) {
        while let Ok(list) = self.devices.news.try_recv() {
            self.devices_changed(list);
        }
        while let Ok(answer) = self.devices.answers.try_recv() {
            self.device_answer(answer, ctx);
        }
        if let Some(done) = self.devices.copying.as_ref().and_then(|copying| copying.job.finished()) {
            if let Some(copying) = self.devices.copying.take() {
                self.copied(done, &copying.place);
                self.look_for_files(ctx);
                // Nothing is ever put on a camera, and reading it again is slow.
                if self.devices.browse.as_ref().is_some_and(|browse| !portable::holds(&browse.folder)) {
                    self.refresh_folder(ctx);
                }
            }
        }
        if self.devices.looking.is_some_and(|since| since.elapsed() > Duration::from_secs(60)) {
            self.stop_looking(ctx);
        }
        self.back_up_if_due(ctx);
    }

    pub fn devices_changed(&mut self, list: Vec<Device>) {
        let old = std::mem::replace(&mut self.devices.list, list);
        if !std::mem::replace(&mut self.devices.settled, true) {
            return;
        }
        let has = |list: &[Device], id: &str| list.iter().any(|device| device.id == id);
        let come: Vec<Device> = self.devices.storage().filter(|device| !has(&old, &device.id)).cloned().collect();
        let gone: Vec<Device> = old.into_iter().filter(|device| device.kind.is_storage() && !has(&self.devices.list, &device.id)).collect();
        for device in gone {
            let safe = self.devices.removed.iter().any(|id| *id == device.id);
            let shown = self.devices.browse.as_ref().is_some_and(|browse| browse.device.id == device.id);
            if shown && !safe && is_portable(&device) {
                // Many cameras do this by themselves after a minute or two.
                self.say(format!("“{}” has switched itself off, or its lead has come loose. Nothing on it has been changed. Switch it on again to go on.", device.name));
            }
            self.devices.removed.retain(|id| *id != device.id);
            if self.devices.browse.as_ref().is_some_and(|browse| browse.device.id == device.id) {
                self.devices.browse = None;
                self.devices.screen = Screen::Files;
            }
            if self.devices.sending.as_ref().is_some_and(|sending| sending.id == device.id) {
                self.devices.sending = None;
            }
            // The next disc has songs with the same names.
            if device.kind == DeviceKind::MusicDisc {
                self.player.disc = DiscMusic::default();
            }
            if !safe && device.place.is_some() && !device.read_only {
                self.say(format!("“{}” was taken out before it was ready. It is probably fine, but check anything you had just copied to it. Next time, press Safe to remove first.", device.name));
            }
        }
        if let Some(device) = come.last().filter(|device| device.kind == DeviceKind::MusicDisc && device.trouble.is_none()) {
            self.say(format!("Your music disc is ready. Press “{}” in Music and films, or in My Files, to see its songs.", device.name));
        } else if let Some(device) = come.last() {
            self.say(format!("{} “{}” is connected. You will find it at the top of My Files.", device.kind.name(), device.name));
        }
    }

    pub fn open_device(&mut self, device: &Device, ctx: &Context) {
        if let Some(why) = &device.trouble {
            return self.say(why.clone());
        }
        self.devices.busy = Some(format!("Opening “{}”…", device.name));
        let device = device.clone();
        self.devices.away(ctx, move || {
            let place = platform::open_device(&device);
            Answer::Opened(device, place)
        });
    }

    pub fn remove_device(&mut self, device: &Device, ctx: &Context) {
        if self.devices.copying.is_some() || self.devices.backing.is_some() {
            return self.say("Files are still being copied. Please wait until that has finished.");
        }
        let browsed = self.devices.browse.take().filter(|browse| browse.device.id == device.id).map(|browse| browse.root);
        self.devices.screen = if self.devices.screen == Screen::Browse { Screen::Files } else { self.devices.screen };
        self.photos.close();
        self.stop_film_disc();
        // A song that is still being read would keep the disc in.
        let root = browsed.or(device.place.clone());
        if self.player.on.as_ref().is_some_and(|on| root.is_some_and(|root| on.path.starts_with(root))) {
            self.stop_playing();
        }
        self.devices.busy = Some(format!("Getting “{}” ready to take out…", device.name));
        // Listed first, because the drive can be gone before the answer comes.
        self.devices.removed.push(device.id.clone());
        let device = device.clone();
        self.devices.away(ctx, move || {
            let result = platform::remove_device(&device);
            Answer::Removed(device, result)
        });
    }

    /// Plays the disc that is in the computer, if there is one.
    pub fn play_disc(&mut self, ctx: &Context) -> bool {
        let Some(device) = self.devices.list.iter().find(|device| matches!(device.kind, DeviceKind::MusicDisc | DeviceKind::Disc)).cloned() else { return false };
        self.devices.play_disc = device.trouble.is_none();
        self.open_device(&device, ctx);
        true
    }

    /// Otherwise it would go on behind Companion, where only its sound is noticed.
    pub fn stop_film_disc(&mut self) {
        if let Some(mut film) = self.devices.film.take()
            && film.is_on()
        {
            film.stop();
            self.say("I have stopped the film. The disc is still in the computer.");
        }
    }

    /// Hands the film disc that is open to VLC, which fills the screen with it.
    pub fn play_film_disc(&mut self) {
        let Some((root, kind)) = self.devices.browse.as_ref().and_then(|browse| Some((browse.root.clone(), browse.films.as_ref()?.as_ref()?.0))) else { return };
        self.stop_film_disc();
        // Two sounds at once would be a muddle.
        if self.player.on.is_some() {
            self.stop_playing();
        }
        match platform::play_film_disc(kind, &root) {
            Ok(film) => {
                self.devices.film = Some(film);
                self.say("Your film is starting. It can take a minute. To stop it and come back, press the Home button on the screen.");
            }
            Err(why) => self.say(why),
        }
    }

    /// Plays one of the films on the disc that is open, without VLC.
    pub fn play_disc_film(&mut self, place: usize, ctx: &Context) {
        let films = self.devices.browse.as_ref().and_then(|browse| browse.films.as_ref()?.as_ref()?.1.clone());
        let Some(films) = films else { return };
        let Some(path) = films.songs.get(place).map(|film| film.path.clone()) else { return };
        self.stop_film_disc();
        self.player.disc = films;
        self.play(vec![path], 0, ctx);
    }

    /// Plays the songs on the disc that is open, from this one on.
    pub fn play_disc_song(&mut self, place: usize, ctx: &Context) {
        let Some(music) = self.devices.browse.as_ref().and_then(|browse| browse.music.clone()) else { return };
        let songs = music.songs.iter().map(|song| song.path.clone()).collect();
        self.player.disc = music;
        self.play(songs, place, ctx);
    }

    pub fn show_folder(&mut self, folder: PathBuf, ctx: &Context) {
        let Some(browse) = &mut self.devices.browse else { return };
        browse.folder = folder.clone();
        browse.entries = None;
        browse.page = 0;
        self.devices.screen = Screen::Browse;
        let films_of = (browse.device.kind == DeviceKind::Disc && browse.films.is_none() && folder == browse.root).then(|| browse.device.name.clone());
        if browse.device.kind == DeviceKind::MusicDisc && browse.music.is_none() && folder == browse.root {
            let root = folder.clone();
            self.devices.away(ctx, move || {
                let music = platform::disc_music(&root);
                Answer::Music(root, music)
            });
        }
        if let Some(name) = films_of {
            let root = folder.clone();
            self.devices.away(ctx, move || {
                let films = FilmDisc::at(&root).map(|kind| (kind, platform::disc_films(&root, &name)));
                Answer::Films(root, films)
            });
        }
        self.devices.away(ctx, move || {
            let entries = if portable::holds(&folder) { read_portable(&folder).inspect_err(log::because("reading a folder on a camera or phone")) } else { Ok(read_folder(&folder)) };
            Answer::Folder(folder, entries)
        });
    }

    /// The songs in the folder of a stick or a disc that is open, when this is one of them.
    pub fn on_device_beside(&self, path: &Path) -> Option<Vec<PathBuf>> {
        let entries = self.devices.browse.as_ref()?.entries.as_ref()?;
        let songs: Vec<PathBuf> = entries.iter().filter(|entry| entry.kind == Some(Kind::Music)).map(|entry| entry.path.clone()).collect();
        songs.iter().any(|song| song == path).then_some(songs)
    }

    fn refresh_folder(&mut self, ctx: &Context) {
        if let Some(folder) = self.devices.browse.as_ref().map(|browse| browse.folder.clone()) {
            self.show_folder(folder, ctx);
        }
    }

    fn device_answer(&mut self, answer: Answer, ctx: &Context) {
        let _ = self.devices.look_again.send(());
        match answer {
            Answer::Opened(device, Ok(place)) => {
                self.devices.busy = None;
                if self.page != Page::Files {
                    self.go(Page::Files, ctx);
                }
                self.say(format!("Here is “{}”.", device.name));
                self.devices.browse = Some(Browse { device, root: place.clone(), folder: place.clone(), entries: None, page: 0, music: None, films: None });
                if !portable::holds(&place) {
                    return self.show_folder(place, ctx);
                }
                self.devices.screen = Screen::Browse;
                self.devices.away(ctx, move || {
                    let first = portable::first_folder(&place).unwrap_or_else(|_| place.clone());
                    Answer::First(place, first)
                });
            }
            Answer::First(root, first) => {
                if self.devices.browse.as_ref().is_some_and(|browse| browse.root == root && browse.folder == root) {
                    self.show_folder(first, ctx);
                }
            }
            Answer::Fetched(from, result) => {
                self.devices.busy = None;
                // Somebody who has gone elsewhere since does not want it now.
                let Some(browse) = self.devices.browse.as_ref().filter(|browse| from.starts_with(&browse.root)) else { return };
                match result {
                    Ok(path) => self.open(&path, ctx),
                    Err(why) if why.kind() == io::ErrorKind::StorageFull => self.say("There is not enough room on this computer to open that."),
                    Err(_) => self.say(stopped_answering(&browse.device)),
                }
            }
            Answer::Opened(_, Err(why)) => {
                self.devices.busy = None;
                self.devices.play_disc = false;
                self.say(why);
            }
            Answer::Removed(device, result) => {
                self.devices.busy = None;
                match result {
                    Ok(()) => self.say(format!("You can take “{}” out now.", device.name)),
                    Err(why) => {
                        self.devices.removed.retain(|id| *id != device.id);
                        self.say(why);
                    }
                }
            }
            Answer::Folder(folder, entries) => {
                if let Some(browse) = self.devices.browse.as_mut().filter(|browse| browse.folder == folder) {
                    let trouble = entries.is_err().then(|| stopped_answering(&browse.device));
                    browse.entries = Some(entries.unwrap_or_default());
                    if let Some(trouble) = trouble {
                        self.say(trouble);
                    }
                }
            }
            Answer::Films(root, films) => {
                let play = std::mem::take(&mut self.devices.play_disc);
                let Some(browse) = self.devices.browse.as_mut().filter(|browse| browse.root == root) else { return };
                let (is_film, is_open) = (films.is_some(), films.as_ref().is_some_and(|(_, films)| films.is_some()));
                browse.films = Some(films);
                if play && is_open {
                    self.play_disc_film(0, ctx);
                } else if play && is_film {
                    self.play_film_disc();
                }
            }
            Answer::Music(root, music) => {
                let play = std::mem::take(&mut self.devices.play_disc);
                let Some(browse) = self.devices.browse.as_mut().filter(|browse| browse.root == root) else { return };
                match music {
                    Ok(music) => {
                        browse.music = Some(music);
                        if play {
                            self.play_disc_song(0, ctx);
                        }
                    }
                    Err(why) => {
                        browse.music = Some(DiscMusic::default());
                        self.say(why);
                    }
                }
            }
            Answer::NewPhotos(device, photos) => {
                self.devices.busy = None;
                let Ok(photos) = photos else { return self.say(stopped_answering(&device)) };
                if photos.is_empty() {
                    return self.say("There are no new photographs. Everything on it is already in your Pictures.");
                }
                let album = format!("From {} {}", device.name, today().format("%-d %B %Y"));
                self.copy_to_album(photos, &album, ctx);
            }
            Answer::Looking(result) => {
                if let Err(why) = result {
                    self.devices.looking = None;
                    self.say(why);
                }
            }
            Answer::Step(step, reply) => {
                self.say(match &step {
                    JoinStep::TypeCode(code) => format!("Type {code} on the new keyboard, then press Enter on it."),
                    JoinStep::SameCode(code) => format!("Is the other device showing the number {code}?"),
                });
                self.devices.step = Some((step, reply));
            }
            Answer::Joined(device, result) => {
                self.devices.busy = None;
                self.devices.step = None;
                self.say(match result {
                    Ok(()) => format!("“{}” is connected and ready to use. It will come back by itself next time.", device.name),
                    Err(why) => why,
                });
            }
            Answer::Left(device, result) => {
                self.devices.busy = None;
                self.say(match result {
                    Ok(()) => format!("“{}” is disconnected.", device.name),
                    Err(why) => why,
                });
            }
            Answer::BackedUp(result) => self.backed_up(result),
            Answer::Missing(missing) => {
                self.devices.busy = None;
                if missing.is_none() {
                    self.say("I could not find a backup on that drive.");
                }
                self.devices.missing = missing;
            }
            Answer::Restored(back, failed) => {
                self.devices.busy = None;
                self.devices.missing = None;
                self.look_for_files(ctx);
                self.say(if failed == 0 {
                    format!("{} back where they belong.", files(back, "file is", "files are"))
                } else {
                    format!("{} back. {failed} could not be copied.", files(back, "file is", "files are"))
                });
            }
        }
    }

    // ---- Copying ----------------------------------------------------------

    pub fn copy_files(&mut self, files: Vec<PathBuf>, to: PathBuf, title: String, place: String, ctx: &Context) {
        if self.devices.copying.is_some() {
            return self.say("I am still copying. Please wait until that has finished.");
        }
        self.say(format!("{title}."));
        let ctx = ctx.clone();
        let by = files.first().is_some_and(|file| portable::holds(file)).then_some(bring as Bring);
        let job = Job::start(files, to, by, move || ctx.request_repaint());
        self.devices.copying = Some(Copying { title, job, place });
    }

    pub fn copy_to_album(&mut self, photos: Vec<PathBuf>, album: &str, ctx: &Context) {
        let Some(pictures) = self.folders.pictures.clone() else {
            return self.say("I could not find your Pictures folder.");
        };
        // Copied twice in one day, the second lot goes in the same album.
        let folder = match albums::create(&pictures, album) {
            Ok(folder) => folder,
            Err(_) => pictures.join(album.replace(['/', ':'], " ")),
        };
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let count = photos.len();
        self.copy_files(photos, folder, format!("Copying {}", files(count, "photograph", "photographs")), format!("in the album “{name}”, in Pictures"), ctx);
    }

    /// Photographs and films go to Pictures, and everything else to Documents.
    pub fn copy_here(&mut self, path: PathBuf, kind: Kind, ctx: &Context) {
        let visual = matches!(kind, Kind::Photo | Kind::Film);
        let (folder, name) = if visual { (self.folders.pictures.clone(), "in Pictures") } else { (self.folders.documents.clone(), "in Documents") };
        let Some(folder) = folder else { return self.say("I could not find where to put it.") };
        let title = format!("Copying “{}”", path.file_stem().unwrap_or_default().to_string_lossy());
        self.copy_files(vec![path], folder, title, name.into(), ctx);
    }

    /// Opens something on a device. From a camera it has to be fetched first.
    pub fn open_from_device(&mut self, path: &Path, ctx: &Context) {
        if !portable::holds(path) {
            return self.open(path, ctx);
        }
        if self.devices.is_busy() {
            return self.say("I am still busy with the last thing. Please wait until that has finished.");
        }
        self.devices.busy = Some(format!("Getting “{}”. A film can take a few minutes…", path.file_stem().unwrap_or_default().to_string_lossy()));
        let (path, scratch) = (path.to_owned(), self.scratch.clone());
        self.devices.away(ctx, move || {
            let here = fetch_to_show(&path, &scratch).inspect_err(log::because("opening something on a camera or phone"));
            Answer::Fetched(path, here)
        });
    }

    /// Looks through the whole device for photographs that are not here yet.
    pub fn copy_new_photos(&mut self, ctx: &Context) {
        let Some(browse) = &self.devices.browse else { return };
        let (device, root) = (browse.device.clone(), browse.root.clone());
        let here: Vec<Item> = self.files.iter().filter(|item| matches!(item.kind, Kind::Photo | Kind::Film)).cloned().collect();
        self.devices.busy = Some("Looking for new photographs. This can take a few minutes…".into());
        let scratch = self.scratch.clone();
        self.devices.away(ctx, move || {
            if portable::holds(&root) {
                let new = new_on_camera(&root, &here, &scratch).inspect_err(log::because("looking for new photographs on a camera or phone"));
                return Answer::NewPhotos(device, new);
            }
            let mut found = scan(&[root]);
            found.retain(|item| matches!(item.kind, Kind::Photo | Kind::Film));
            Answer::NewPhotos(device, Ok(albums::not_yet_copied(&found, &here)))
        });
    }

    fn copied(&mut self, done: Done, place: &str) {
        let mut text = match (done.copied.len(), done.already_there) {
            (0, 0) if done.stopped => "I have stopped. Nothing was copied.".to_owned(),
            (0, 0) => "I could not copy that.".to_owned(),
            (0, _) => format!("That is already {place}, so I have not copied it again."),
            (count, 0) => format!("{} now {place}.", files(count, "file is", "files are")),
            (count, there) => format!("{} now {place}. {} there already.", files(count, "file is", "files are"), files(there, "was", "were").replace("1 was", "One was")),
        };
        if done.stopped && !done.copied.is_empty() {
            text += " I stopped before the rest.";
        }
        if !done.failed.is_empty() {
            text += &format!(" {} could not be copied. There may not be enough room, or the device may have come loose.", files(done.failed.len(), "file", "files"));
        }
        self.say(text);
    }

    pub fn copy_progress(&self) -> Option<(String, f32)> {
        let copying = self.devices.copying.as_ref()?;
        let (done, total) = (copying.job.done_so_far(), copying.job.total);
        Some((format!("{}: {done} of {total}", copying.title), done as f32 / total.max(1) as f32))
    }

    pub fn stop_copying(&mut self) {
        if let Some(copying) = &self.devices.copying {
            copying.job.stop();
        }
    }

    // ---- Wireless ---------------------------------------------------------

    pub fn look_for_wireless(&mut self, ctx: &Context) {
        self.devices.looking = Some(Instant::now());
        self.say("I am looking for wireless devices. Switch yours on, and hold its pairing button until a light flashes.");
        self.devices.away(ctx, || Answer::Looking(platform::look_for_wireless(true)));
    }

    pub fn stop_looking(&mut self, ctx: &Context) {
        if self.devices.looking.take().is_some() {
            self.devices.away(ctx, || Answer::Looking(platform::look_for_wireless(false).or(Ok(()))));
        }
    }

    pub fn join_wireless(&mut self, device: &Device, ctx: &Context) {
        self.stop_looking(ctx);
        self.devices.busy = Some(format!("Connecting “{}”…", device.name));
        let (device, steps, again) = (device.clone(), self.devices.answer.clone(), ctx.clone());
        self.devices.away(ctx, move || {
            let result = platform::join_wireless(&device, move |step| {
                let (reply, answer) = channel();
                // Only a number that must match needs an answer from the user.
                let wait = matches!(step, JoinStep::SameCode(_));
                let _ = steps.send(Answer::Step(step, reply));
                again.request_repaint();
                !wait || answer.recv_timeout(Duration::from_secs(60)).unwrap_or(false)
            });
            Answer::Joined(device, result)
        });
    }

    pub fn leave_wireless(&mut self, device: &Device, ctx: &Context) {
        self.devices.busy = Some(format!("Disconnecting “{}”…", device.name));
        let device = device.clone();
        self.devices.away(ctx, move || {
            let result = platform::leave_wireless(&device);
            Answer::Left(device, result)
        });
    }

    // ---- Backups ----------------------------------------------------------

    pub fn backup_sources(&self) -> Vec<Source> {
        let folder = |name: &str, folder: &Option<PathBuf>| folder.clone().map(|folder| Source { name: name.into(), folder });
        [folder("Documents", &self.folders.documents), folder("Pictures", &self.folders.pictures)].into_iter().flatten().collect()
    }

    fn save_plan(&mut self) {
        if self.store.save("backup", &self.devices.plan).is_err() {
            self.say("I could not save that. The disk may be full.");
        }
    }

    pub fn choose_backup_drive(&mut self, device: &Device, ctx: &Context) {
        let Some(drive) = device.drive.clone() else {
            return self.say("I can't recognise this drive again later, so please choose a different one.");
        };
        self.devices.plan = Plan { drive, drive_name: device.name.clone(), last: None, incomplete: false };
        self.devices.missing = None;
        self.save_plan();
        self.back_up(ctx);
    }

    pub fn stop_backups(&mut self) {
        self.devices.plan = Plan::default();
        self.save_plan();
        self.say("Automatic backups are off. The copies already made are still on the drive.");
    }

    /// Once a day, when the chosen drive is there.
    fn back_up_if_due(&mut self, ctx: &Context) {
        let plan = &self.devices.plan;
        let due = plan.last.is_none_or(|last| last < today()) || plan.incomplete;
        let waited = self.devices.tried.is_none_or(|at| at.elapsed() > Duration::from_secs(1800));
        if due && waited && !self.devices.is_busy() && self.devices.backup_drive().is_some() {
            self.back_up(ctx);
        }
    }

    pub fn back_up(&mut self, ctx: &Context) {
        if self.devices.backing.is_some() {
            return self.say("I am already making a backup.");
        }
        let Some(device) = self.devices.backup_drive().cloned() else {
            let name = self.devices.plan.drive_name.clone();
            return self.say(if name.is_empty() { "Please choose a drive for backups first.".to_owned() } else { format!("Please plug in “{name}” first.") });
        };
        self.save_letter();
        self.save_work();
        self.devices.tried = Some(Instant::now());
        let progress = Arc::new(Progress::default());
        self.devices.backing = Some(progress.clone());
        let (sources, records) = (self.backup_sources(), self.store.dir().to_owned());
        let now = chrono::Local::now().format("%Y-%m-%d %H%M").to_string();
        self.say(format!("I am making a backup on “{}”. You can carry on with something else.", device.name));
        self.devices.away(ctx, move || {
            let result = platform::open_device(&device).map_err(std::io::Error::other);
            Answer::BackedUp(result.and_then(|place| backup::run(&sources, &records, &place, &now, &progress)))
        });
    }

    fn backed_up(&mut self, result: std::io::Result<Report>) {
        self.devices.backing = None;
        let name = self.devices.plan.drive_name.clone();
        match result {
            Err(_) => return self.say(format!("I could not make a backup on “{name}”. It may be full, or only for reading.")),
            Ok(report) if report.stopped => return self.say("I have stopped the backup. What was copied so far is kept."),
            Ok(report) if report.full => {
                self.devices.plan.incomplete = true;
                self.say(format!("“{name}” is full, so the backup is not finished. A larger drive is needed."));
            }
            Ok(report) => {
                self.devices.plan.last = Some(today());
                self.devices.plan.incomplete = !report.failed.is_empty();
                self.say(match (report.copied, report.failed.len()) {
                    (0, 0) => "Your backup was already up to date.".to_owned(),
                    (copied, 0) => format!("Your backup is finished. {} copied.", files(copied, "file was", "files were")),
                    (copied, failed) => format!("Your backup is nearly complete. {} copied, but {failed} could not be.", files(copied, "file was", "files were")),
                });
            }
        }
        self.save_plan();
    }

    pub fn look_in_backup(&mut self, device: &Device, ctx: &Context) {
        self.devices.busy = Some("Looking at the backup…".into());
        let (device, sources) = (device.clone(), self.backup_sources());
        self.devices.away(ctx, move || {
            let place = platform::open_device(&device).ok();
            Answer::Missing(place.and_then(|place| backup::what_is_missing(&sources, &place)))
        });
    }

    pub fn restore_files(&mut self, ctx: &Context) {
        let Some(missing) = self.devices.missing.clone() else { return };
        self.devices.busy = Some("Bringing your files back…".into());
        self.devices.away(ctx, move || {
            let (back, failed) = backup::restore(&missing, &Progress::default());
            Answer::Restored(back, failed)
        });
    }

    /// The PIN and records go back to how they were in the backup.
    pub fn restore_records(&mut self) {
        let place = self.devices.backup_drive().and_then(|device| device.place.clone());
        let now = chrono::Local::now().format("%Y-%m-%d %H%M").to_string();
        let done = place.is_some_and(|place| backup::restore_records(&place, self.store.dir(), &now).is_ok());
        self.reopen_vault();
        self.say(if done {
            "Your private records are back as they were in the backup. If you had a PIN then, use that one."
        } else {
            "I could not bring those back. Your records here have not been changed."
        });
    }
}

/// "1 file is" or "3 files are".
pub fn files(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}
