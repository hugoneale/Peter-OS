//! Letters, spreadsheets and slides from the main screen's side: starting the
//! engine, what is open, and keeping it safe on the disk.

use companion_core::log;
use crate::{
    app::App,
    parts::{Part, part},
    sheets::Sheet,
    widgets::Icon,
};
use companion_core::{
    intent::{Page, today},
    letters,
    office::{Act, Command, Event, Now, Place, Sort},
    activity::Task,
};
use eframe::egui::{self, Context};
use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{Receiver, TryRecvError, channel},
    time::{Duration, Instant},
};

struct Running {
    canvas: tempfile::NamedTempFile,
    child: Child,
    commands: ChildStdin,
    events: Receiver<Event>,
}

/// A part of the document, drawn: its corner in the document, and how many of
/// the document's twips go into a pixel.
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    pub left: f64,
    pub top: f64,
    pub scale: f64,
}

/// What to do once everything has been saved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum After {
    Read,
    Print,
    Show,
}

/// The document that is open.
pub struct Work {
    pub path: PathBuf,
    pub title: String,
    pub sort: Sort,
    pub opened: bool,
    /// It has just been made, and is not a file yet.
    fresh: bool,
    pub size: [f64; 2],
    pub parts: Vec<String>,
    pub part: i32,
    pub cursor: Option<Place>,
    pub selected: Vec<Place>,
    pub object: Option<Place>,
    pub cell: (Option<Place>, String, String),
    /// What is being typed in the box above a spreadsheet.
    pub holds: Option<String>,
    /// How the writing is where the cursor is.
    pub now: Now,
    /// Which page the cursor is on, and how many there are.
    pub page: (usize, usize),
    /// What somebody who can't see the screen has just been told.
    pub said: String,
    /// They asked where they are, so the answer is said whatever the settings are.
    pub asked: bool,
    /// The file of an older kind that this came from. It is never changed.
    older: Option<PathBuf>,
    pub columns: Vec<(i64, i64)>,
    pub rows: Vec<(i64, i64)>,
    /// The paragraph with the cursor, and the cursor's place in it.
    pub line: (String, usize),
    /// The start of all of its words, as last saved.
    pub words: String,
    pub left: f64,
    pub top: f64,
    pub zoom: f32,
    /// Keeps the place for typing on the screen after something was typed.
    pub follow: bool,
    /// The keyboard belongs to the document for the next few pictures.
    pub ready: u8,
    pub changed: Option<Instant>,
    pub saving: bool,
    pub trouble: bool,
    /// How it was when it was opened, once something has been changed.
    pub before: Option<PathBuf>,
    pub after: Option<After>,
    pub finding: String,
    /// The word that may be wrong and is being looked at.
    pub mistake: usize,
    pub typing: bool,
    /// Something was typed, and `line` does not have it yet.
    pub waiting: bool,
}

pub struct Desk {
    folder: PathBuf,
    /// Tests that do not need it leave it alone.
    pub possible: bool,
    running: Option<Running>,
    faults: u32,
    pub work: Option<Work>,
    /// What a new one is going to be called.
    pub name: String,
    /// Its box is ready to type in as soon as it is shown.
    pub asking: bool,
    pub shown: Option<Command>,
    pub picture: Option<(egui::TextureHandle, Drawn)>,
    /// Slides being shown on the whole screen.
    pub show: Option<crate::pages::office::Show>,
}

impl Work {
    /// Could not be saved, or is about to be on a disk with no room for it.
    pub fn may_be_lost(&self) -> bool {
        const ROOM: u64 = 2 * 1024 * 1024;
        let full = || self.path.ancestors().find(|place| place.is_dir()).and_then(companion_platform::free_space).is_some_and(|free| free < ROOM);
        self.trouble || (self.changed.is_some() || self.saving) && full()
    }

    fn new(path: PathBuf, sort: Sort, fresh: bool) -> Self {
        Self {
            title: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            path,
            sort,
            opened: false,
            fresh,
            size: [1.0, 1.0],
            parts: Vec::new(),
            part: 0,
            cursor: None,
            selected: Vec::new(),
            object: None,
            cell: Default::default(),
            holds: None,
            now: Now::default(),
            page: (1, 1),
            said: String::new(),
            asked: false,
            older: None,
            columns: Vec::new(),
            rows: Vec::new(),
            line: Default::default(),
            words: String::new(),
            left: 0.0,
            top: 0.0,
            zoom: 1.0,
            follow: false,
            ready: 3,
            changed: None,
            saving: false,
            trouble: false,
            before: None,
            after: None,
            finding: String::new(),
            mistake: 0,
            typing: false,
            waiting: false,
        }
    }

