//! Tries letters, spreadsheets and slides on a real computer, without the rest of
//! Companion: starts the document part, types in a new one of each, saves it,
//! opens it again, makes a PDF, and keeps pictures of what is drawn.
//!
//!     check-office.exe <an empty folder> [the program with the document part]

use companion_core::{
    browse::{Key, Mouse},
    office::{Command, Event, Sort},
};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command as Program, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

const WIDTH: u32 = 1000;
const HEIGHT: u32 = 720;

struct Desk {
    child: Child,
    to: ChildStdin,
    events: Receiver<Event>,
    canvas: PathBuf,
    seen: Vec<Event>,
    picture: Vec<u8>,
    good: usize,
    bad: usize,
}

impl Desk {
    fn tell(&mut self, command: Command) {
        writeln!(self.to, "{}", serde_json::to_string(&command).unwrap()).unwrap();
    }

    fn work(&mut self) {
        while let Ok(event) = self.events.recv_timeout(Duration::from_millis(20)) {
            if let Event::Frame { top, bottom, width, height, whole, .. } = event {
                let line = width as usize * 4;
                if whole {
                    self.picture = vec![0; line * height as usize];
                }
                let mut file = File::open(&self.canvas).unwrap();
                file.seek(SeekFrom::Start(u64::from(top) * line as u64)).unwrap();
                file.read_exact(&mut self.picture[top as usize * line..bottom as usize * line]).unwrap();
                self.tell(Command::Taken);
            } else {
                self.seen.push(event);
            }
        }
    }

