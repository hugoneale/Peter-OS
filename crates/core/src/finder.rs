//! Finds everything the user has saved, in all the places it may be, and keeps
//! up with what changes. Listing a large disk takes a minute, so that is done
//! once, by several hands, and afterwards only the folders that changed are
//! looked in again. Nothing is ever opened that is only kept online.

use crate::files::{Item, Kind, camera_date, guessed_date, item, passes};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

/// Far more than anybody has. Each place has its own limit, so that one very
/// full folder can never hide the others.
const MOST: usize = 150_000;
const DEEPEST: usize = 40;
/// How many folders on one disk are listed at the same time.
const HANDS: usize = 4;

/// How looking in one place went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Fine,
    /// It is not there, or its disk is not connected.
    Missing,
    /// The computer would not let us in.
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub count: usize,
    pub state: State,
    /// Folders inside it that the computer would not open.
    pub refused: usize,
    /// It holds more than is listed.
    pub full: bool,
}

/// When a file was changed, and when the camera says the picture was taken.
type Dates = HashMap<PathBuf, (DateTime<Local>, DateTime<Local>)>;

#[derive(Default)]
struct Listing {
    /// Every folder that was looked in, with the files straight inside it.
    folders: BTreeMap<PathBuf, Vec<Item>>,
    refused: HashSet<PathBuf>,
    states: HashMap<PathBuf, State>,
    full: HashSet<PathBuf>,
}

/// Everything found so far.
#[derive(Default)]
pub struct Finder {
    places: Vec<PathBuf>,
    /// Places that are looked in for themselves, or that the user said no to.
    skip: HashSet<PathBuf>,
    found: Listing,
    dates: Dates,
}

/// What is kept between one start and the next.
#[derive(Serialize, Deserialize, Default)]
pub struct Kept {
    items: Vec<Item>,
    /// Pictures whose own date has been read.
    read: Vec<PathBuf>,
}

/// Paths are the same on Windows however they are written.
fn plain(path: &Path) -> PathBuf {
    if cfg!(windows) { path.to_string_lossy().to_lowercase().into() } else { path.to_owned() }
}

/// Without any that are there twice, or are inside another that comes to the same.
/// Those inside another stay: they are looked in first, and have their own limit.
pub fn tidy(places: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    places.into_iter().filter(|place| place.is_absolute() && seen.insert(plain(place))).collect()
}

/// A folder of the computer's own, or of a programming tool, with nobody's papers in it.
fn is_machinery(folder: &Path, name: &str) -> bool {
    let top = folder.parent().is_none();
    let is = |names: &[&str]| names.iter().any(|one| name.eq_ignore_ascii_case(one));
    is(&["node_modules", "target", "AppData", "$RECYCLE.BIN", "System Volume Information", "__pycache__", "site-packages", "lost+found"])
        || top && is(&["Windows", "Program Files", "Program Files (x86)", "ProgramData", "Recovery", "proc", "sys", "dev", "run", "tmp", "usr", "var"])
}

struct Job {
    folder: PathBuf,
    depth: usize,
    place: usize,
}

/// One list of folders still to do, for the hands that share a disk.
struct Queue {
    waiting: VecDeque<Job>,
    busy: usize,
}

struct Seen {
    files: Vec<Item>,
    inside: Vec<PathBuf>,
}

/// The files and folders straight inside one.
fn list(folder: &Path, dates: &Dates) -> Result<Seen, ErrorKind> {
    let mut seen = Seen { files: Vec::new(), inside: Vec::new() };
    for entry in std::fs::read_dir(folder).map_err(|why| why.kind())?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A link is not followed, so that nothing goes round in a circle.
        // OneDrive's folders are not links, though Windows marks them specially.
        let Ok(kind) = entry.file_type() else { continue };
        if !passes(&name) || kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            if !is_machinery(folder, &name) && !entry.metadata().is_ok_and(|meta| is_the_systems(&meta)) {
                seen.inside.push(path);
            }
        } else if let Some(kind) = Kind::of(&path) {
            let Ok(meta) = entry.metadata() else { continue };
            if is_the_systems(&meta) {
                continue;
            }
            seen.files.push(item(path, kind, &meta, |path, changed, _| known_date(path, changed, dates).unwrap_or_else(|| guessed_date(path, changed))));
        }
    }
    Ok(seen)
}

