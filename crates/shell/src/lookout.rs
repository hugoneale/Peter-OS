//! Keeps the list of the user's own files. It is there as soon as Companion
//! starts, from last time, then looked through again quietly, and after that
//! only the folders where something changed are looked in. The list is kept in
//! secret code beside what was learnt, and never leaves the computer.

use crate::recall::drawer;
use companion_core::{
    files::Item,
    finder::{Finder, Place, tidy},
    log,
};
use companion_platform::Folders;
use eframe::egui::Context;
use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant, SystemTime},
};

/// A file is often written in several goes, so there is a short wait after each change.
const REST: Duration = Duration::from_millis(700);
/// And no longer than this, when changes never stop.
const LONGEST: Duration = Duration::from_secs(5);
/// Looking everywhere quicker than this is no trouble, so it is simply done.
const QUICK: Duration = Duration::from_secs(2);
/// However well changes are followed, everything is looked at again after this.
const OLD: Duration = Duration::from_secs(6 * 60 * 60);
/// When changes came too fast to follow, everything has to be looked at again.
const CATCH_UP: Duration = Duration::from_secs(5 * 60);
/// How long changes to the list wait before it is written down.
const SAVE: Duration = Duration::from_secs(60);
const KEPT: &str = "files";

enum Word {
    /// Look everywhere. `must` is for when what was found so far can't be relied on.
    Look { more: Vec<PathBuf>, off: Vec<PathBuf>, must: bool },
    Changed(notify::Result<notify::Event>),
    Stop,
}

pub struct News {
    pub items: Vec<Item>,
    pub places: Vec<Place>,
    /// Everywhere has been looked in. Until then there may be more.
    pub whole: bool,
}

pub struct Lookout {
    words: Sender<Word>,
    pub news: Receiver<News>,
    /// Waiting to hear that everywhere has been looked in.
    pub looking: bool,
    /// Everywhere has been looked in at least once since Companion started.
    pub whole: bool,
    pub places: Vec<Place>,
    /// Other people with an account on this computer, whose files are private.
    pub others: Vec<String>,
    /// The folder that is open while another place is chosen, and what is inside it.
    pub picking: Option<PathBuf>,
    pub inside: Option<Vec<PathBuf>>,
}

impl Drop for Lookout {
    fn drop(&mut self) {
        let _ = self.words.send(Word::Stop);
    }
}

impl Lookout {
    pub fn new(data: &Path, folders: &Folders, ctx: &Context) -> Self {
        let ((words, heard), (tell, news)) = (channel(), channel());
        let worker = Worker {
            data: data.to_owned(),
            folders: folders.clone(),
            more: Vec::new(),
            off: Vec::new(),
            finder: Finder::default(),
            watcher: None,
            words: words.clone(),
            tell,
            ctx: ctx.clone(),
            changed: HashSet::new(),
            first: None,
            last: None,
            looked: None,
            overrun: false,
        };
        std::thread::spawn(move || worker.run(&heard));
        Self { words, news, looking: false, whole: false, places: Vec::new(), others: companion_platform::other_people(), picking: None, inside: None }
    }

    pub fn look(&mut self, more: &[PathBuf], off: &[PathBuf], must: bool) {
        self.looking = self.words.send(Word::Look { more: more.to_vec(), off: off.to_vec(), must }).is_ok();
    }
}

struct Worker {
    data: PathBuf,
    folders: Folders,
    more: Vec<PathBuf>,
    off: Vec<PathBuf>,
    finder: Finder,
    /// None when changes can't be followed here.
    watcher: Option<RecommendedWatcher>,
    words: Sender<Word>,
    tell: Sender<News>,
    ctx: Context,
    changed: HashSet<PathBuf>,
    /// When the first and the last of those came.
    first: Option<Instant>,
    last: Option<Instant>,
    /// When everywhere was last looked in, and how long it took.
    looked: Option<(Instant, Duration)>,
    /// Some changes were missed.
    overrun: bool,
}