    fn until(&mut self, what: &str, seconds: u64, done: impl Fn(&Event) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            self.work();
            if self.seen.iter().any(&done) {
                println!("ok    {what} ({} ms)", start.elapsed().as_millis());
                self.good += 1;
                return true;
            }
        }
        println!("FAULT {what}\n      {:?}", self.seen.iter().rev().take(5).collect::<Vec<_>>());
        self.bad += 1;
        false
    }

    fn check(&mut self, what: &str, is: bool) {
        println!("{} {what}", if is { "ok   " } else { "FAULT" });
        *if is { &mut self.good } else { &mut self.bad } += 1;
    }

    fn wait(&mut self, millis: u64) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(millis) {
            self.work();
        }
    }

    fn key(&mut self, name: &str) {
        for down in [true, false] {
            self.tell(Command::Key(Key { name: name.into(), down, ctrl: false, shift: false, alt: false }));
        }
    }

    fn press(&mut self, x: i64, y: i64, count: i32) {
        for what in [Mouse::Press, Mouse::Release] {
            self.tell(Command::Mouse { x, y, what, count, shift: false });
        }
    }

    /// A picture that anything can open, without needing anything to make it.
    fn keep(&self, path: &Path) {
        let mut out = format!("P6 {WIDTH} {HEIGHT} 255\n").into_bytes();
        out.extend(self.picture.as_chunks::<4>().0.iter().flat_map(|[red, green, blue, _]| [*red, *green, *blue]));
        std::fs::write(path, out).unwrap();
    }

    fn dark(&self) -> usize {
        self.picture.as_chunks::<4>().0.iter().filter(|dot| dot[0] < 100 && dot[1] < 100 && dot[2] < 100).count()
    }

    fn shape(&self) -> (i64, i64) {
        self.seen.iter().rev().find_map(|event| if let Event::Shape { width, height, .. } = event { Some((*width, *height)) } else { None }).unwrap_or((12_240, 15_840))
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let folder = std::path::absolute(args.next().expect("a folder")).unwrap();
    let program = args.next().unwrap_or_else(|| std::env::current_exe().unwrap().ancestors().map(|folder| folder.join(format!("companion-office{}", std::env::consts::EXE_SUFFIX))).find(|path| path.is_file()).expect("companion-office beside this"));
    std::fs::create_dir_all(&folder).unwrap();
    let canvas = folder.join("canvas");
    File::create(&canvas).unwrap();
    // CompanionDesktop.exe holds every part, and is told which one to be.
    let whole = program.file_stem().is_some_and(|name| name == "CompanionDesktop");
    let mut child = Program::new(&program).args(if whole { &["--part", "office"][..] } else { &[] }).arg(folder.join("profile")).arg(&canvas).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (to, from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let (send, events) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(event) => drop(send.send(event)),
                Err(_) => println!("      not understood: {line}"),
            }
        }
    });
    let mut desk = Desk { child, to, events, canvas, seen: Vec::new(), picture: Vec::new(), good: 0, bad: 0 };
    if !desk.until("the document part starts", 90, |event| *event == Event::Ready) {
        let _ = desk.child.kill();
        return;
    }
    for (sort, name) in [(Sort::Words, "letter"), (Sort::Sheet, "budget"), (Sort::Slides, "talk")] {
        desk.seen.clear();
        desk.tell(Command::New(sort));
        if !desk.until(&format!("a new {name}"), 60, |event| matches!(event, Event::Opened { sort: now } if *now == sort)) {
            continue;
        }
        desk.until("says how large it is", 10, |event| matches!(event, Event::Shape { .. }));
        let (width, height) = desk.shape();
        let scale = if sort == Sort::Sheet { 15.0 } else { (width as f64 / f64::from(WIDTH)).max(1.0) };
        desk.tell(Command::Show { width: WIDTH, height: HEIGHT, left: 0, top: 0, scale });
        desk.wait(1500);
        match sort {
            Sort::Words => {
                desk.tell(Command::Type("Dear Margaret, thank you for the roses. The bill is £42.10.".into()));
                desk.key("Return");
                desk.tell(Command::Do(".uno:Bold".into(), String::new()));
                desk.tell(Command::Type("With love from Señora Hill".into()));
                desk.until("notices bold", 10, |event| matches!(event, Event::Now { name, value } if name.contains("Bold") && value == "true"));
            }
            Sort::Sheet => {
                for word in ["Milk", "12", "30", "=A2+A3"] {
                    desk.tell(Command::Type(word.into()));
                    desk.key("Return");
                }
                desk.wait(500);
                desk.key("Up");
                desk.until("adds up", 10, |event| matches!(event, Event::Cell { name, holds, .. } if name == "A4" && holds.contains("A2+A3")));
            }
            Sort::Slides => {
                desk.press(width / 2, height / 5, 2);
                desk.wait(500);
                desk.tell(Command::Type("Our garden".into()));
                desk.wait(500);
                desk.key("Escape");
            }
        }
        desk.wait(1500);
        let dark = desk.dark();
        desk.check(&format!("draws the {name} ({dark} dark dots)"), dark > 300);
        desk.keep(&folder.join(format!("{name}.ppm")));
        let saved = folder.join(format!("{name}.{}", sort.ending()));
        desk.tell(Command::Save(saved.clone()));
        desk.until("saves it", 30, |event| matches!(event, Event::Saved { ok: true, .. }));
        let paper = folder.join(format!("{name}.pdf"));
        desk.tell(Command::SavePdf(paper.clone()));
        desk.until("makes a PDF", 30, |event| matches!(event, Event::PdfSaved { ok: true, .. }));
        let size = |path: &Path| std::fs::metadata(path).map_or(0, |about| about.len());
        desk.check(&format!("both are there ({} and {} bytes)", size(&saved), size(&paper)), size(&saved) > 2000 && size(&paper) > 2000);
        desk.seen.clear();
        desk.tell(Command::Open(saved));
        if desk.until("opens it again", 30, |event| matches!(event, Event::Opened { .. })) {
            desk.tell(Command::Show { width: WIDTH, height: HEIGHT, left: 0, top: 0, scale });
            desk.wait(1500);
            let now = desk.dark();
            desk.check(&format!("and it looks the same ({now} dark dots)"), now.abs_diff(dark) < dark / 5 + 200);
            desk.keep(&folder.join(format!("{name}-again.ppm")));
        }
    }
    let Desk { mut child, to, good, bad, .. } = desk;
    drop(to);
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let ended = child.try_wait().unwrap().is_some();
    println!("{} ends when the screen closes ({} ms)", if ended { "ok   " } else { "FAULT" }, start.elapsed().as_millis());
    let _ = child.kill();
    println!("\n{good} worked, {} did not", bad + usize::from(!ended));
}
