//! What Companion knows about the user's own files: the meaning of their
//! documents and the faces in their photographs. It is worked out quietly in the
//! background, on this computer, and kept in secret code. No AI service is ever
//! given it. Email and money records are never part of it.

use crate::{app::App, pages::photos};
use companion_core::{
    files::{Item, Kind},
    vault::Drawer,
};
use companion_paper::Pdf;
use companion_platform as platform;
use companion_sense::{
    ask::Known,
    faces::{self, Face, Picture},
    index::{Entry, Index, Names},
};
use eframe::egui::Context;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock, RwLockReadGuard,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

enum Order {
    /// The files there are now, when each was changed, and whether to look for faces.
    Files { files: Vec<(PathBuf, i64, Kind)>, faces: bool },
    /// Before the others, because the user is looking at it.
    First(PathBuf),
    Names(Names),
    Forget,
}

pub struct Recall {
    index: Arc<RwLock<Index>>,
    pub names: Names,
    /// Goes up whenever something was learnt or changed.
    pub round: u64,
    orders: Sender<Order>,
    learnt: Receiver<Option<Names>>,
    left: Arc<AtomicUsize>,
    /// The look round for files that was last passed on, and whether faces were wanted.
    passed: Option<(u64, bool, bool)>,
    /// Photographs of each person, for this look round and this much learnt.
    people: Option<((u64, u64), Arc<HashMap<String, Vec<Item>>>)>,
}

/// The key is beside it, in a file only this user can read. The documents and
/// photographs themselves are no better protected, and asking the computer's
/// password store would put a question on the screen at every start.
pub fn drawer(data: &Path) -> Option<Drawer> {
    // Two that ask at once, at the very first start, must get the same key.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner());
    let file = data.join("recall.key");
    let known = std::fs::read(&file).ok().and_then(|bytes| <[u8; 32]>::try_from(bytes).ok());
    let key = match known {
        Some(key) => key,
        None => {
            let key = Drawer::new_key().ok()?;
            let _ = std::fs::remove_file(&file);
            let mut options = std::fs::File::options();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            std::io::Write::write_all(&mut options.open(file).ok()?, &key).ok()?;
            key
        }
    };
    Some(Drawer::with(data.join("recall"), key))
}

/// The lines of each page.
fn pages(path: &Path, scratch: &Path) -> Vec<Vec<String>> {
    let pdf = |path: &Path| {
        let Ok(pdf) = Pdf::open(path) else { return Vec::new() };
        let line = |paragraph: companion_paper::Paragraph| if paragraph.cells.is_empty() { paragraph.text } else { paragraph.cells.join(" ") };
        (0..pdf.pages.min(40)).map(|page| pdf.words(page).into_iter().map(line).collect()).collect()
    };
    match path.extension().unwrap_or_default().to_string_lossy().to_lowercase().as_str() {
        "pdf" => pdf(path),
        "txt" | "csv" => {
            let read = || {
                let mut bytes = Vec::new();
                std::io::Read::take(std::fs::File::open(path).ok()?, 500_000).read_to_end(&mut bytes).ok()?;
                Some(bytes)
            };
            use std::io::Read;
            vec![String::from_utf8_lossy(&read().unwrap_or_default()).lines().map(str::to_owned).collect()]
        }
        "doc" | "rtf" => platform::to_pdf(path, scratch).map(|made| {
            let pages = pdf(&made);
            let _ = std::fs::remove_file(made);
            pages
        }).unwrap_or_default(),
        _ => companion_paper::inside(path).unwrap_or_default(),
    }
}

pub fn look_for_faces(path: &Path) -> Vec<Face> {
    let look = || {
        let picture = photos::read_whole(path, 1000)?;
        let rgb = picture.pixels().flat_map(|dot| [dot[0], dot[1], dot[2]]).collect();
        Some(faces::faces(&Picture { width: picture.width() as usize, height: picture.height() as usize, rgb }))
    };
    // A damaged picture must not stop the others.
    std::panic::catch_unwind(look).ok().flatten().unwrap_or_default()
}

/// Goes up when more kinds of document can be read than before.
const READER: &[u8] = b"2";

/// Documents that an earlier version found no words in are read once more.
fn forget_unread(index: &mut Index) {
    index.entries.retain(|path, entry| {
        let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        !entry.passages.is_empty() || !matches!(ending.as_str(), "pdf" | "doc" | "rtf")
    });
}

struct Worker {
    index: Arc<RwLock<Index>>,
    drawer: Option<Drawer>,
    scratch: PathBuf,
    waiting: Vec<(PathBuf, i64, Kind)>,
    unsaved: Option<Instant>,
}

