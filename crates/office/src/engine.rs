//! One document at a time. All of LibreOffice is used from one thread, and
//! everything it wants to say is put in the same queue as what the screen asks.

use crate::kit::{Document, Office, address};
use companion_core::{
    browse::{Key, Mouse},
    office::{Command, Event, Place, Sort, installed},
};
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    fs::File,
    io::{BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

enum Told {
    Command(Command),
    /// From the engine: which kind, and its words.
    Engine(i32, String),
    Gone,
}

static QUEUE: OnceLock<Sender<Told>> = OnceLock::new();

/// Called on LibreOffice's own thread, so it only passes the words on.
unsafe extern "C" fn called(kind: c_int, words: *const c_char, _: *mut c_void) {
    let words = if words.is_null() { String::new() } else { unsafe { CStr::from_ptr(words) }.to_string_lossy().into_owned() };
    if let Some(queue) = QUEUE.get() {
        let _ = queue.send(Told::Engine(kind, words));
    }
}

fn tell(event: &Event) {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(event).unwrap_or_default();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// Settings that matter for safety and calm: nothing in a document runs, nothing
/// is fetched from the internet, and no window of LibreOffice asks anything.
const SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>3</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="DisableMacrosExecution" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="DisableActiveContent" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="BlockUntrustedRefererLinks" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="FirstRun" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="CrashReport" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Save/Document"><prop oor:name="WarnAlienFormat" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Writer/Content/Update"><prop oor:name="Link" oor:op="fuse"><value>2</value></prop></item>
<item oor:path="/org.openoffice.Office.Calc/Content/Update"><prop oor:name="Link" oor:op="fuse"><value>2</value></prop></item>
<item oor:path="/org.openoffice.Office.Linguistic/SpellChecking"><prop oor:name="IsSpellAuto" oor:op="fuse"><value>true</value></prop></item>
</oor:items>
"#;

struct Engine {
    office: Office,
    profile: PathBuf,
    /// When a key was last passed on. LibreOffice deals with keys a moment
    /// later, but with everything else at once.
    typed: Option<Instant>,
    open: Option<(Document, Sort)>,
    canvas: File,
    /// Width, height, left, top and scale of what is on the screen.
    view: Option<(u32, u32, i64, i64, f64)>,
    /// What the shared file holds now, and what it was drawn for.
    drawn: (Vec<u8>, (u32, u32)),
    waiting: bool,
    /// Something has changed since the last picture.
    stale: Option<Instant>,
    /// The size, the sheets or the slides may be different.
    reshaped: bool,
    shape: Option<Event>,
    /// Something was really changed, so there is something to save.
    modified: bool,
    cell: (Option<Place>, String, String),
    /// The paragraph being typed in.
    line: String,
    heads: String,
}

/// The arguments are the folder for settings and the file for pictures.
pub fn run(arguments: Vec<PathBuf>) {
    let mut arguments = arguments.into_iter();
    let (Some(profile), Some(canvas)) = (arguments.next(), arguments.next()) else { return };
    let Some(program) = installed() else { return tell(&Event::Failed(String::new())) };
    let Ok(canvas) = File::options().write(true).open(canvas) else { return };
    let user = profile.join("user");
    let _ = std::fs::create_dir_all(&user);
    let _ = std::fs::write(user.join("registrymodifications.xcu"), SETTINGS);
    let (send, queue) = channel();
    let _ = QUEUE.set(send.clone());
    let Some(office) = Office::start(&program, &profile) else { return tell(&Event::Failed(String::new())) };
    tell(&Event::Ready);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(command) = serde_json::from_str(&line) {
                let _ = send.send(Told::Command(command));
            }
        }
        let _ = send.send(Told::Gone);
    });
    let engine = Engine { office, profile, typed: None, open: None, canvas, view: None, drawn: Default::default(), waiting: false, stale: None, reshaped: false, shape: None, modified: false, cell: Default::default(), line: String::new(), heads: String::new() };
    engine.work(&queue);
    // LibreOffice can take long to close, and everything has been saved.
    std::io::stdout().flush().ok();
    leave()
}

