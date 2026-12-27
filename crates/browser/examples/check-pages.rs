//! Tries the pages on a real computer, without the rest of Companion: starts
//! them, serves a few small websites of its own, and says what worked.
//!
//!     check-pages.exe <folder for pictures> [an address on the internet...]
//!     check-pages.exe <folder for pictures> --parts     (only websites inside a page)

use companion_core::{browse::*, details::Ask};
use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Child, ChildStdin, Command as Program, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

const PAGE: &str = r##"<!doctype html><html lang=en><meta charset=utf-8><title>The garden</title>
<meta http-equiv=Content-Security-Policy content="style-src 'nonce-a'"><style nonce=a>body{margin:0;font:20px sans-serif;background:#fff;height:4000px} .at{position:absolute;left:20px}</style>
<h1 class=at style="top:0">Good morning</h1><p class=at id=words style="top:60px">Roses are <a href="/next">over here</a>.</p>
<a class=at id=link href="/next">Next page</a><a class=at id=tab href="/next" target=_blank>New tab</a>
<input class=at id=box name=q type=search aria-label="Look for"><select class=at id=list><optgroup label=Fruit><option>Apple<option>Pear</optgroup><option>Leek</select>
<button class=at id=ask>Ask</button><input class=at id=file type=file><a class=at id=get href="/letter.pdf" download="letter.pdf">Get</a><a class=at id=bad href="/run.exe">Program</a>
<div class=at id=out>nothing</div>
<script nonce=a>const y={link:110,tab:150,box:190,list:240,ask:290,file:340,get:390,bad:430,out:480};for(const k in y)document.getElementById(k).style.top=y[k]+'px';
const out=t=>{document.getElementById('out').textContent=t;fetch('/said?'+encodeURIComponent(t))};
box.oninput=()=>out('box '+box.value);box.onkeydown=e=>{if(e.key==='Enter')out('enter '+box.value+' '+e.isTrusted)};list.onchange=()=>out('list '+list.value);
ask.onclick=()=>out('asked '+confirm('Shall we?'));file.onchange=()=>out('file '+file.files[0].name);
addEventListener('scroll',()=>out('down '+Math.round(scrollY)));
fetch('/said?'+encodeURIComponent('secret '+[typeof companionTell,typeof companionFill,typeof window.companionTab,navigator.webdriver].join()));</script></html>"##;
const FORM: &str = r#"<!doctype html><title>Join us</title><form style="font-size:20px"><label>First name<input name=first autocomplete=given-name></label><br><label>Surname<input name=last autocomplete=family-name></label><br><label>Email<input type=email name=email></label><br>
<label>Postcode<input name=postcode autocomplete=postal-code></label><br><label>Password<input type=password autocomplete=new-password name=new></label><br><button>Join</button></form>
<script>addEventListener('input',()=>fetch('/said?'+encodeURIComponent('form '+[...document.querySelectorAll('input')].map(b=>b.value).join('|'))))</script>"#;
/// Things that an engine likes to show in windows of its own, and something that never stands still.
const EXTRAS: &str = r#"<!doctype html><title>Extras</title><style>body{margin:0;font:20px sans-serif;height:9000px;background:linear-gradient(#fff,#8ac)}.at{position:absolute;left:20px}</style>
<p class=at style="top:20px" title="A tooltip that explains this">Rest the mouse here</p><input class=at style="top:90px" type=date><input class=at style="top:140px" list=ideas><datalist id=ideas><option>Tulips<option>Daisies</datalist>
<input class=at style="top:190px" type=color><video class=at style="top:240px" controls width=300 height=100></video><button class=at style="top:400px" onclick="document.documentElement.requestFullscreen()">Large</button>"#;
const NEXT: &str = "<!doctype html><title>Next</title><h1>The next page</h1><p>Here we are.</p>";

fn serve(said: std::sync::mpsc::Sender<String>) -> u16 {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in door.incoming().flatten() {
            let said = said.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut head = Vec::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                while reader.read_until(b'\n', &mut head).is_ok_and(|n| n > 2) {}
                let head = String::from_utf8_lossy(&head).into_owned();
                let path = head.split(' ').nth(1).unwrap_or("/").to_owned();
                let other = format!("<!doctype html><title>Checks</title><h1>Checks</h1><iframe src='http://127.0.0.1:{port}/inside' width=600 height=300></iframe>");
                let inside = "<!doctype html><p>A part from another website</p><div id=cookie-box role=dialog style='position:fixed'>We use cookies on this website to make it better. <button onclick=\"fetch('/said?frame-no')\">Reject all</button> <button onclick=\"fetch('/said?frame-yes')\">Accept all</button></div><script>document.cookie='a=1; SameSite=None; Secure';fetch('/kept').then(()=>fetch('/said?'+encodeURIComponent('words '+document.cookie)));</script>";
                if let Some(text) = path.strip_prefix("/said?") {
                    let _ = said.send(text.replace("%20", " ").replace("%7C", "|").replace("%2C", ",").replace("%40", "@"));
                }
                if path == "/kept" {
                    let _ = said.send(format!("kept {}", head.lines().find(|line| line.to_lowercase().starts_with("cookie:")).unwrap_or("nothing")));
                }
                let (kind, body, more) = match path.as_str() {
                    "/" => ("text/html", PAGE.to_owned(), ""),
                    "/form" => ("text/html", FORM.into(), ""),
                    "/next" => ("text/html", NEXT.into(), ""),
                    "/extras" => ("text/html", EXTRAS.into(), ""),
                    "/checks" => ("text/html", other, ""),
                    "/inside" => ("text/html", inside.into(), "Set-Cookie: b=2; SameSite=None; Secure\r\n"),
                    "/letter.pdf" => ("application/pdf", "%PDF-1.4 pretend".into(), ""),
                    "/run.exe" => ("application/octet-stream", "MZ".into(), "Content-Disposition: attachment; filename=run.exe\r\n"),
                    _ => ("text/plain", String::new(), ""),
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{more}Connection: close\r\n\r\n{body}", body.len());
                let _ = stream.flush();
                let _ = reader.get_mut().shutdown(std::net::Shutdown::Write);
            });
        }
    });
    port
}