impl Worker {
    fn index(&self) -> std::sync::RwLockWriteGuard<'_, Index> {
        self.index.write().unwrap_or_else(|broken| broken.into_inner())
    }

    fn save(&mut self) {
        self.unsaved = None;
        let bytes = postcard::to_stdvec(&*self.index());
        if let (Some(drawer), Ok(bytes)) = (&self.drawer, bytes) {
            if drawer.put("index", &bytes).is_ok() {
                let _ = drawer.put("reader", READER);
            }
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Files { files, faces } => {
                let mut index = self.index();
                let stale = index.catch_up(files.iter().map(|(path, changed, _)| (path.as_path(), *changed)));
                let known: HashMap<&Path, &(PathBuf, i64, Kind)> = files.iter().map(|file| (file.0.as_path(), file)).collect();
                let mut waiting: Vec<_> = stale.iter().filter_map(|path| known.get(path.as_path()).map(|file| (*file).clone())).filter(|file| faces || file.2 != Kind::Photo).collect();
                if faces {
                    waiting.extend(files.iter().filter(|(path, _, kind)| *kind == Kind::Photo && index.entries.get(path).is_some_and(|entry| entry.faces.is_none())).cloned());
                } else {
                    index.entries.values_mut().for_each(|entry| entry.faces = None);
                }
                // Documents first: they are quick, and asked about most.
                waiting.sort_by_key(|file| file.2 == Kind::Photo);
                waiting.reverse();
                drop(index);
                self.waiting = waiting;
            }
            Order::First(path) => {
                if let Some(at) = self.waiting.iter().position(|file| file.0 == path) {
                    let file = self.waiting.remove(at);
                    self.waiting.push(file);
                }
            }
            Order::Names(names) => {
                if let (Some(drawer), Ok(bytes)) = (&self.drawer, postcard::to_stdvec(&names)) {
                    let _ = drawer.put("names", &bytes);
                }
            }
            Order::Forget => {
                self.index().entries.clear();
                self.waiting.clear();
                self.unsaved = None;
                if let Some(drawer) = &self.drawer {
                    drawer.remove("index");
                    drawer.remove("reader");
                    drawer.remove("names");
                }
            }
        }
    }

    fn learn(&mut self, (path, changed, kind): (PathBuf, i64, Kind)) {
        let entry = match kind {
            Kind::Photo => Entry { changed, faces: Some(look_for_faces(&path)), ..Entry::default() },
            _ => {
                let read = std::panic::catch_unwind(|| pages(&path, &self.scratch)).unwrap_or_default();
                Entry::read(changed, &read, companion_core::intent::today())
            }
        };
        self.index().entries.insert(path, entry);
        self.unsaved.get_or_insert_with(Instant::now);
    }
}

impl Recall {
    pub fn new(data: &Path, scratch: &Path, ctx: &Context) -> Self {
        let index = Arc::new(RwLock::new(Index::default()));
        let left = Arc::new(AtomicUsize::new(0));
        let ((orders, ordered), (tell, learnt)) = (channel(), channel());
        let mut worker = Worker { index: index.clone(), drawer: None, scratch: scratch.to_owned(), waiting: Vec::new(), unsaved: None };
        let (data, ctx, count) = (data.to_owned(), ctx.clone(), left.clone());
        std::thread::spawn(move || {
            worker.drawer = drawer(&data);
            let kept = |name: &str| worker.drawer.as_ref()?.get(name);
            let names = kept("names").and_then(|bytes| postcard::from_bytes(&bytes).ok()).unwrap_or_default();
            if let Some(mut index) = kept("index").and_then(|bytes| postcard::from_bytes::<Index>(&bytes).ok()) {
                if kept("reader").as_deref() != Some(READER) {
                    forget_unread(&mut index);
                }
                *worker.index() = index;
            }
            if tell.send(Some(names)).is_err() {
                return;
            }
            ctx.request_repaint();
            loop {
                // Waits only when there is nothing to do.
                let order = if worker.waiting.is_empty() {
                    if worker.unsaved.is_some() {
                        worker.save();
                    }
                    match ordered.recv() {
                        Ok(order) => Some(order),
                        Err(_) => return,
                    }
                } else {
                    ordered.try_recv().ok()
                };
                if let Some(order) = order {
                    worker.obey(order);
                    count.store(worker.waiting.len(), Ordering::Relaxed);
                    continue;
                }
                let Some(file) = worker.waiting.pop() else { continue };
                let started = Instant::now();
                worker.learn(file);
                count.store(worker.waiting.len(), Ordering::Relaxed);
                if tell.send(None).is_err() {
                    return worker.save();
                }
                if worker.waiting.is_empty() || started.elapsed() > Duration::from_millis(100) {
                    ctx.request_repaint();
                }
                if worker.unsaved.is_some_and(|since| since.elapsed() > Duration::from_secs(60)) {
                    worker.save();
                }
                // Half the time at most, so that nothing else is slowed down.
                if !cfg!(test) {
                    std::thread::sleep(started.elapsed().min(Duration::from_secs(2)));
                }
            }
        });
        Self { index, names: Names::default(), round: 0, orders, learnt, left, passed: None, people: None }
    }