fn known_date(path: &Path, changed: DateTime<Local>, dates: &Dates) -> Option<DateTime<Local>> {
    dates.get(path).filter(|(when, _)| *when == changed).map(|(_, taken)| *taken)
}

/// Such as the pictures of record covers that a music player hides away.
#[cfg(windows)]
fn is_the_systems(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_AND_SYSTEM: u32 = 0x2 | 0x4;
    meta.file_attributes() & HIDDEN_AND_SYSTEM == HIDDEN_AND_SYSTEM
}

#[cfg(not(windows))]
fn is_the_systems(_: &std::fs::Metadata) -> bool {
    false
}

/// Which disk a place is on, as far as its name says.
fn disk(place: &Path) -> String {
    match place.components().next() {
        Some(std::path::Component::Prefix(letter)) => letter.as_os_str().to_string_lossy().to_uppercase(),
        _ => String::new(),
    }
}

/// Told now and then what there is so far, so that the first look does not
/// leave the user with nothing to see.
type Tell<'a> = &'a (dyn Fn(Vec<Item>) + Sync);
const OFTEN: Duration = Duration::from_millis(1500);

/// Looks through whole folders. `skip` are left for somebody else.
fn look(starts: Vec<Job>, skip: &HashSet<PathBuf>, dates: &Dates, tell: Option<Tell>) -> Listing {
    let told = Mutex::new(Instant::now());
    let mut disks: HashMap<String, VecDeque<Job>> = HashMap::new();
    let mut listing = Listing::default();
    let counts: Vec<_> = (0..starts.iter().map(|job| job.place + 1).max().unwrap_or(0)).map(|_| std::sync::atomic::AtomicUsize::new(0)).collect();
    let roots: HashMap<usize, PathBuf> = starts.iter().map(|job| (job.place, job.folder.clone())).collect();
    for job in starts {
        disks.entry(disk(&job.folder)).or_default().push_back(job);
    }
    let done = Mutex::new(&mut listing);
    std::thread::scope(|scope| {
        for waiting in disks.into_values() {
            // Both live until every hand has finished.
            let shared = std::sync::Arc::new((Mutex::new(Queue { waiting, busy: 0 }), Condvar::new()));
            for _ in 0..HANDS {
                let (shared, done, counts, roots, told) = (shared.clone(), &done, &counts, &roots, &told);
                scope.spawn(move || {
                    let (queue, more) = &*shared;
                    loop {
                        let job = {
                            let mut queue = lock(queue);
                            loop {
                                if let Some(job) = queue.waiting.pop_front() {
                                    queue.busy += 1;
                                    break job;
                                }
                                if queue.busy == 0 {
                                    return;
                                }
                                queue = more.wait(queue).unwrap_or_else(|broken| broken.into_inner());
                            }
                        };
                        let seen = list(&job.folder, dates);
                        let mut next = Vec::new();
                        {
                            let mut listing = lock(done);
                            match seen {
                                Ok(mut seen) => {
                                    let before = counts[job.place].fetch_add(seen.files.len(), std::sync::atomic::Ordering::Relaxed);
                                    if before + seen.files.len() > MOST {
                                        seen.files.truncate(MOST.saturating_sub(before));
                                        listing.full.insert(roots[&job.place].clone());
                                    } else if job.depth < DEEPEST {
                                        next = seen.inside;
                                    }
                                    listing.folders.insert(job.folder.clone(), seen.files);
                                }
                                Err(why) => {
                                    // Gone since it was seen, which is no fault.
                                    if why != ErrorKind::NotFound {
                                        listing.refused.insert(job.folder.clone());
                                    }
                                    if job.depth == 0 {
                                        let state = if why == ErrorKind::PermissionDenied { State::Refused } else { State::Missing };
                                        listing.states.insert(job.folder.clone(), state);
                                    }
                                }
                            }
                        }
                        if let Some(tell) = tell
                            && let Ok(mut last) = told.try_lock()
                            && last.elapsed() > OFTEN
                        {
                            let so_far = newest_first(&lock(done).folders);
                            tell(so_far);
                            *last = Instant::now();
                        }
                        let mut queue = lock(queue);
                        queue.busy -= 1;
                        queue.waiting.extend(next.into_iter().filter(|folder| !skip.contains(&plain(folder))).map(|folder| Job { folder, depth: job.depth + 1, place: job.place }));
                        drop(queue);
                        more.notify_all();
                    }
                });
            }
        }
    });
    listing
}