struct Pages {
    child: Child,
    to: ChildStdin,
    events: Receiver<Event>,
    said: Receiver<String>,
    canvas: tempfile::NamedTempFile,
    picture: (u32, u32, Vec<u8>),
    frames: usize,
    seen: Vec<Event>,
    heard: Vec<String>,
    good: usize,
    bad: usize,
    out: PathBuf,
}

impl Pages {
    fn tell(&mut self, command: Command) {
        writeln!(self.to, "{}", serde_json::to_string(&command).unwrap()).unwrap();
    }

    /// Takes in what has happened. False once the pages have gone.
    fn work(&mut self) {
        while let Ok(text) = self.said.try_recv() {
            self.heard.push(text);
        }
        while let Ok(event) = self.events.recv_timeout(Duration::from_millis(15)) {
            if let Event::Frame { top, bottom, width, height, whole, place, .. } = event {
                if whole {
                    self.picture = (width, height, vec![0; (width * height * 4) as usize]);
                }
                let line = width as usize * 4;
                let rows = &mut self.picture.2[top as usize * line..bottom as usize * line];
                let file = self.canvas.as_file_mut();
                file.seek(SeekFrom::Start(((place * height + top) as usize * line) as u64)).unwrap();
                file.read_exact(rows).unwrap();
                self.frames += 1;
                self.tell(Command::Taken);
            } else {
                self.seen.push(event);
            }
        }
    }