    pub fn index(&self) -> RwLockReadGuard<'_, Index> {
        self.index.read().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Stands in for finding a face, which needs a photograph of a real person.
    #[cfg(test)]
    pub fn pretend_face(&mut self, path: &Path, place: companion_sense::faces::Place, numbers: Vec<i8>) {
        let mut index = self.index.write().unwrap();
        let faces = index.entries.get_mut(path).unwrap().faces.get_or_insert_default();
        // The drawn ones may have been found too.
        faces.retain(|face| face.numbers.iter().filter(|number| **number == 0).count() > 120);
        faces.push(Face { place, numbers });
        self.round += 1;
    }

    /// How many files are still to be looked at.
    pub fn left(&self) -> usize {
        self.left.load(Ordering::Relaxed)
    }

    pub fn first(&self, path: &Path) {
        let _ = self.orders.send(Order::First(path.into()));
    }

    /// The faces in a photograph, once they have been looked for.
    pub fn faces(&self, path: &Path) -> Option<Vec<Face>> {
        self.index().entries.get(path)?.faces.clone()
    }

    pub fn names_changed(&mut self) {
        self.round += 1;
        let _ = self.orders.send(Order::Names(self.names.clone()));
    }

    /// A photograph is the same one after it has been moved.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let mut index = self.index.write().unwrap_or_else(|broken| broken.into_inner());
        if let Some(entry) = index.entries.remove(from) {
            index.entries.insert(to.into(), entry);
        }
        drop(index);
        self.round += 1;
    }
}

impl App {
    pub fn recall_work(&mut self) {
        while let Ok(news) = self.recall.learnt.try_recv() {
            self.recall.round += 1;
            if let Some(names) = news {
                self.recall.names = names;
            }
        }
        let now = (self.files_round, self.settings.know_files, self.settings.know_faces);
        if !self.lookout.whole || self.recall.passed == Some(now) {
            return;
        }
        self.recall.passed = Some(now);
        let wanted = |item: &&Item| match item.kind {
            _ if item.online_only => false,
            Kind::Photo => self.settings.know_faces,
            Kind::Film | Kind::Music => false,
            _ => self.settings.know_files,
        };
        let files = self.files.iter().filter(wanted).map(|item| (item.path.clone(), item.changed.timestamp(), item.kind)).collect();
        let _ = self.recall.orders.send(Order::Files { files, faces: self.settings.know_faces });
    }

    /// Everything learnt goes, and it is learnt again only if that is still wanted.
    pub fn forget_learnt(&mut self) {
        self.recall.names = Names::default();
        let _ = self.recall.orders.send(Order::Forget);
        self.recall.round += 1;
        self.recall.people = None;
    }

    /// Everybody with a named face, and the photographs of them, newest first.
    pub fn photos_of_people(&mut self) -> Arc<HashMap<String, Vec<Item>>> {
        let now = (self.files_round, self.recall.round);
        if let Some((of, people)) = &self.recall.people
            && *of == now
        {
            return people.clone();
        }
        let mut people: HashMap<String, Vec<Item>> = self.recall.names.0.iter().map(|named| (named.name.clone(), Vec::new())).collect();
        {
            let index = self.recall.index();
            for item in self.files.iter().filter(|item| item.kind == Kind::Photo) {
                for face in index.entries.get(&item.path).and_then(|entry| entry.faces.as_ref()).into_iter().flatten() {
                    if let Some(theirs) = self.recall.names.who(face).and_then(|(name, _)| people.get_mut(name))
                        && theirs.last().is_none_or(|last| last.path != item.path)
                    {
                        theirs.push(item.clone());
                    }
                }
            }
        }
        people.values_mut().for_each(|items| items.sort_by_key(|item| std::cmp::Reverse(item.taken)));
        let people = Arc::new(people);
        self.recall.people = Some((now, people.clone()));
        people
    }

    /// The people in Contacts, and anybody else whose face has a name.
    pub fn known_people(&self) -> Vec<Known<'_>> {
        let named = &self.recall.names.0;
        let mut known: Vec<Known> = named.iter().map(|one| Known { name: &one.name, who: self.circle.people.0.iter().find(|person| person.name.eq_ignore_ascii_case(&one.name)).map_or("", |person| person.who.as_str()), has_face: true }).collect();
        known.extend(self.circle.people.0.iter().filter(|person| !named.iter().any(|one| one.name.eq_ignore_ascii_case(&person.name))).map(|person| Known { name: &person.name, who: &person.who, has_face: false }));
        known
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_that_gave_no_words_are_read_again() {
        let mut index = Index::default();
        let read = |words: &str| Entry::read(1, &[vec![words.to_owned()]], companion_core::intent::today());
        index.entries.insert("empty.PDF".into(), Entry::default());
        index.entries.insert("bill.pdf".into(), read("The amount due for electricity is £84.20"));
        index.entries.insert("garden.jpg".into(), Entry::default());
        forget_unread(&mut index);
        let left: Vec<_> = index.entries.keys().map(|path| path.to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["bill.pdf", "garden.jpg"]);
    }
}