fn newest_first(folders: &BTreeMap<PathBuf, Vec<Item>>) -> Vec<Item> {
    let mut items: Vec<Item> = folders.values().flatten().cloned().collect();
    items.sort_by_key(|item| std::cmp::Reverse(item.changed));
    items
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Finder {
    /// Begins with what was found last time.
    pub fn from_kept(kept: Kept, places: Vec<PathBuf>) -> Self {
        let read: HashSet<PathBuf> = kept.read.into_iter().collect();
        let mut finder = Self { places, ..Self::default() };
        for item in kept.items {
            if read.contains(&item.path) {
                finder.dates.insert(item.path.clone(), (item.changed, item.taken));
            }
            // What is in a place that was taken away is not shown for a moment first.
            if let Some(folder) = item.path.parent().filter(|folder| finder.place_of(folder).is_some()) {
                finder.found.folders.entry(folder.into()).or_default().push(item);
            }
        }
        finder
    }

    pub fn keep(&self) -> Kept {
        // A name in no known alphabet can't be written down, and is found again anyway.
        let items: Vec<Item> = self.found.folders.values().flatten().filter(|item| item.path.to_str().is_some()).cloned().collect();
        let read = items.iter().filter(|item| self.dates.contains_key(&item.path)).map(|item| item.path.clone()).collect();
        Kept { items, read }
    }

    /// Looks everywhere again, but not in `off`.
    pub fn look_everywhere(&mut self, places: Vec<PathBuf>, off: &[PathBuf], tell: Option<Tell>) {
        self.places = places;
        self.skip = self.places.iter().chain(off).map(|place| plain(place)).collect();
        let starts = self.places.iter().enumerate().map(|(place, folder)| Job { folder: folder.clone(), depth: 0, place }).collect();
        let mut fresh = look(starts, &self.skip, &self.dates, tell);
        // A folder that could not be read just now still has what it had before.
        let before = std::mem::take(&mut self.found.folders);
        let lost: Vec<&PathBuf> = fresh.refused.iter().filter(|folder| fresh.states.get(*folder) != Some(&State::Refused)).collect();
        let kept: Vec<_> = before.into_iter().filter(|(folder, _)| lost.iter().any(|lost| folder.starts_with(lost)) && self.place_of(folder).is_some()).collect();
        for (folder, items) in kept {
            fresh.folders.entry(folder).or_insert(items);
        }
        self.found = fresh;
        let here: HashSet<&PathBuf> = self.found.folders.values().flatten().map(|item| &item.path).collect();
        self.dates.retain(|path, _| here.contains(path));
    }

    /// Looks again in the folders where something changed. Each may be a file, a
    /// folder, or something that has gone. False when nothing was different.
    pub fn look_again(&mut self, changed: &HashSet<PathBuf>) -> bool {
        let mut folders: HashSet<PathBuf> = HashSet::new();
        for path in changed {
            if self.found.folders.contains_key(path) || self.places.contains(path) {
                folders.insert(path.clone());
            }
            if let Some(above) = path.parent().filter(|above| self.found.folders.contains_key(*above)) {
                folders.insert(above.to_owned());
            }
        }
        let (mut gone, mut new, mut different) = (Vec::new(), Vec::new(), false);
        for folder in &folders {
            let Some(place) = self.place_of(folder) else { continue };
            match list(folder, &self.dates) {
                Ok(seen) => {
                    let inside: HashSet<&PathBuf> = seen.inside.iter().collect();
                    gone.extend(self.found.folders.keys().filter(|known| known.parent() == Some(folder) && !inside.contains(known) && !self.skip.contains(&plain(known))).cloned());
                    let depth = folder.components().count().saturating_sub(self.places[place].components().count()) + 1;
                    new.extend(seen.inside.iter().filter(|one| depth <= DEEPEST && !self.found.folders.contains_key(*one) && !self.skip.contains(&plain(one)) && !self.found.refused.contains(*one)).map(|one| Job { folder: one.clone(), depth, place }));
                    self.found.refused.remove(folder);
                    self.found.states.remove(folder);
                    let before = self.found.folders.insert(folder.clone(), seen.files.clone());
                    different |= before.is_none_or(|before| !same(&before, &seen.files));
                }
                Err(ErrorKind::NotFound) => gone.push(folder.clone()),
                // In use for a moment. It will be looked in again.
                Err(_) => {}
            }
        }
        for folder in gone {
            different = true;
            self.found.folders.retain(|known, _| !known.starts_with(&folder));
            if self.places.contains(&folder) {
                self.found.states.insert(folder, State::Missing);
            }
        }
        if !new.is_empty() {
            let more = look(new, &self.skip, &self.dates, None);
            different |= more.folders.values().any(|files| !files.is_empty());
            self.found.folders.extend(more.folders);
            self.found.refused.extend(more.refused);
        }
        different
    }

    /// Reads when some more pictures were taken. False when all have been read.
    pub fn read_dates(&mut self, most: usize) -> bool {
        let waiting: Vec<(PathBuf, DateTime<Local>)> = self.found.folders.values().flatten()
            .filter(|item| item.kind == Kind::Photo && !item.online_only && known_date(&item.path, item.changed, &self.dates).is_none())
            .take(most).map(|item| (item.path.clone(), item.changed)).collect();
        for (path, changed) in &waiting {
            let taken = camera_date(path).unwrap_or_else(|| guessed_date(path, *changed));
            self.dates.insert(path.clone(), (*changed, taken));
            let folder = path.parent().and_then(|folder| self.found.folders.get_mut(folder));
            if let Some(item) = folder.and_then(|items| items.iter_mut().find(|item| item.path == *path)) {
                item.taken = taken;
            }
        }
        !waiting.is_empty()
    }

    /// The nearest place that a folder is in.
    fn place_of(&self, folder: &Path) -> Option<usize> {
        self.places.iter().enumerate().filter(|(_, place)| folder.starts_with(place)).max_by_key(|(_, place)| place.components().count()).map(|(at, _)| at)
    }

    /// Every file, the newest first.
    pub fn items(&self) -> Vec<Item> {
        newest_first(&self.found.folders)
    }

    pub fn has_folder(&self, folder: &Path) -> bool {
        self.found.folders.contains_key(folder)
    }

    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        self.found.folders.keys().map(PathBuf::as_path)
    }

    pub fn places(&self) -> Vec<Place> {
        let state = |path: &PathBuf| self.found.states.get(path).copied().unwrap_or(State::Fine);
        let mut told: Vec<Place> = self.places.iter().map(|path| Place { path: path.clone(), count: 0, state: state(path), refused: 0, full: self.found.full.contains(path) }).collect();
        for (folder, items) in &self.found.folders {
            if let Some(at) = self.place_of(folder) {
                told[at].count += items.len();
            }
        }
        for folder in &self.found.refused {
            if let Some(at) = self.place_of(folder).filter(|at| self.places[*at] != *folder) {
                told[at].refused += 1;
            }
        }
        told
    }
}