#[cfg(unix)]
fn leave() -> ! {
    // SAFETY: nothing is left to be put away.
    unsafe { libc::_exit(0) }
}

#[cfg(windows)]
fn leave() {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    // SAFETY: nothing is left to be put away.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
}

#[cfg(unix)]
fn write_at(file: &File, bytes: &[u8], place: u64) -> bool {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, place).is_ok()
}

#[cfg(windows)]
fn write_at(file: &File, mut bytes: &[u8], mut place: u64) -> bool {
    while !bytes.is_empty() {
        match std::os::windows::fs::FileExt::seek_write(file, bytes, place) {
            Ok(count) if count > 0 => {
                bytes = &bytes[count..];
                place += count as u64;
            }
            _ => return false,
        }
    }
    true
}

/// "1, 2, 3, 4; 5, 6, 7, 8" as places.
fn places(words: &str) -> Vec<Place> {
    let one = |part: &str| {
        let numbers: Vec<i64> = part.split(',').map_while(|number| number.trim().parse().ok()).collect();
        numbers.first_chunk().copied()
    };
    words.split(';').filter_map(one).collect()
}

/// "531:0 1280:16383" is one of 531 and then all the rest of 1280.
fn runs(words: &str) -> Vec<(i64, i64)> {
    words.split_whitespace().filter_map(|run| run.split_once(':')).filter_map(|(size, last)| Some((size.parse().ok()?, last.parse().ok()?))).collect()
}

/// The number LibreOffice has for a key, and the letter it writes.
fn key_code(key: &Key) -> (i32, i32) {
    let held = i32::from(key.shift) * 0x1000 + i32::from(key.ctrl) * 0x2000 + i32::from(key.alt) * 0x4000;
    let (letter, code) = match key.name.as_str() {
        "Down" => (0, 1024),
        "Up" => (0, 1025),
        "Left" => (0, 1026),
        "Right" => (0, 1027),
        "Home" => (0, 1028),
        "End" => (0, 1029),
        "Page_Up" | "Prior" => (0, 1030),
        "Page_Down" | "Next" => (0, 1031),
        "Return" => (13, 1280),
        "Escape" => (27, 1281),
        "Tab" => (9, 1282),
        "BackSpace" => (8, 1283),
        "space" => (32, 1284),
        "Insert" => (0, 1285),
        "Delete" => (0, 1286),
        "F2" => (0, 769),
        name => match name.as_bytes() {
            [letter] if letter.is_ascii_alphabetic() => (0, 512 + i32::from(letter.to_ascii_lowercase() - b'a')),
            [digit] if digit.is_ascii_digit() => (0, 256 + i32::from(digit - b'0')),
            _ => return (0, 0),
        },
    };
    (letter, code + held)
}

impl Engine {
    fn work(mut self, queue: &Receiver<Told>) {
        loop {
            // A short wait, so that many small changes are drawn once.
            let wait = if self.waiting || self.view.is_none() { None } else { self.stale };
            let told = match wait {
                None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(since) => queue.recv_timeout(Duration::from_millis(12).saturating_sub(since.elapsed())),
            };
            match told {
                Ok(Told::Command(command)) => self.command(command),
                Ok(Told::Engine(kind, words)) => self.engine(kind, &words),
                Ok(Told::Gone) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => self.draw(),
            }
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Open(path) => {
                let Some(address) = address(&path) else { return };
                self.start(&address);
            }
            Command::New(sort) => {
                // Our own start has larger letters than LibreOffice's.
                let (name, page) = match sort {
                    Sort::Words => ("new.fodt", include_str!("new.fodt")),
                    Sort::Sheet => ("new.fods", include_str!("new.fods")),
                    Sort::Slides => return self.start("private:factory/simpress"),
                };
                let path = self.profile.join(name);
                let address = std::fs::write(&path, page).ok().and_then(|()| address(&path)).unwrap_or_default();
                self.start(&address);
            }
            Command::Taken => self.waiting = false,
            Command::Show { width, height, left, top, scale } => {
                let view = (width.clamp(1, 8000), height.clamp(1, 8000), left, top, scale.clamp(1.0, 200.0));
                if self.view != Some(view) {
                    self.view = Some(view);
                    self.stale = Some(Instant::now() - Duration::from_secs(1));
                    if let Some((document, _)) = &self.open {
                        document.zoom(256, (256.0 * view.4) as i32);
                        document.visible([left as i32, top as i32, (f64::from(width) * scale) as i32, (f64::from(height) * scale) as i32]);
                    }
                }
            }
            command => self.in_document(command),
        }
    }