impl Worker {
    fn send(&self, items: Vec<Item>, whole: bool) {
        let _ = self.tell.send(News { items, places: self.finder.places(), whole });
        self.ctx.request_repaint();
    }

    fn places(&self) -> Vec<PathBuf> {
        let also = self.folders.also.map(|also| also()).unwrap_or_default();
        tidy(self.folders.all().into_iter().chain(also).chain(self.more.iter().cloned())).into_iter().filter(|place| !self.off.contains(place)).collect()
    }

    fn run(mut self, heard: &Receiver<Word>) {
        let drawer = drawer(&self.data);
        // The first word says which places there are.
        match heard.recv() {
            Ok(Word::Look { more, off, .. }) => (self.more, self.off) = (more, off),
            _ => return,
        }
        let kept = drawer.as_ref().and_then(|drawer| drawer.get(KEPT)).and_then(|bytes| postcard::from_bytes(&bytes).ok());
        if let Some(kept) = kept {
            self.finder = Finder::from_kept(kept, self.places());
            self.send(self.finder.items(), false);
        }
        self.look_everywhere();
        // When the list has to be written down.
        let mut save_at = Some(Instant::now());
        let mut dates_left = true;
        let mut told = Instant::now();
        loop {
            let wait = if dates_left {
                Duration::ZERO
            } else if let (Some(first), Some(last)) = (self.first, self.last) {
                REST.saturating_sub(last.elapsed()).min(LONGEST.saturating_sub(first.elapsed()))
            } else if let Some(at) = save_at {
                at.saturating_duration_since(Instant::now())
            } else if self.overrun {
                CATCH_UP
            } else {
                OLD
            };
            match heard.recv_timeout(wait) {
                Ok(Word::Look { more, off, must }) => {
                    let other = (&more, &off) != (&self.more, &self.off);
                    (self.more, self.off) = (more, off);
                    let relied_on = self.watcher.is_some() && !self.overrun && self.looked.is_some_and(|(at, took)| took > QUICK && at.elapsed() < OLD);
                    if must || other || !relied_on {
                        self.look_everywhere();
                        dates_left = true;
                        save_at.get_or_insert_with(|| Instant::now() + SAVE);
                    } else {
                        self.look_again();
                        self.send(self.finder.items(), true);
                    }
                    continue;
                }
                Ok(Word::Changed(event)) => {
                    self.note(event);
                    // Changes that never stop must not put this off for ever.
                    if self.first.is_none_or(|first| first.elapsed() < LONGEST) {
                        continue;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Word::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
            let rested = self.last.is_some_and(|last| last.elapsed() >= REST) || self.first.is_some_and(|first| first.elapsed() >= LONGEST);
            if rested && self.look_again() {
                self.send(self.finder.items(), true);
                dates_left = true;
                save_at.get_or_insert_with(|| Instant::now() + SAVE);
            } else if dates_left {
                let begun = Instant::now();
                dates_left = self.finder.read_dates(16);
                if !dates_left || told.elapsed() > LONGEST {
                    told = Instant::now();
                    self.send(self.finder.items(), true);
                }
                if !dates_left {
                    save_at.get_or_insert_with(|| Instant::now() + SAVE);
                }
                // Half the time at most, so that nothing else is slowed down.
                if !cfg!(test) {
                    std::thread::sleep(begun.elapsed().min(Duration::from_secs(1)));
                }
            } else if save_at.is_some_and(|at| at <= Instant::now()) {
                save_at = None;
                if let (Some(drawer), Ok(bytes)) = (&drawer, postcard::to_stdvec(&self.finder.keep())) {
                    let _ = drawer.put(KEPT, &bytes).inspect_err(log::because("keeping the list of files"));
                }
            } else if self.looked.is_none_or(|(at, _)| at.elapsed() >= if self.overrun { CATCH_UP } else { OLD }) {
                self.look_everywhere();
                dates_left = true;
            }
        }
    }

    fn look_everywhere(&mut self) {
        let (begun, clock) = (Instant::now(), SystemTime::now());
        let places = self.places();
        self.changed.clear();
        (self.first, self.last, self.overrun) = (None, None, false);
        // Windows follows whole places, so it can begin before anything is missed.
        self.watcher = None;
        if cfg!(windows) {
            self.watch(places.iter().map(PathBuf::as_path).filter(|place| place.is_dir()), RecursiveMode::Recursive);
        }
        // Once there is a list, it is only replaced by a whole one.
        let (tell, ctx) = (self.tell.clone(), self.ctx.clone());
        let so_far = |items: Vec<Item>| {
            let _ = tell.send(News { items, places: Vec::new(), whole: false });
            ctx.request_repaint();
        };
        let is_first = self.finder.folders().next().is_none();
        self.finder.look_everywhere(places, &self.off.clone(), is_first.then_some(&so_far));
        if !cfg!(windows) {
            let folders: Vec<PathBuf> = self.finder.folders().map(Path::to_owned).collect();
            self.watch(folders.iter().map(PathBuf::as_path), RecursiveMode::NonRecursive);
            // Anything that changed after it was looked in, and before it was watched.
            let late = |folder: &PathBuf| std::fs::metadata(folder).and_then(|meta| meta.modified()).is_ok_and(|when| when >= clock);
            self.changed.extend(folders.into_iter().filter(late));
            if !self.changed.is_empty() {
                (self.first, self.last) = (Some(Instant::now()), Some(Instant::now()));
            }
        }
        self.looked = Some((Instant::now(), begun.elapsed()));
        let items = self.finder.items();
        let refused: usize = self.finder.places().iter().map(|place| place.refused + usize::from(place.state == companion_core::finder::State::Refused)).sum();
        log::number("looked for files, and found", items.len() as i64);
        if refused > 0 {
            log::number("folders the computer would not open", refused as i64);
        }
        self.send(items, true);
    }

    fn watch<'a>(&mut self, folders: impl Iterator<Item = &'a Path>, mode: RecursiveMode) {
        let words = self.words.clone();
        let watcher = RecommendedWatcher::new(move |event| drop(words.send(Word::Changed(event))), Config::default().with_follow_symlinks(false));
        let Ok(mut watcher) = watcher.inspect_err(log::because("following changes to files")) else { return };
        for folder in folders {
            if let Err(why) = watcher.watch(folder, mode) {
                // One that has just gone matters to nobody.
                if folder.exists() {
                    log::fault("following changes to files", &why.kind);
                    return;
                }
            }
        }
        self.watcher = Some(watcher);
    }

    fn note(&mut self, event: notify::Result<notify::Event>) {
        let Ok(event) = event else {
            self.overrun = true;
            return;
        };
        if event.need_rescan() {
            self.overrun = true;
        }
        if event.kind.is_access() {
            return;
        }
        // A folder has no ending, or none that is known: it is worked out later.
        let counts = |path: &PathBuf| companion_core::files::Kind::of(path).is_some() || path.extension().is_none() || path.is_dir() || self.finder.has_folder(path);
        let paths: Vec<PathBuf> = event.paths.into_iter().filter(counts).collect();
        if !paths.is_empty() {
            self.changed.extend(paths);
            self.first.get_or_insert_with(Instant::now);
            self.last = Some(Instant::now());
        }
    }

    /// Only where something changed. Whether the list is different now.
    fn look_again(&mut self) -> bool {
        (self.first, self.last) = (None, None);
        let changed = std::mem::take(&mut self.changed);
        if changed.is_empty() {
            return false;
        }
        let known: HashSet<PathBuf> = if cfg!(windows) { HashSet::new() } else { self.finder.folders().map(Path::to_owned).collect() };
        let different = self.finder.look_again(&changed);
        if !cfg!(windows)
            && let Some(watcher) = &mut self.watcher
        {
            for folder in self.finder.folders().filter(|folder| !known.contains(*folder)) {
                let _ = watcher.watch(folder, RecursiveMode::NonRecursive);
            }
        }
        different
    }
}