/// The same files, in any order.
fn same(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len() && {
        let known: HashMap<&Path, &Item> = a.iter().map(|item| (item.path.as_path(), item)).collect();
        b.iter().all(|item| known.get(item.path.as_path()) == Some(&item))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, names: &[&str]) {
        for name in names {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
    }

    fn names(finder: &Finder) -> Vec<String> {
        let mut names: Vec<_> = finder.items().into_iter().map(|item| item.name).collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn everything_is_found_once_however_deep_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let deep = format!("Cloud/{}Deep.docx", "a/".repeat(20));
        write(dir.path(), &[&deep, "Cloud/Pictures/Boat.jpg", "Cloud/Loose.pdf", "Cloud/node_modules/No.txt", "Cloud/.hidden/No.pdf", "Cloud/run.exe", "Old/Will.odt"]);
        let place = |name: &str| dir.path().join(name);
        let mut finder = Finder::default();
        // Pictures is inside Cloud, and is counted by itself.
        finder.look_everywhere(tidy([place("Cloud/Pictures"), place("Cloud"), place("Old"), place("Cloud"), place("Nowhere")]), &[], None);
        assert_eq!(names(&finder), ["Boat", "Deep", "Loose", "Will"]);
        let told: Vec<_> = finder.places().into_iter().map(|place| (place.count, place.state)).collect();
        assert_eq!(told, [(1, State::Fine), (2, State::Fine), (1, State::Fine), (0, State::Missing)]);
        // Switched off, it is not found through the place around it either.
        finder.look_everywhere(vec![place("Cloud")], &[place("Cloud/Pictures")], None);
        assert_eq!(names(&finder), ["Deep", "Loose"]);
    }

    #[test]
    fn only_what_changed_is_looked_at_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, &["a/One.pdf", "a/b/Two.pdf", "c/Three.pdf"]);
        let mut finder = Finder::default();
        finder.look_everywhere(vec![root.into()], &[], None);
        let mut again = |paths: &[&str]| {
            let different = finder.look_again(&paths.iter().map(|path| root.join(path)).collect());
            (different, names(&finder))
        };
        assert_eq!(again(&["a/One.pdf"]), (false, vec!["One".into(), "Three".into(), "Two".into()]));
        write(root, &["a/Four.pdf", "new/inside/Five.pdf"]);
        fs::remove_dir_all(root.join("a/b")).unwrap();
        assert_eq!(again(&["a/Four.pdf", "new", "a/b"]), (true, vec!["Five".into(), "Four".into(), "One".into(), "Three".into()]));
        fs::rename(root.join("c"), root.join("d")).unwrap();
        fs::remove_file(root.join("a/One.pdf")).unwrap();
        assert_eq!(again(&["c", "d", "a/One.pdf"]), (true, vec!["Five".into(), "Four".into(), "Three".into()]));
    }

    #[test]
    fn what_was_found_is_there_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &["in/One.pdf", "in/IMG_20150612.jpg", "out/Two.pdf"]);
        let places = vec![dir.path().join("in"), dir.path().join("out")];
        let mut finder = Finder::default();
        finder.look_everywhere(places.clone(), &[], None);
        assert!(finder.read_dates(100));
        assert!(!finder.read_dates(100));
        let kept = serde_json::to_vec(&finder.keep()).unwrap();
        let again = Finder::from_kept(serde_json::from_slice(&kept).unwrap(), vec![places[0].clone()]);
        assert_eq!(names(&again), ["IMG_20150612", "One"]);
        assert_eq!(again.dates.len(), 1);
    }

    #[test]
    #[ignore = "only says how long it takes"]
    fn how_long_it_takes() {
        let dir = tempfile::tempdir().unwrap();
        for folder in 0..3000 {
            write(dir.path(), &(0..20).map(|at| format!("{}/{folder}/File {at}.pdf", folder % 50)).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>());
        }
        let timed = |what: &str, begun: std::time::Instant| println!("{what}: {:?}", begun.elapsed());
        let mut finder = Finder::default();
        let begun = std::time::Instant::now();
        finder.look_everywhere(vec![dir.path().into()], &[], None);
        timed("sixty thousand files", begun);
        let begun = std::time::Instant::now();
        finder.look_again(&HashSet::from([dir.path().join("7/7/File 3.pdf")]));
        timed("one that changed", begun);
        let begun = std::time::Instant::now();
        assert_eq!(finder.items().len(), 60_000);
        timed("the list", begun);
    }
}