    fn until(&mut self, what: &str, seconds: u64, done: impl Fn(&Self) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            self.work();
            if done(self) {
                println!("ok    {what} ({} ms)", start.elapsed().as_millis());
                self.good += 1;
                return true;
            }
        }
        println!("FAULT {what}\n      events: {:?}\n      page said: {:?}", self.seen.iter().rev().take(6).collect::<Vec<_>>(), self.heard.iter().rev().take(6).collect::<Vec<_>>());
        self.bad += 1;
        false
    }

    fn saw(&mut self, what: &str, is: impl Fn(&Event) -> bool) -> bool {
        self.until(what, 15, |pages| pages.seen.iter().any(&is))
    }

    fn says(&mut self, what: &str, words: &str) -> bool {
        self.until(what, 8, |pages| pages.heard.iter().any(|heard| heard.contains(words)))
    }

    fn clear(&mut self) {
        for _ in 0..10 {
            self.work();
        }
        self.seen.clear();
        self.heard.clear();
    }

    fn wait(&mut self, millis: u64) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(millis) {
            self.work();
        }
    }

    fn click(&mut self, x: f64, y: f64) {
        for what in [Mouse::Move, Mouse::Press, Mouse::Release] {
            self.tell(Command::Mouse { x, y, what });
        }
    }

    fn open(&mut self, tab: Tab, address: &str) -> bool {
        self.clear();
        self.tell(Command::Open { tab, address: address.into(), accepted: false });
        self.tell(Command::Show { tab, width: 900, height: 700, zoom: 1.0 });
        self.saw(&format!("opens {address}"), |event| matches!(event, Event::Changed { loading: false, title, .. } if !title.is_empty()))
    }

    fn keep(&mut self, name: &str) {
        self.wait(500);
        let (width, height, dots) = &self.picture;
        let dots: Vec<u8> = dots.as_chunks::<4>().0.iter().flat_map(|dot| [dot[0], dot[1], dot[2]]).collect();
        if let Some(picture) = image::RgbImage::from_raw(*width, *height, dots) {
            let _ = picture.save_with_format(self.out.join(format!("{name}.jpg")), image::ImageFormat::Jpeg);
        }
    }

    /// Boxes that must stay inside the page, and how evenly it moves. Whoever runs
    /// this looks for windows of the engine's own meanwhile.
    fn extras(&mut self, site: &str) {
        if !self.open(1, &format!("{site}/extras")) {
            return;
        }
        for (name, y) in [("tooltip", 50.0), ("date", 100.0), ("ideas", 150.0), ("colour", 205.0), ("large", 412.0)] {
            self.tell(Command::Mouse { x: 60.0, y, what: Mouse::Move });
            self.wait(1500);
            if name != "tooltip" {
                self.click(60.0, y);
                self.wait(700);
            }
            self.keep(&format!("7-{name}"));
        }
        self.tell(Command::Key(Key { name: "Escape".into(), down: true, ctrl: false, shift: false, alt: false }));
        self.open(1, &format!("{site}/extras"));
        self.wait(500);
        let (mut last, mut gaps, start) = (self.frames, Vec::new(), Instant::now());
        let mut drawn = start;
        let mut turned = start;
        while start.elapsed() < Duration::from_secs(3) {
            if turned.elapsed() >= Duration::from_millis(16) {
                turned = Instant::now();
                self.tell(Command::Mouse { x: 600.0, y: 500.0, what: Mouse::Wheel { right: 0.0, down: 0.1 } });
            }
            if let Ok(event) = self.events.recv_timeout(Duration::from_millis(1)) {
                if matches!(event, Event::Frame { .. }) {
                    self.frames += 1;
                    self.tell(Command::Taken);
                } else {
                    self.seen.push(event);
                }
            }
            if self.frames != last {
                last = self.frames;
                gaps.push(drawn.elapsed().as_millis());
                drawn = Instant::now();
            }
        }
        gaps.sort_unstable();
        println!("      moving for 3 seconds: {} pictures, usually {} ms apart, 95 in 100 within {} ms, longest {} ms", gaps.len(), gaps[gaps.len() / 2], gaps[gaps.len() * 95 / 100], gaps[gaps.len() - 1]);
    }

    /// Parts of a page that come from another website.
    fn parts(&mut self, site: &str) {
        let pages = self;
        if pages.open(1, &format!("{site}/checks")) {
            pages.says("answers a cookie question inside another website's part", "frame-no");
            pages.says("other websites inside a page keep no cookies", "kept nothing");
            let kept: Vec<_> = pages.heard.iter().filter(|heard| heard.starts_with("kept")).collect();
            println!("      {kept:?}");
            pages.until("and scripts there see none", 5, |pages| pages.heard.iter().any(|heard| heard.trim() == "words"));
            pages.keep("6-parts");
            pages.tell(Command::AllowChecks(vec!["example.com".into()]));
        }
    }

    fn dark(&self) -> usize {
        self.picture.2.as_chunks::<4>().0.iter().filter(|dot| dot[0] < 100 && dot[1] < 100 && dot[2] < 100).count()
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().unwrap_or_else(|| "pictures".into()));
    std::fs::create_dir_all(&out).unwrap();
    let work = tempfile::tempdir().unwrap();
    let (say, said) = channel();
    let port = serve(say);
    let here = std::env::current_exe().unwrap();
    let program = here.with_file_name(format!("companion-safeserf{}", std::env::consts::EXE_SUFFIX));
    let canvas = tempfile::NamedTempFile::new().unwrap();
    let downloads = work.path().join("downloads");
    let mut child = Program::new(program).arg(work.path().join("data")).arg(&downloads).arg(canvas.path()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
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
    let mut pages = Pages { child, to, events, said, canvas, picture: (0, 0, Vec::new()), frames: 0, seen: Vec::new(), heard: Vec::new(), good: 0, bad: 0, out };
    let site = format!("http://localhost:{port}");

    pages.tell(Command::Cookies(Cookies::Essential));
    pages.tell(Command::Looks { colours: PageColours::AsMade, smallest: 0 });
    if !pages.open(1, &format!("{site}/")) {
        println!("Nothing else can be tried.");
        let _ = pages.child.kill();
        return;
    }
    pages.until("draws the page", 10, |pages| pages.frames > 0 && pages.dark() > 500);
    pages.keep("1-page");
    pages.says("keeps our scripts secret from the page", "secret undefined,undefined,undefined,false");
    let mut args = args.peekable();
    if args.next_if(|arg| arg == "--parts").is_some() {
        pages.parts(&site);
        pages.extras(&site);
        let _ = pages.child.kill();
        return;
    }

    pages.clear();
    pages.tell(Command::Focus(true));
    pages.click(60.0, 200.0);
    pages.saw("notices a box being pressed", |event| matches!(event, Event::Typing { place, .. } if place.label == "Look for" && place.search));
    pages.tell(Command::Type("Señor 7".into()));
    pages.says("types", "box Se%C3%B1or 7");
    pages.tell(Command::Key(Key { name: "Return".into(), down: true, ctrl: false, shift: false, alt: false }));
    pages.tell(Command::Key(Key { name: "Return".into(), down: false, ctrl: false, shift: false, alt: false }));
    pages.says("presses Enter as a person does", "enter Se%C3%B1or 7 true");
    pages.tell(Command::Edit("SelectAll".into()));
    pages.tell(Command::Edit("Cut".into()));
    pages.until("cuts", 8, |pages| pages.heard.iter().any(|heard| heard == "box "));
    pages.tell(Command::Edit("Paste".into()));
    pages.until("pastes", 8, |pages| pages.heard.iter().filter(|heard| heard.ends_with("or 7") && heard.starts_with("box")).count() > 1);

    pages.clear();
    pages.click(60.0, 250.0);
    pages.saw("shows a list", |event| matches!(event, Event::List { items } if items.len() == 4 && !items[0].on && items[1].chosen));
    pages.keep("2-list");
    pages.tell(Command::Pick(Some(2)));
    pages.says("picks from a list", "list Pear");

    pages.click(50.0, 300.0);
    pages.saw("passes on a question", |event| matches!(event, Event::Question { kind: Question::YesOrNo, text, .. } if text == "Shall we?"));
    pages.tell(Command::Reply { yes: true, text: String::new() });
    pages.says("answers it", "asked true");

    pages.click(70.0, 352.0);
    pages.saw("asks for a file", |event| matches!(event, Event::WantsFiles { many: false }));
    let note = work.path().join("note.txt");
    std::fs::write(&note, "hello").unwrap();
    pages.tell(Command::GiveFiles(vec![note]));
    pages.says("gives a file", "file note.txt");

    pages.click(35.0, 402.0);
    pages.saw("saves a document", |event| matches!(event, Event::Saved { name } if name == "letter.pdf"));
    pages.until("the document is there", 3, |_| downloads.join("letter.pdf").is_file());
    pages.click(50.0, 442.0);
    pages.saw("refuses a program", |event| matches!(event, Event::NotSaved { name } if name == "run.exe"));
    println!("      in the downloads folder: {:?}", std::fs::read_dir(&downloads).map(|all| all.flatten().map(|one| one.file_name()).collect::<Vec<_>>()));

    pages.clear();
    let before = pages.frames;
    for _ in 0..40 {
        pages.tell(Command::Mouse { x: 400.0, y: 500.0, what: Mouse::Wheel { right: 0.0, down: 0.05 } });
        pages.wait(16);
    }
    pages.until("moves down by about two clicks", 5, |pages| pages.heard.iter().any(|heard| heard.strip_prefix("down ").and_then(|down| down.parse::<u32>().ok()).is_some_and(|down| (100..350).contains(&down))));
    println!("      {} pictures for 40 small steps, last {:?}", pages.frames - before, pages.heard.last());

    pages.clear();
    pages.tell(Command::Watch(Some(1)));
    pages.saw("says what is on the page", |event| matches!(event, Event::Outline { parts, .. } if parts.iter().any(|part| part.kind == PartKind::Heading(1) && part.text == "Good morning") && parts.iter().any(|part| part.kind == PartKind::List)));
    let part = pages.seen.iter().find_map(|event| if let Event::Outline { parts, .. } = event { parts.iter().find(|part| part.kind == PartKind::List).map(|part| part.id) } else { None }).unwrap_or_default();
    pages.tell(Command::Use { tab: 1, part });
    pages.saw("a screen reader opens the list", |event| matches!(event, Event::List { .. }));
    pages.tell(Command::Pick(None));
    pages.tell(Command::Watch(None));
    pages.tell(Command::ReadText { tab: 1 });
    pages.saw("gives the words", |event| matches!(event, Event::Text { text, .. } if text.contains("Good morning")));
    pages.tell(Command::TakePicture { tab: 1 });
    pages.saw("takes a picture for the assistant", |event| matches!(event, Event::Picture { jpeg: Some(jpeg), .. } if jpeg.len() > 2000));
    let paper = work.path().join("page.pdf");
    pages.tell(Command::SavePdf { tab: 1, path: paper.clone() });
    pages.saw("makes a page to print", |event| matches!(event, Event::PdfSaved { ok: true, .. }));
    println!("      {} bytes", std::fs::metadata(&paper).map_or(0, |about| about.len()));

    let light = pages.dark();
    pages.tell(Command::Looks { colours: PageColours::Dark, smallest: 0 });
    pages.until("dark colours, on a website that forbids styles", 8, |pages| pages.dark() > light * 4 + 100_000);
    pages.keep("3-dark");
    pages.tell(Command::Looks { colours: PageColours::AsMade, smallest: 0 });
    pages.until("and back", 8, |pages| pages.dark() < 100_000);

    pages.tell(Command::Open { tab: 1, address: format!("{site}/"), accepted: false });
    pages.wait(1500);
    pages.clear();
    pages.click(60.0, 120.0);
    pages.saw("follows a link", |event| matches!(event, Event::Changed { title, back: true, loading: false, .. } if title == "Next"));
    pages.clear();
    pages.tell(Command::Back { tab: 1 });
    pages.saw("goes back", |event| matches!(event, Event::Changed { title, forward: true, loading: false, .. } if title == "The garden"));
    pages.wait(700);
    pages.clear();
    pages.click(50.0, 160.0);
    pages.saw("opens a new tab", |event| matches!(event, Event::NewTab { tab: 2 }));
    pages.saw("which has its page", |event| matches!(event, Event::Changed { tab: 2, title, .. } if title == "Next"));
    pages.tell(Command::Show { tab: 2, width: 700, height: 500, zoom: 1.5 });
    pages.until("at another size", 8, |pages| pages.picture.0 == 700 && pages.dark() > 200);
    pages.keep("4-new-tab");
    pages.tell(Command::Close { tab: 2 });
    pages.saw("closes it", |event| matches!(event, Event::Closed { tab: 2 }));

    if pages.open(1, &format!("{site}/form")) {
        pages.saw("notices a password box", |event| matches!(event, Event::PasswordBox { there: true, .. }));
        pages.saw("notices a form", |event| matches!(event, Event::Form { form: Some(form), .. } if form.password && form.asks.contains(&Ask::Postcode)));
        pages.tell(Command::FillForm { tab: 1, host: format!("localhost:{port}"), answers: vec![(Ask::First, "Rose".into()), (Ask::Last, "Hill".into()), (Ask::Email, "rose@example.com".into()), (Ask::Postcode, "NR1 1AA".into())], password: Some("three-red-hens".into()) });
        pages.saw("fills it in", |event| matches!(event, Event::Filled { boxes: 4, password: true, .. }));
        pages.says("so that the website notices", "Rose|Hill|rose@example.com|NR1 1AA|three-red-hens");
        pages.keep("5-form");
    }

    pages.parts(&site);
    pages.extras(&site);

    pages.clear();
    pages.tell(Command::Open { tab: 1, address: "https://paypa1-login.example.com.secure-account.xyz/".into(), accepted: false });
    pages.saw("says when a page can't be opened", |event| matches!(event, Event::Stopped { .. }));
    pages.clear();
    pages.tell(Command::Open { tab: 1, address: "https://expired.badssl.com/".into(), accepted: false });
    pages.saw("stops at a website that can't prove who it is", |event| matches!(event, Event::Stopped { why, can_accept: false, .. } if why.contains("prove")));

    for (index, address) in args.enumerate() {
        // "@200x30" presses there on the page before it.
        if let Some((x, y)) = address.strip_prefix('@').and_then(|place| place.split_once('x')).and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) {
            pages.clear();
            pages.click(x, y);
            pages.wait(3000);
            pages.keep(&format!("web-{}", index + 1));
            println!("      pressed {address}: {:?}", pages.seen.iter().map(|event| format!("{event:?}").chars().take(160).collect::<String>()).collect::<Vec<_>>());
            continue;
        }
        pages.tell(Command::Open { tab: 1, address: "about:blank".into(), accepted: false });
        pages.wait(300);
        pages.open(1, &address);
        pages.wait(4000);
        pages.keep(&format!("web-{}", index + 1));
        let telling: Vec<_> = pages.seen.iter().filter(|event| !matches!(event, Event::Changed { .. } | Event::Cursor(_))).map(|event| format!("{event:?}").chars().take(160).collect::<String>()).collect();
        println!("      {telling:?}");
    }

    pages.tell(Command::ForgetEverything);
    pages.wait(1500);
    let Pages { mut child, to, good, bad, .. } = pages;
    drop(to);
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let ended = child.try_wait().unwrap();
    println!("{} ends when the screen closes ({ended:?}, {} ms)", if ended.is_some() { "ok   " } else { "FAULT" }, start.elapsed().as_millis());
    let _ = child.kill();
    println!("\n{good} worked, {} did not", bad + usize::from(ended.is_none()));
}