    /// Something was done to it, so it has to be saved soon.
    pub fn touched(&mut self) {
        self.changed = Some(Instant::now());
    }
}

impl Desk {
    pub fn new(folder: PathBuf, possible: bool) -> Self {
        Self { folder, possible, running: None, faults: 0, work: None, name: String::new(), asking: false, shown: None, picture: None, show: None }
    }

    /// Whether the part of Companion that works on documents is here.
    pub fn is_possible(&self) -> bool {
        self.possible && (self.running.is_some() || part(Part::Office).is_some())
    }

    fn start(&mut self, ctx: &Context) -> bool {
        if self.running.is_some() {
            return true;
        }
        let Some(mut command) = self.is_possible().then(|| part(Part::Office)).flatten() else { return false };
        let memory = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|folder| folder.is_dir());
        let Ok(canvas) = tempfile::NamedTempFile::with_prefix_in("companion-work-", memory.unwrap_or_else(std::env::temp_dir)) else { return false };
        // What is in here may be from a document, so nobody else may look.
        let _ = std::fs::create_dir_all(&self.folder);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.folder, std::fs::Permissions::from_mode(0o700));
        }
        command.arg(canvas.path());
        let Ok(mut child) = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().inspect_err(log::because("starting the document engine")) else { return false };
        let (Some(commands), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return false };
        let (send, events) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(event) = serde_json::from_str(&line) {
                    let _ = send.send(event);
                    ctx.request_repaint();
                }
            }
            drop(send);
            ctx.request_repaint();
        });
        self.running = Some(Running { canvas, child, commands, events });
        self.shown = None;
        true
    }

    pub fn tell(&mut self, command: &Command) {
        if let Some(running) = &mut self.running {
            let line = serde_json::to_string(command).unwrap_or_default();
            let _ = writeln!(running.commands, "{line}").and_then(|()| running.commands.flush());
        }
    }

    /// Does something that leaves the document as it is.
    pub fn run(&mut self, act: Act) {
        self.tell(&Command::Do(act));
        if let Some(work) = &mut self.work {
            work.follow = true;
            work.typing = false;
        }
    }

    /// The same, when it changes the document.
    pub fn change(&mut self, act: Act) {
        self.run(act);
        if let Some(work) = &mut self.work {
            work.touched();
            work.ready = 3;
        }
    }

    /// Takes the rows of the picture that have changed, and only those.
    fn painted(&mut self, rows: std::ops::Range<u32>, [width, height]: [u32; 2], drawn: Drawn, whole: bool, ctx: &Context) {
        let line = u64::from(width) * 4;
        let mut pixels = vec![0; (u64::from(rows.end.saturating_sub(rows.start)) * line) as usize];
        let read = self.running.as_ref().is_some_and(|running| {
            let mut file = running.canvas.as_file();
            file.seek(SeekFrom::Start(u64::from(rows.start) * line)).and_then(|_| file.read_exact(&mut pixels)).is_ok()
        });
        if read {
            let near = egui::TextureOptions::LINEAR;
            let image = || egui::ColorImage::from_rgba_premultiplied([width as usize, rows.len()], &pixels);
            match &mut self.picture {
                Some((picture, at)) if !whole && picture.resolution() == [width as usize, height as usize] => {
                    if !pixels.is_empty() {
                        picture.set_partial([0, rows.start as usize], image(), near);
                    }
                    *at = drawn;
                }
                Some((picture, at)) if whole => {
                    picture.set(image(), near);
                    *at = drawn;
                }
                None if whole => self.picture = Some((ctx.load_texture("document", image(), near), drawn)),
                _ => {}
            }
        }
        self.tell(&Command::Taken);
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Desk {
    fn stop(&mut self) {
        if let Some(Running { mut child, commands, .. }) = self.running.take() {
            // It finishes what it was asked first, such as saving.
            drop(commands);
            for _ in 0..200 {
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

fn page_of(sort: Sort) -> Page {
    match sort {
        Sort::Words => Page::Documents,
        Sort::Sheet => Page::Spreadsheets,
        Sort::Slides => Page::Presentations,
    }
}

pub fn icon_of(sort: Sort) -> Icon {
    match sort {
        Sort::Words => Icon::Document,
        Sort::Sheet => Icon::Grid,
        Sort::Slides => Icon::Slides,
    }
}

/// How many earlier versions of documents are kept.
const KEPT: usize = 20;

impl App {
    /// Opens a document to be changed. Returns false when that can't be done here.
    pub fn work_on(&mut self, path: &Path, ctx: &Context) -> bool {
        let Some(sort) = Sort::of(path).filter(|_| self.desk.is_possible()) else { return false };
        // Through a link to the real file, which is the one to be saved.
        let Ok(path) = path.canonicalize() else { return false };
        if !self.go(page_of(sort), ctx) {
            return true;
        }
        if !self.desk.start(ctx) {
            return false;
        }
        self.desk.tell(&Command::Open(path.clone()));
        let work = Work::new(path.clone(), sort, false);
        self.note(Task::File(path), format!("working on “{}”", work.title));
        self.say(format!("I am opening “{}”.", work.title));
        self.desk.work = Some(work);
        self.desk.picture = None;
        true
    }

    pub fn ask_for_name(&mut self, sort: Sort, ctx: &Context) {
        if !self.go(page_of(sort), ctx) {
            return;
        }
        if self.desk.is_possible() {
            self.desk.name.clear();
            self.desk.asking = true;
            self.open_sheet(Sheet::NewWork(sort));
        } else {
            self.say("I can't find the part of Companion that does that. A helper can put it back by installing Companion again.");
        }
    }

    pub fn new_work(&mut self, sort: Sort, ctx: &Context) {
        let Some(folder) = self.folders.documents.as_ref().map(|folder| folder.join("Companion Documents")) else {
            return self.say("I could not find your Documents folder.");
        };
        self.close_sheets(ctx);
        if !self.desk.start(ctx) {
            return self.say("I could not start that. Please try again.");
        }
        let mut name = letters::clean(&self.desk.name);
        if name.is_empty() {
            let kind = match sort {
                Sort::Words => "My document",
                Sort::Sheet => "My spreadsheet",
                Sort::Slides => "My slides",
            };
            name = format!("{kind} {}", today().format("%-d %B %Y"));
        }
        self.desk.tell(&Command::New(sort));
        self.desk.work = Some(Work::new(letters::unused(&folder, &name, sort.ending()), sort, true));
        self.desk.picture = None;
        self.say(match sort {
            Sort::Words => "Here is a clean page. Just start typing. It saves by itself.",
            Sort::Sheet => "Here is a new spreadsheet. Press a box and type in it. It saves by itself.",
            Sort::Slides => "Here is your first slide. Just start typing its title. Press Tab for the next words. It saves by itself.",
        });
    }

    /// Saves now if there is anything to save.
    pub fn save_work(&mut self) {
        let kept = self.store.dir().join("documents-before");
        let Some(work) = &mut self.desk.work else { return };
        if work.changed.is_none() || !work.opened {
            return;
        }
        if !Sort::can_keep(&work.path) {
            // Of an older kind, so it is saved as a new one beside it.
            let folder = work.path.parent().unwrap_or(Path::new("")).to_owned();
            let new = letters::unused(&folder, &work.title, work.sort.ending());
            work.older = Some(std::mem::replace(&mut work.path, new));
            work.fresh = true;
        }
        if work.fresh {
            if let Some(folder) = work.path.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
        } else if work.before.is_none() {
            // Saving in somebody else's format can lose small things, so how it
            // was before is always kept first.
            match keep(&work.path, &kept) {
                Some(before) => work.before = Some(before),
                None => {
                    work.trouble = true;
                    work.changed = Some(Instant::now() + Duration::from_secs(20));
                    return;
                }
            }
        }
        (work.changed, work.saving) = (None, true);
        let path = work.path.clone();
        self.desk.tell(&Command::Save(path));
    }

    /// Saves, and puts the document away.
    pub fn close_work(&mut self) {
        self.save_work();
        self.desk.show = None;
        self.desk.picture = None;
        if self.desk.work.take().is_some() {
            // Whatever files it has made or changed are looked for again.
            self.scanned_at = None;
        }
    }

    /// Puts the document back as it was when it was opened.
    pub fn put_work_back(&mut self, ctx: &Context) {
        let Some(work) = &mut self.desk.work else { return };
        let (Some(before), path) = (work.before.clone(), work.path.clone()) else { return };
        (work.changed, work.trouble) = (None, false);
        // Whatever is being saved must be finished first, so this is opened from
        // the copy when the engine has stopped.
        self.desk.stop();
        let part = path.with_extension("putting-back");
        if std::fs::copy(before, &part).and_then(|_| std::fs::rename(&part, &path)).is_ok() && self.work_on(&path, ctx) {
            self.say("It is back to how it was when you opened it.");
        } else {
            let _ = std::fs::remove_file(part);
            self.say("I could not put it back. Nothing has been lost: please ask a helper.");
        }
    }

    /// Does something that needs the document as it is now.
    pub fn after_saving(&mut self, after: After) {
        let Some(work) = &mut self.desk.work else { return };
        if !work.path.exists() {
            work.touched();
        }
        work.after = Some(after);
        self.save_work();
        if after != After::Read {
            let path = self.scratch.join("document.pdf");
            self.desk.tell(&Command::SavePdf(path));
        }
    }

    pub fn work_work(&mut self, ctx: &Context) {
        if self.desk.work.as_ref().is_some_and(|work| work.changed.is_some_and(|at| at.elapsed() > Duration::from_millis(2000))) {
            self.save_work();
        }
        if let Some(work) = &self.desk.work
            && work.after == Some(After::Read)
            && !work.saving
            && work.changed.is_none()
        {
            let path = work.path.clone();
            if let Some(work) = &mut self.desk.work {
                work.after = None;
            }
            self.read_file(&path, ctx);
            self.wait_to_read = true;
        }
        loop {
            let Some(running) = &mut self.desk.running else { return };
            match running.events.try_recv() {
                Ok(event) => self.work_event(event, ctx),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    let _ = running.child.kill();
                    log::fault("the document engine closed by itself", &running.child.wait());
                    self.work_stopped(ctx);
                }
            }
        }
    }

    /// The engine has failed. What was saved a moment ago is opened again.
    fn work_stopped(&mut self, ctx: &Context) {
        self.desk.running = None;
        self.desk.picture = None;
        self.desk.shown = None;
        let Some(work) = self.desk.work.take() else { return };
        self.desk.faults += 1;
        if self.desk.faults < 3 && work.path.exists() && work.opened && self.work_on(&work.path, ctx) {
            if let Some(again) = &mut self.desk.work {
                again.before = work.before;
            }
            self.say("That stopped for a moment, so I have opened it again. Please check the last few words you typed.");
        } else {
            self.desk.faults = 0;
            self.say(format!("I could not keep “{}” open here.", work.title));
            if work.path.exists() {
                self.read_file(&work.path, ctx);
            }
        }
    }

    fn work_event(&mut self, event: Event, ctx: &Context) {
        let Some(work) = &mut self.desk.work else {
            match event {
                Event::Frame { .. } => self.desk.tell(&Command::Taken),
                Event::Saved { ok: false, path } => self.say(format!("I could not save “{}”. The disk may be full.", path.file_stem().unwrap_or_default().to_string_lossy())),
                Event::Saved { .. } => self.look_for_files(ctx),
                _ => {}
            }
            return;
        };
        // Until then, these are about the one that was open before.
        if !work.opened && !matches!(event, Event::Opened { .. } | Event::Failed(_) | Event::Frame { .. }) {
            return;
        }
        match event {
            Event::Ready | Event::Object(None) => work.object = None,
            Event::Opened { sort } => {
                (work.opened, work.sort) = (true, sort);
                let (old, kept) = (!work.fresh, Sort::can_keep(&work.path));
                self.desk.shown = None;
                if !kept {
                    self.say("This is an older kind of document. If you change it, I will save it as a new one beside it, and leave the old one as it is. A few things in it, such as charts, may not be shown.");
                } else if old {
                    self.show("");
                }
            }
            Event::Failed(why) => {
                self.desk.work = None;
                self.say(why);
            }
            Event::Frame { top, bottom, width, height, left, up, scale, whole } => {
                self.desk.painted(top..bottom, [width, height], Drawn { left: left as f64, top: up as f64, scale }, whole, ctx);
            }
            Event::Shape { width, height, parts, part } => {
                if work.part != part {
                    (work.left, work.top) = (0.0, 0.0);
                    work.selected.clear();
                }
                work.size = [width as f64, height as f64];
                (work.parts, work.part) = (parts, part);
            }
            Event::Cursor(place) => work.cursor = place,
            Event::Selected(places) => work.selected = places,
            Event::Cell { place, name, holds } => {
                work.holds = None;
                // While a box is being typed in, it has no outline of its own.
                let place = place.or(work.cell.0);
                work.cell = (place, name, holds);
            }
            Event::Object(place) => work.object = place,
            Event::Now(now) => work.now = now,
            Event::Page(page, count) => work.page = (page, count),
            Event::Say(words) => {
                let asked = std::mem::take(&mut work.asked);
                work.said.clone_from(&words);
                self.tell_blind(words, asked);
            }
            Event::Line { text, at } => (work.line, work.waiting) = ((text, at), false),
            Event::Words(words) => work.words = words,
            Event::Heads { columns, rows } => (work.columns, work.rows) = (columns, rows),
            Event::Copied(text) => {
                if !text.is_empty() {
                    ctx.copy_text(text);
                }
            }
            Event::Link(address) => {
                if address.starts_with("http://") || address.starts_with("https://") {
                    self.visit(&address, ctx);
                }
            }
            Event::NotFound => self.say("I could not find that in here."),
            Event::NoPicture => self.say("I could not put that picture in."),
            Event::Saved { ok, .. } => {
                work.saving = false;
                let had_trouble = std::mem::replace(&mut work.trouble, !ok);
                if ok {
                    let older = work.older.take();
                    let written = work.path.exists();
                    // Nothing was different, so there was nothing to save.
                    work.fresh = false;
                    let new = older.is_some() && written;
                    if let Some(older) = older.filter(|_| !written) {
                        work.path = older;
                    }
                    self.told_unsaved = false;
                    if new {
                        self.show("This is saved as a new document. The older one is still there, just as it was.");
                    }
                    if had_trouble {
                        self.say("There is room again, and this is saved now.");
                    }
                } else {
                    work.changed = Some(Instant::now() + Duration::from_secs(20));
                    self.say("I could not save this. The disk may be full. Please leave it open, and I will keep trying.");
                }
            }
            Event::PdfSaved { path, ok } => {
                let after = work.after.take();
                let (title, sort) = (work.title.clone(), work.sort);
                match after {
                    _ if !ok => self.say("I could not get the pages ready."),
                    Some(After::Print) => self.print(icon_of(sort), "Documents", &title, companion_paper::Source::Pdf(path), ctx),
                    Some(After::Show) => self.start_show(path, ctx),
                    _ => {}
                }
            }
        }
    }

    /// A smaller copy is made first, so that one photograph does not make a
    /// letter too large to send.
    pub fn picture_in_work(&mut self, from: &Path, ctx: &Context) {
        let picture = crate::pages::photos::read_whole(from, 1600);
        let to = self.scratch.join("picture.png");
        if picture.is_some_and(|picture| picture.save(&to).is_ok()) {
            self.desk.tell(&Command::Picture(to));
            if let Some(work) = &mut self.desk.work {
                work.touched();
                work.ready = 3;
            }
            self.close_sheets(ctx);
        } else {
            self.say("I can't use that picture.");
        }
    }
}

/// Makes a PDF of a letter, a spreadsheet or slides inside `folder`, to be read.
pub fn pages(path: &Path, folder: &Path) -> Option<PathBuf> {
    let to = folder.join(path.file_stem()?).with_extension("pdf");
    let mut child = part(Part::Office)?.arg("pages").arg(path).arg(&to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(ended)) => return ended.success().then_some(to),
            Ok(None) if start.elapsed() < Duration::from_secs(90) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Copies the document as it is, and lets go of the oldest copies.
fn keep(path: &Path, folder: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(folder).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    let copy = folder.join(format!("{} {}", chrono::Local::now().format("%Y-%m-%d %H%M%S"), path.file_name()?.to_string_lossy()));
    std::fs::copy(path, &copy).ok()?;
    let mut all: Vec<_> = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path()).collect();
    all.sort();
    for old in all.iter().rev().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
    Some(copy)
}