    fn start(&mut self, address: &str) {
        self.open = None;
        (self.modified, self.shape, self.cell) = (false, None, Default::default());
        self.drawn = Default::default();
        self.heads.clear();
        match self.office.open(address) {
            Ok(document) => {
                let sort = match document.kind() {
                    0 => Sort::Words,
                    1 => Sort::Sheet,
                    2 => Sort::Slides,
                    _ => return tell(&Event::Failed("I can't change this kind of document here.".into())),
                };
                document.prepare(called, r#"{".uno:HideWhitespace":{"type":"boolean","value":"false"},".uno:SpellOnline":{"type":"boolean","value":"true"},".uno:Author":{"type":"string","value":""}}"#);
                if let Some((_, _, _, _, scale)) = self.view {
                    document.zoom(256, (256.0 * scale) as i32);
                }
                document.say_words();
                self.open = Some((document, sort));
                tell(&Event::Opened { sort });
                self.reshaped = true;
                self.stale = Some(Instant::now());
                self.tell_shape();
            }
            Err(why) => {
                let locked = why.to_lowercase().contains("password") || why.contains("encrypt");
                tell(&Event::Failed(if locked { "This document needs a password, and I can't open that kind here." } else { "I could not open this document. It may be damaged." }.into()));
            }
        }
    }

    fn in_document(&mut self, command: Command) {
        let Some((document, sort)) = &self.open else { return };
        match command {
            Command::Key(_) | Command::Type(_) => self.typed = Some(Instant::now()),
            Command::Copy => {}
            _ => {
                if let Some(typed) = self.typed.take() {
                    std::thread::sleep(Duration::from_millis(60).saturating_sub(typed.elapsed()));
                }
            }
        }
        match command {
            Command::Mouse { x, y, what, count, shift } => {
                let held = if shift { 0x1000 } else { 0 };
                let (x, y) = (x as i32, y as i32);
                match what {
                    Mouse::Press => document.mouse(0, x, y, count, 1, held),
                    Mouse::Release => document.mouse(1, x, y, count, 1, held),
                    Mouse::Move => document.mouse(2, x, y, 1, count, held),
                    _ => {}
                }
            }
            Command::Key(key) => {
                let (letter, code) = key_code(&key);
                if code != 0 {
                    document.key(key.down, letter, code);
                }
            }
            Command::Type(words) => {
                for letter in words.chars().filter(|letter| !letter.is_control()) {
                    document.key(true, letter as i32, 0);
                    document.key(false, letter as i32, 0);
                }
            }
            Command::Paste(words) => {
                document.paste("text/plain;charset=utf-8", words.as_bytes());
            }
            Command::Picture(path) => {
                let kind = if path.extension().is_some_and(|ending| ending == "png") { "image/png" } else { "image/jpeg" };
                if !std::fs::read(path).is_ok_and(|bytes| document.paste(kind, &bytes)) {
                    tell(&Event::NoPicture);
                }
            }
            Command::Copy => tell(&Event::Copied(document.selected())),
            Command::Do(name, with) => document.command(&name, &with),
            Command::Part(part) => {
                document.set_part(part);
                self.reshaped = true;
                self.stale = Some(Instant::now());
            }
            Command::MovePart(to) => {
                document.move_part(document.part(), to);
                self.reshaped = true;
                self.stale = Some(Instant::now());
            }
            Command::Find(words) => {
                let words = serde_json::to_string(&words).unwrap_or_default();
                document.command(
                    ".uno:ExecuteSearch",
                    &format!(r#"{{"SearchItem.SearchString":{{"type":"string","value":{words}}},"SearchItem.Backward":{{"type":"boolean","value":"false"}},"SearchItem.Command":{{"type":"long","value":"0"}}}}"#),
                );
            }
            Command::Save(path) => {
                let ok = !self.modified && path.exists() || save(document, &path);
                tell(&Event::Saved { path, ok });
                if ok && *sort != Sort::Slides {
                    tell(&Event::Words(self.words()));
                }
            }
            Command::SavePdf(path) => {
                let ok = document.save(&path, "pdf");
                tell(&Event::PdfSaved { path, ok });
            }
            _ => {}
        }
        // Moving about in slides and sheets can change which one is shown.
        if *sort != Sort::Words {
            self.reshaped = true;
        }
    }

    /// The start of what the document says, for reading by the assistant when
    /// the user allows it.
    fn words(&self) -> String {
        let Some((document, sort)) = &self.open else { return String::new() };
        let kind = if *sort == Sort::Sheet { "csv" } else { "txt" };
        let path = self.profile.join("words");
        document.save(&path, kind);
        let words = std::fs::read(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        String::from_utf8_lossy(&words).trim_start_matches('\u{feff}').chars().take(12_000).collect()
    }

    fn engine(&mut self, kind: i32, words: &str) {
        match kind {
            0 => {
                self.stale.get_or_insert_with(Instant::now);
            }
            1 => tell(&Event::Cursor(places(words).first().copied())),
            2 => tell(&Event::Selected(places(words))),
            5 if words == "false" => tell(&Event::Cursor(None)),
            6 => tell(&Event::Object(places(words).first().copied())),
            7 => tell(&Event::Link(words.to_owned())),
            8 => {
                let Some((name, value)) = words.strip_prefix(".uno:").and_then(|words| words.split_once('=')) else { return };
                if name == "ModifiedStatus" {
                    self.modified |= value == "true";
                }
                const WANTED: [&str; 17] = [
                    "Bold", "Italic", "Underline", "LeftPara", "CenterPara", "RightPara", "JustifyPara", "DefaultBullet", "DefaultNumbering", "FontHeight", "CharFontName", "StyleApply", "Undo", "Redo",
                    "ModifiedStatus", "AlignLeft", "AlignHorizontalCenter",
                ];
                if WANTED.contains(&name) {
                    tell(&Event::Now { name: name.into(), value: value.into() });
                }
            }
            12 => tell(&Event::NotFound),
            13 | 14 | 50 => {
                self.reshaped = true;
                self.stale.get_or_insert_with(Instant::now);
            }
            17 | 19 | 34 => {
                match kind {
                    17 => self.cell.0 = places(words).first().copied(),
                    19 => self.cell.2 = words.to_owned(),
                    _ => self.cell.1 = words.to_owned(),
                }
                let (place, name, holds) = self.cell.clone();
                tell(&Event::Cell { place, name, holds });
            }
            36 => {
                let window: serde_json::Value = serde_json::from_str(words).unwrap_or_default();
                let id = window["id"].as_str().and_then(|id| id.parse().ok()).or(window["id"].as_u64().map(|id| id as u32));
                if let (Some((document, _)), Some(id), Some("created"), Some("dialog")) = (&self.open, id, window["action"].as_str(), window["type"].as_str()) {
                    document.close_window(id);
                }
            }
            62 | 63 => {
                let line: serde_json::Value = serde_json::from_str(words).unwrap_or_default();
                if let Some(words) = line["content"].as_str() {
                    words.clone_into(&mut self.line);
                }
                let at = line["position"].as_str().and_then(|at| at.parse().ok()).unwrap_or(0);
                tell(&Event::Line { text: self.line.clone(), at });
            }
            _ => {}
        }
    }

    fn tell_shape(&mut self) {
        let Some((document, sort)) = self.open.as_ref().filter(|_| std::mem::take(&mut self.reshaped)) else { return };
        let (width, height) = document.size();
        let (parts, part) = if *sort == Sort::Words { (Vec::new(), 0) } else { (document.parts(), document.part()) };
        let pages = if *sort == Sort::Words { places(&document.pages()) } else { Vec::new() };
        if *sort == Sort::Sheet {
            let heads = document.values(".uno:SheetGeometryData?columns=true&rows=true&sizes=true&hidden=false&filtered=false&groups=false");
            if heads != self.heads {
                let known: serde_json::Value = serde_json::from_str(&heads).unwrap_or_default();
                let sizes = |of: &str| runs(known[of]["sizes"].as_str().unwrap_or_default());
                tell(&Event::Heads { columns: sizes("columns"), rows: sizes("rows") });
                self.heads = heads;
            }
        }
        let shape = Event::Shape { width, height, parts, part, pages };
        if self.shape.as_ref() != Some(&shape) {
            tell(&shape);
            self.shape = Some(shape);
        }
    }

    fn draw(&mut self) {
        self.stale = None;
        self.tell_shape();
        let (Some((document, _)), Some((width, height, left, up, scale))) = (&self.open, self.view) else { return };
        let line = width as usize * 4;
        let mut picture = vec![255; line * height as usize];
        let area = [left as i32, up as i32, (f64::from(width) * scale).round() as i32, (f64::from(height) * scale).round() as i32];
        document.paint(&mut picture, [width as i32, height as i32], area);
        let blue_first = document.is_blue_first();
        for pixel in picture.as_chunks_mut::<4>().0.iter_mut().filter(|_| blue_first) {
            pixel.swap(0, 2);
        }
        let whole = self.drawn.1 != (width, height);
        let (top, bottom) = if whole {
            (0, height as usize)
        } else {
            let old = &self.drawn.0;
            let differs = |y: &usize| picture[y * line..(y + 1) * line] != old[y * line..(y + 1) * line];
            // Even when nothing is different, the screen has to know where this is.
            let top = (0..height as usize).find(differs).unwrap_or(0);
            (top, (top..height as usize).rfind(differs).map_or(top, |last| last + 1))
        };
        if write_at(&self.canvas, &picture[top * line..bottom * line], (top * line) as u64) {
            self.drawn = (picture, (width, height));
            self.waiting = true;
            tell(&Event::Frame { top: top as u32, bottom: bottom as u32, width, height, left, up, scale, whole });
        }
    }
}

/// Written beside the real one first, so that a fault or a full disk never
/// leaves half a document.
fn save(document: &Document, path: &Path) -> bool {
    let (Some(folder), Some(ending)) = (path.parent(), path.extension().and_then(|ending| ending.to_str())) else { return false };
    let ending = ending.to_ascii_lowercase();
    let part = folder.join(format!(".companion-saving-{}.{ending}", std::process::id()));
    // A lock left behind by a full disk would stop every later try.
    let lock = folder.join(format!(".~lock..companion-saving-{}.{ending}#", std::process::id()));
    let _ = std::fs::remove_file(&lock);
    let ok = document.save(&part, &ending) && part.metadata().is_ok_and(|about| about.len() > 0);
    if ok && let Ok(before) = path.metadata() {
        let _ = std::fs::set_permissions(&part, before.permissions());
    }
    if ok && std::fs::rename(&part, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(part);
    let _ = std::fs::remove_file(lock);
    false
}
