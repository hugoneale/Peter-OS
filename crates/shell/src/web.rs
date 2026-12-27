//! SafeSerf from the main screen's side: starting the browser, its tabs, and
//! where on the screen the page goes.

use companion_core::log;
use crate::{app::App, parts::{Part as Program, part}, widgets::{self, Style}};
use companion_core::browse::{PageColours, Part, PartKind, Choice, Command, CookieQuestion, Cookies, Cursor, Event, FIRST_TAB, Favourites, Key, Login, Logins, PageBox, Question, RobotCheck, Tab, host};
use eframe::egui::{self, Context, Rect};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

#[derive(Default, Clone)]
pub struct Page {
    pub tab: Tab,
    pub address: String,
    pub title: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub password_box: bool,
    /// A form here that the user's own details would fit.
    pub form: Option<companion_core::details::Form>,
    /// It has been filled in, or the user would rather do it.
    pub form_done: bool,
    /// A new password has gone into it, so an old one is not offered.
    pub form_filled: bool,
    /// This page has asked for a password, so what it shows may be private.
    pub private: bool,
    pub warning: Option<String>,
    pub cookies: Option<CookieQuestion>,
    /// The page is asking whether the user is a robot, since this moment.
    pub robot: Option<(RobotCheck, Instant)>,
    pub stopped: Option<Stopped>,
}

#[derive(Clone)]
pub struct Stopped {
    pub address: String,
    pub why: String,
    pub can_accept: bool,
}

/// What fills the SafeSerf screen when it is not a web page.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub enum View {
    #[default]
    Pages,
    Passwords,
    Details,
    /// The PIN is needed before a form can be filled in, or a password kept.
    Unlock,
}

struct Running {
    /// The pictures of the page arrive in this file, which is only in memory.
    canvas: tempfile::NamedTempFile,
    child: Child,
    commands: ChildStdin,
    events: Receiver<Event>,
}

/// A window over the current screen, for signing in to an AI service.
pub struct Popup {
    pub tab: Tab,
    /// Windows that opened this one, such as when signing in with Google. When
    /// it closes, the one before comes back.
    under: Vec<Tab>,
    pub cookies: Option<CookieQuestion>,
    pub title: String,
    pub help: String,
    /// The website being shown, so that the user can check it.
    pub site: String,
    /// Offers to use a key as soon as one is copied.
    pub wants_key: bool,
    pub copied: Option<String>,
}

/// A bank's own website, open beside the budget. Its pages are kept apart from
/// the ones in SafeSerf, and closed when the user leaves My Money.
pub struct OpenBank {
    pub name: String,
    pub share: crate::pages::money::Share,
    /// The pages that were open in SafeSerf, and the one being looked at.
    before: Vec<Tab>,
    current: Option<Tab>,
}

pub struct Web {
    folder: PathBuf,
    downloads: PathBuf,
    /// Whether pages can be shown here at all.
    possible: bool,
    running: Option<Running>,
    faults: Vec<Instant>,
    pub pages: Vec<Page>,
    pub current: Option<Tab>,
    next: Tab,
    pub view: View,
    pub favourites: Favourites,
    /// When the page was last pressed with the mouse.
    pub pressed_at: Option<std::time::Instant>,
    /// What the page has been sent since then, by somebody quick or on a slow
    /// computer. Nothing, once a key such as Enter was pressed as well.
    pub since_press: Option<String>,
    pub logins: Option<Logins>,
    pub own: crate::pages::shopping::Own,
    /// The start page is on its Shopping side, and what is to be bought there.
    pub shopping: bool,
    pub to_buy: String,
    /// A sign-in that was just typed, waiting for a yes or no.
    pub offer: Option<Login>,
    pub notice: Option<String>,
    pub typed: String,
    /// What is typed in the search box on the start page, which is not the address.
    pub looking_for: String,
    /// The start page has just been opened, so typing goes into its search
    /// box. Asked for a few times, because the box settles after a new tab.
    pub ready_to_type: u8,
    /// A page has just been asked for, so the keys belong to it.
    pub ready_to_use: bool,
    pub editing: bool,
    pub popup: Option<Popup>,
    pub bank: Option<OpenBank>,
    /// The keyboard is being used in the page.
    focused: bool,
    /// The newest picture of a page.
    picture: Option<(Tab, egui::TextureHandle)>,
    cursor: Cursor,
    /// Where the mouse last was on the page.
    mouse: egui::Pos2,
    /// How far the wheel has been turned that the page has not moved yet.
    turn: egui::Vec2,
    /// A list, a box or a request for files that a page has opened.
    pub list: Option<Vec<Choice>>,
    pub question: Option<(Question, String, String)>,
    pub wants_files: Option<(bool, String)>,
    cookies: Cookies,
    /// Websites whose robot checks may keep cookies.
    checks: Vec<String>,
    /// How often a website has asked whether the user is a robot, since SafeSerf
    /// was opened. None once the user has said not to mention it there.
    pub robots: std::collections::HashMap<String, Option<u32>>,
    pub large: bool,
    /// A question about the page, while the box for one is open.
    pub asking: Option<String>,
    shown: Option<Command>,
    looks: (PageColours, u32),
    /// The page whose parts are being followed, and what they are.
    watched: Option<Tab>,
    pub outline: Vec<Part>,
    /// Only the words of the page, in the user's own letters and colours.
    pub words: bool,
    /// How many pictures have been drawn, and how many rows of them.
    pub drawn: (u64, u64),
    /// This frame has shown a page.
    wanted: bool,
    /// The browser has to be started afresh, although nothing is wrong.
    again: bool,
}

impl Web {
    pub fn new(folder: PathBuf, downloads: PathBuf, possible: bool, favourites: Favourites, cookies: Cookies) -> Self {
        Self {
            cookies,
            checks: Vec::new(),
            robots: Default::default(),
            folder,
            downloads,
            possible,
            running: None,
            faults: Vec::new(),
            pages: Vec::new(),
            current: None,
            next: FIRST_TAB,
            view: View::Pages,
            favourites,
            pressed_at: None,
            since_press: None,
            logins: None,
            own: Default::default(),
            shopping: false,
            to_buy: String::new(),
            offer: None,
            notice: None,
            typed: String::new(),
            looking_for: String::new(),
            ready_to_type: 0,
            ready_to_use: false,
            editing: false,
            popup: None,
            bank: None,
            focused: false,
            picture: None,
            cursor: Cursor::Arrow,
            mouse: egui::Pos2::ZERO,
            turn: egui::Vec2::ZERO,
            list: None,
            question: None,
            wants_files: None,
            large: false,
            asking: None,
            shown: None,
            looks: Default::default(),
            watched: None,
            outline: Vec::new(),
            words: false,
            drawn: (0, 0),
            wanted: false,
            again: false,
        }
    }

    /// Most tests turn it off, so that they do not open real windows.
    pub fn is_possible(&self) -> bool {
        self.possible && (self.running.is_some() || part(Program::Pages).is_some())
    }

    fn start(&mut self, ctx: &Context) -> bool {
        if self.running.is_some() {
            return true;
        }
        if !self.is_possible() {
            return false;
        }
        let Some(mut command) = part(Program::Pages) else { return false };
        let memory = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|folder| folder.is_dir());
        let Ok(canvas) = tempfile::NamedTempFile::with_prefix_in("companion-page-", memory.unwrap_or_else(std::env::temp_dir)) else { return false };
        command.arg(&self.folder).arg(&self.downloads).arg(canvas.path());
        // Pages are drawn in the browser's own memory. Otherwise every picture has to
        // be fetched back from the screen's own program, and often from the graphics card.
        command.env("GDK_RENDERING", "image");
        // The page is drawn at the size this screen asks for, whatever the
        // computer's own settings are.
        command.env("GDK_BACKEND", "x11").env("GDK_SCALE", "1").env("GDK_DPI_SCALE", "1").env("GTK_IM_MODULE", "gtk-im-context-simple").env("NO_AT_BRIDGE", "1");
        let Ok(mut child) = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().inspect_err(log::because("starting the internet")) else { return false };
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
        self.tell(&Command::Cookies(self.cookies));
        self.tell(&Command::AllowChecks(self.checks.clone()));
        self.tell(&Command::Looks { colours: self.looks.0, smallest: self.looks.1 });
        true
    }

    /// Writing on websites is never tiny for somebody who likes it large.
    pub fn set_looks(&mut self, colours: PageColours, text: f32) {
        let before = self.looks.1;
        self.looks = (colours, if text > 1.01 { (12.0 * text) as u32 } else { 0 });
        // The engine on Windows can only be told this as it starts.
        self.again |= cfg!(windows) && self.looks.1 != before && self.running.is_some();
        self.tell(&Command::Looks { colours, smallest: self.looks.1 });
    }

    /// Follows the parts of a page, for a screen reader or for reading aloud.
    pub fn watch(&mut self, tab: Option<Tab>) {
        if self.watched != tab {
            self.watched = tab;
            self.outline.clear();
            self.tell(&Command::Watch(tab));
        }
    }

    pub fn set_cookies(&mut self, cookies: Cookies) {
        self.cookies = cookies;
        self.tell(&Command::Cookies(cookies));
    }

    pub fn set_checks(&mut self, sites: &[String]) {
        self.checks = sites.to_vec();
        self.tell(&Command::AllowChecks(self.checks.clone()));
    }

    pub fn tell(&mut self, command: &Command) {
        if let Some(running) = &mut self.running {
            let line = serde_json::to_string(command).unwrap_or_default();
            let _ = writeln!(running.commands, "{line}").and_then(|()| running.commands.flush());
        }
    }

    /// Keeps a page at work while only its words are on the screen.
    pub fn follow(&mut self, tab: Tab) {
        self.wanted = true;
        if !matches!(self.shown, Some(Command::Show { tab: shown, .. }) if shown == tab) {
            let show = Command::Show { tab, width: 1100, height: 900, zoom: 1.0 };
            self.tell(&show);
            self.shown = Some(show);
        }
        self.watch(Some(tab));
    }

    pub fn page(&self) -> Option<&Page> {
        self.pages.iter().find(|page| Some(page.tab) == self.current)
    }

    fn get(&mut self, tab: Tab) -> Option<&mut Page> {
        self.pages.iter_mut().find(|page| page.tab == tab)
    }

    fn new_tab(&mut self) -> Tab {
        let tab = self.next;
        self.next += 2;
        tab
    }

    /// Opens an address in the current tab, or in a new one.
    pub fn open(&mut self, address: &str, new: bool, accepted: bool, ctx: &Context) -> bool {
        if !self.start(ctx) {
            return false;
        }
        let tab = match self.current {
            Some(tab) if !new => tab,
            _ => {
                let tab = self.new_tab();
                self.pages.push(Page { tab, ..Page::default() });
                self.current = Some(tab);
                tab
            }
        };
        if let Some(page) = self.get(tab) {
            page.stopped = None;
            page.warning = None;
            page.loading = true;
            page.address = address.to_owned();
        }
        self.view = View::Pages;
        self.editing = false;
        self.tell(&Command::Open { tab, address: address.to_owned(), accepted });
        true
    }

    pub fn close_tab(&mut self, tab: Tab) {
        self.tell(&Command::Close { tab });
        self.closed(tab);
    }

    fn closed(&mut self, tab: Tab) {
        if let Some(popup) = &mut self.popup {
            popup.under.retain(|under| *under != tab);
            if popup.tab == tab {
                popup.cookies = None;
                match popup.under.pop() {
                    Some(before) => popup.tab = before,
                    None => {
                        self.popup = None;
                        self.tell(&Command::WatchCopying(false));
                    }
                }
            }
        }
        let Some(at) = self.pages.iter().position(|page| page.tab == tab) else { return };
        self.pages.remove(at);
        if self.current == Some(tab) {
            self.current = self.pages.get(at.min(self.pages.len().saturating_sub(1))).map(|page| page.tab);
        }
    }

    pub fn open_bank(&mut self, name: &str, address: &str, ctx: &Context) -> bool {
        self.close_bank();
        let (before, current) = (self.pages.iter().map(|page| page.tab).collect(), self.current);
        if !self.open(address, true, false, ctx) {
            return false;
        }
        self.bank = Some(OpenBank { name: name.into(), share: Default::default(), before, current });
        self.ready_to_use = true;
        true
    }

    /// Closes everything the bank opened, and goes back to how SafeSerf was.
    pub fn close_bank(&mut self) {
        let Some(bank) = self.bank.take() else { return };
        let opened: Vec<Tab> = self.pages.iter().map(|page| page.tab).filter(|tab| !bank.before.contains(tab)).collect();
        for tab in opened {
            self.close_tab(tab);
        }
        self.current = bank.current;
        self.offer = None;
    }

    pub fn open_popup(&mut self, address: &str, title: &str, help: &str, wants_key: bool, ctx: &Context) -> bool {
        if !self.start(ctx) {
            return false;
        }
        self.close_popup();
        let tab = self.new_tab();
        self.popup = Some(Popup { tab, under: Vec::new(), cookies: None, title: title.into(), help: help.into(), site: host(address).unwrap_or_default().into(), wants_key, copied: None });
        self.tell(&Command::Open { tab, address: address.into(), accepted: false });
        self.tell(&Command::WatchCopying(wants_key));
        true
    }

    pub fn close_popup(&mut self) {
        if let Some(popup) = self.popup.take() {
            for tab in popup.under.into_iter().chain([popup.tab]) {
                self.tell(&Command::Close { tab });
            }
            self.tell(&Command::WatchCopying(false));
        }
    }
}

impl Web {
    /// Takes the rows of the picture that have changed, and only those.
    fn painted(&mut self, tab: Tab, rows: std::ops::Range<u32>, [width, height]: [u32; 2], whole: bool, place: u32, ctx: &Context) {
        use std::io::{Read, Seek, SeekFrom};
        let line = u64::from(width) * 4;
        let mut pixels = vec![egui::Color32::BLACK; rows.len() * width as usize];
        let read = self.running.as_ref().is_some_and(|running| {
            let mut file = running.canvas.as_file();
            let start = (u64::from(place) * u64::from(height) + u64::from(rows.start)) * line;
            file.seek(SeekFrom::Start(start)).and_then(|_| file.read_exact(bytemuck::cast_slice_mut(&mut pixels))).is_ok()
        });
        if read && !pixels.is_empty() {
            self.drawn = (self.drawn.0 + 1, self.drawn.1 + rows.len() as u64);
            let image = egui::ColorImage::new([width as usize, rows.len()], pixels);
            let near = egui::TextureOptions::NEAREST;
            match &mut self.picture {
                Some((of, picture)) if !whole && picture.resolution() == [width as usize, height as usize] => {
                    *of = tab;
                    picture.set_partial([0, rows.start as usize], image, near);
                }
                Some((of, picture)) if whole => {
                    *of = tab;
                    picture.set(image, near);
                }
                None if whole => self.picture = Some((tab, ctx.load_texture("web page", image, near))),
                _ => {}
            }
        }
        self.tell(&Command::Taken);
    }

    fn focus(&mut self, on: bool) {
        if std::mem::replace(&mut self.focused, on) != on {
            self.tell(&Command::Focus(on));
        }
    }
}

/// How much of a turn of the wheel to do now, and what is left for later. Nine
/// tenths of it are done in about a seventh of a second.
pub fn glide(turn: egui::Vec2, seconds: f32) -> (egui::Vec2, egui::Vec2) {
    let part = egui::emath::exponential_smooth_factor(0.9, 0.15, seconds.clamp(0.001, 0.05));
    let left = turn * (1.0 - part);
    if left.length() < 0.03 { (turn, egui::Vec2::ZERO) } else { (turn - left, left) }
}

/// Marks a link that is in the middle of some writing.
pub const INSIDE: &str = "In the writing above";

/// The name the X Window System has for a key. Letters arrive as words that were
/// typed, unless Ctrl or Alt is held.
pub fn key_name(key: egui::Key, held: bool) -> Option<String> {
    use egui::Key as K;
    let name = match key {
        K::ArrowUp => "Up",
        K::ArrowDown => "Down",
        K::ArrowLeft => "Left",
        K::ArrowRight => "Right",
        K::PageUp => "Page_Up",
        K::PageDown => "Page_Down",
        K::Home => "Home",
        K::End => "End",
        K::Enter => "Return",
        K::Tab => "Tab",
        K::Escape => "Escape",
        K::Backspace => "BackSpace",
        K::Delete => "Delete",
        K::Insert => "Insert",
        _ if held && key.name().len() == 1 => return Some(key.name().to_lowercase()),
        _ => return None,
    };
    Some(name.to_owned())
}

impl Web {
    fn end(&mut self) {
        if let Some(running) = self.running.take() {
            // Closing the pipe asks it to finish. It gets a moment to save cookies.
            let Running { mut child, commands, .. } = running;
            drop(commands);
            for _ in 0..20 {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        self.end();
    }
}

impl App {
    /// Opens a web page in SafeSerf, or in the usual browser if SafeSerf can't.
    pub fn visit(&mut self, address: &str, ctx: &Context) {
        if self.page != companion_core::intent::Page::Internet {
            self.go(companion_core::intent::Page::Internet, ctx);
        }
        let new = self.web.page().is_some_and(|page| !page.address.is_empty());
        if self.web.open(address, new, false, ctx) {
            return;
        }
        match companion_platform::open_web(address) {
            Ok(()) => self.say("I am opening the internet. Press the Home button on the screen to come back here."),
            Err(why) => self.say(why),
        }
    }

    pub fn web_work(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.web.again) {
            self.web.end();
            for page in self.web_gone() {
                self.web.open(&page.address, true, false, ctx);
            }
        }
        loop {
            let Some(running) = &mut self.web.running else { return };
            match running.events.try_recv() {
                Ok(event) => self.web_event(event, ctx),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    let _ = running.child.kill();
                    log::fault("the internet part closed by itself", &running.child.wait());
                    self.web_stopped(ctx);
                }
            }
        }
    }

    /// The browser is no longer there. Gives back the pages that were open.
    fn web_gone(&mut self) -> Vec<Page> {
        self.web.running = None;
        self.web.focused = false;
        self.web.picture = None;
        self.web.shown = None;
        self.web.watched = None;
        self.web.outline.clear();
        self.web.list = None;
        self.web.question = None;
        self.web.wants_files = None;
        self.web.popup = None;
        self.web.bank = None;
        self.close_details();
        self.page_read(None);
        self.web.current = None;
        std::mem::take(&mut self.web.pages).into_iter().filter(|page| !page.address.is_empty()).collect()
    }

    /// The browser has failed. The desktop carries on, and the pages come back.
    fn web_stopped(&mut self, ctx: &Context) {
        let old = self.web_gone();
        self.web.faults.retain(|at| at.elapsed() < Duration::from_secs(300));
        self.web.faults.push(Instant::now());
        // The same page may be the reason, so after three times it stays closed.
        if self.web.faults.len() < 3 {
            for page in &old {
                self.web.open(&page.address, true, false, ctx);
            }
            self.say("Your web pages stopped, so I have started them again. They are coming back.");
        } else {
            self.web.faults.clear();
            self.say("One of those pages keeps stopping the others, so I have closed them. You can carry on with a different page.");
        }
    }

    fn web_event(&mut self, event: Event, ctx: &Context) {
        match event {
            Event::NewTab { tab } => {
                // A page opened from the sign-in window belongs to that window.
                match &mut self.web.popup {
                    Some(popup) => popup.under.push(std::mem::replace(&mut popup.tab, tab)),
                    None => {
                        self.web.pages.push(Page { tab, loading: true, ..Page::default() });
                        self.web.current = Some(tab);
                        self.show("A new tab has opened. Your other page is still there.");
                    }
                }
            }
            Event::Closed { tab } => self.web.closed(tab),
            Event::Changed { tab, address, title, loading, back, forward } => {
                if let Some(popup) = self.web.popup.as_mut().filter(|popup| popup.tab == tab) {
                    popup.site = host(&address).unwrap_or_default().into();
                }
                let Some(page) = self.web.get(tab) else { return };
                // An empty page shows the favourites instead.
                let address = if address == "about:blank" { String::new() } else { address };
                if page.address != address {
                    page.cookies = None;
                }
                if host(&page.address) != host(&address) {
                    page.private = false;
                    page.warning = None;
                }
                // A new tab stays on the start page, where somebody may be typing
                // already, while the engine gets its empty page ready.
                let loading = loading && (page.loading || !address.is_empty() || !page.address.is_empty());
                let arrived = !loading && page.loading && !page.private && !address.is_empty();
                (page.address, page.title, page.loading, page.back, page.forward) = (address, title, loading, back, forward);
                if arrived {
                    let (title, address) = (page.title.clone(), page.address.clone());
                    self.visited(&title, &address);
                }
            }
            Event::Typing { tab, place } => {
                // Only for a box somebody has just pressed, and not one the page chose.
                let pressed = self.web.pressed_at.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(1500));
                let since = self.web.since_press.take();
                if let Some(since) = since.filter(|_| pressed && self.settings.typing.large && self.web.current == Some(tab) && self.web.popup.is_none()) {
                    self.web.pressed_at = None;
                    let mut place = place;
                    if !since.is_empty() {
                        // The page may have missed some of it, so it is told again.
                        place.text = format!("{}{since}", place.before);
                        self.web.tell(&Command::Put { tab, part: place.id, text: place.text.clone(), enter: false });
                    }
                    let label = if place.label.is_empty() { "Type here" } else { &place.label };
                    crate::typing::open(ctx, label);
                    let private = self.web.bank.is_some();
                    let text = place.text.clone();
                    self.words.on_page = Some((tab, PageBox { words: place.words && !private, ..place }, text));
                }
            }
            Event::PasswordBox { tab, there } => {
                if let Some(page) = self.web.get(tab) {
                    page.password_box = there;
                    page.private |= there;
                    // It may have been written down a moment before this was known.
                    if let Some(site) = host(&page.address).filter(|_| there).map(str::to_owned) {
                        self.words.before.visits.retain(|visit| host(&visit.address) != Some(&site));
                        self.save_before();
                    }
                }
            }
            Event::Form { tab, form } => {
                if let Some(page) = self.web.get(tab) {
                    // A new page, or the next step of this one, may be asked about again.
                    page.form_done &= form.is_some() && page.form.as_ref().map(|form| &form.asks) == form.as_ref().map(|form| &form.asks);
                    page.form_filled &= page.form_done;
                    page.form = form;
                }
            }
            Event::Filled { tab, boxes, password } => self.form_filled(tab, boxes, password),
            Event::SignedIn { tab, login } => {
                let popup = self.web.popup.as_ref().is_some_and(|popup| popup.tab == tab);
                let known = self.web.logins.as_ref().is_some_and(|logins| logins.0.contains(&login));
                if !popup && self.web.bank.is_none() && !self.settings.signed_in.contains(&login.host) {
                    self.settings.signed_in.push(login.host.clone());
                    self.settings_changed(ctx);
                }
                if !popup && !known && !self.web.own.has_kept(&login) && self.web.bank.is_none() && !self.settings.never_save.contains(&login.host) {
                    self.web.offer = Some(login);
                }
            }
            Event::Stopped { tab, address, why, can_accept } => {
                log::note(if can_accept { "FAILED a page is not private enough to open" } else { "FAILED a page did not open" });
                self.say(why.clone());
                if self.web.popup.as_ref().is_some_and(|popup| popup.tab == tab) {
                    // Back to the window before, if there was one.
                    return self.web.close_tab(tab);
                }
                if let Some(page) = self.web.get(tab) {
                    page.loading = false;
                    page.stopped = Some(Stopped { address, why, can_accept });
                }
            }
            Event::Warning { tab, why } => {
                if let Some(page) = self.web.get(tab) {
                    page.warning = Some(why.clone());
                    self.say(why);
                }
            }
            Event::Text { tab, text } => {
                if self.web.current == Some(tab) {
                    self.page_read(Some(text));
                }
            }
            Event::Picture { jpeg, .. } => self.page_seen(jpeg),
            Event::Saved { name } => {
                self.web.notice = Some(format!("“{name}” is saved in My Files."));
                self.look_for_files(ctx);
            }
            Event::NotSaved { name } => {
                self.web.notice = Some(format!("I did not save “{name}”. Only documents and pictures can be saved from the internet."));
            }
            Event::CookieQuestion { tab, question } => {
                let question = Some(question).filter(|question| *question != CookieQuestion::Gone);
                if let Some(popup) = self.web.popup.as_mut().filter(|popup| popup.tab == tab) {
                    popup.cookies = question;
                } else if let Some(page) = self.web.get(tab) {
                    page.cookies = question;
                }
            }
            Event::RobotCheck { tab, check } => {
                let Some(page) = self.web.pages.iter_mut().find(|page| page.tab == tab) else { return };
                let new = page.robot.is_none();
                page.robot = check.map(|check| (check, page.robot.map_or_else(Instant::now, |(_, since)| since)));
                if let Some(site) = host(&page.address).filter(|_| new && check.is_some()) {
                    if let Some(times) = self.web.robots.entry(site.to_owned()).or_insert(Some(0)) {
                        *times += 1;
                    }
                }
            }
            Event::Frame { tab, top, bottom, width, height, whole, place } => self.web.painted(tab, top..bottom, [width, height], whole, place, ctx),
            Event::Outline { tab, parts } => {
                if self.web.watched == Some(tab) {
                    self.web.outline = parts;
                }
            }
            Event::Cursor(cursor) => self.web.cursor = cursor,
            Event::List { items } => self.web.list = Some(items),
            Event::WantsFiles { many } => {
                self.web.wants_files = Some((many, String::new()));
                self.look_for_files(ctx);
            }
            Event::Question { kind, text, start } => self.web.question = Some((kind, text, start)),
            Event::PdfSaved { path, ok, .. } => self.print_page(&path, ok, ctx),
            Event::WantsPrint { tab } if self.page == companion_core::intent::Page::Internet && self.web.current == Some(tab) && self.printing.is_none() => self.print_web(tab),
            Event::WantsPrint { .. } => {}
            Event::Copied(text) => {
                let shape = |text: &str| text.len() >= 20 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                if let Some(popup) = self.web.popup.as_mut().filter(|popup| popup.wants_key && shape(text.trim())) {
                    popup.copied = Some(text.trim().to_owned());
                    self.say("I can see the key you copied. Press Use this key to finish.");
                }
            }
        }
    }

    pub fn forget_web(&mut self, ctx: &Context) {
        self.words.before.forget_web();
        self.save_before();
        if self.web.start(ctx) {
            self.web.tell(&Command::ForgetEverything);
            self.settings.signed_in.clear();
            self.settings.robot_checks.clear();
            self.web.set_checks(&[]);
            self.settings_changed(ctx);
            for tab in self.web.pages.iter().map(|page| page.tab).collect::<Vec<_>>() {
                self.web.close_tab(tab);
            }
            self.say("I have forgotten where you have been.");
        } else {
            self.say("There is nothing to forget. Pages have been opening in your usual browser.");
        }
    }

    /// Draws the page here, and passes on what the mouse and keyboard do to it.
    pub fn web_view(&mut self, ui: &mut egui::Ui, tab: Tab, rect: Rect) {
        let look = self.look;
        let ctx = ui.ctx().clone();
        let scale = ctx.pixels_per_point();
        let size = (rect.size() * scale).round();
        // Halfway between the size of everything else here and what the website
        // expects, so that its buttons still fit on the screen.
        let zoom = f64::from(scale.sqrt().max(scale * 0.8) * look.scale.sqrt() * self.settings.web_size);
        let show = Command::Show { tab, width: size.x as u32, height: size.y as u32, zoom };
        self.web.wanted = true;
        if self.web.shown.as_ref() != Some(&show) {
            self.web.tell(&show);
            self.web.shown = Some(show);
        }
        let page = ui.interact(rect, egui::Id::unique(("web page", tab)), egui::Sense::click_and_drag());
        page.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, "Web page"));
        if std::mem::take(&mut self.web.ready_to_use) {
            page.request_focus();
        }
        match &self.web.picture {
            Some((of, picture)) if *of == tab => {
                // Drawn at its own size while the window changes, not stretched.
                let area = Rect::from_min_size(rect.min, picture.resolution_vec2() / scale);
                ui.painter().rect_filled(rect, 0.0, egui::Color32::WHITE);
                ui.painter().with_clip_rect(rect).image(picture.id(), area, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            _ => {
                ui.painter().rect_filled(rect, 0.0, egui::Color32::WHITE);
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Opening the page…", look.text(22.0), egui::Color32::BLACK);
            }
        }
        if page.has_focus() {
            ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(3.0, look.warning), egui::StrokeKind::Inside);
        }
        self.web_mouse(&page, rect, scale);
        self.web_keys(&page, &ctx);
        self.web_parts(ui, tab, rect);
    }

    /// Tells screen readers, and our own reading aloud, what is on the page.
    fn web_parts(&mut self, ui: &mut egui::Ui, tab: Tab, rect: Rect) {
        use egui::accesskit::{Action, Role, Toggled};
        // A page is looked through only while somebody needs it.
        let needed = ui.ctx().accesskit_node_builder(ui.unique_id(), |_| ()).is_some();
        self.web.watch(needed.then_some(tab));
        if !needed {
            return;
        }
        let mut commands = Vec::new();
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(("web parts", tab)), |ui| {
            if self.web.popup.as_ref().is_none_or(|popup| popup.tab == tab) {
                Self::is_the_page(ui);
            }
            for part in &self.web.outline {
                let id = egui::Id::unique(("web part", tab, part.id));
                let place = |x: f32, y: f32| rect.min + egui::vec2(x, y) * rect.size();
                let at = Rect::from_min_max(place(part.at[0], part.at[1]), place(part.at[2], part.at[3]));
                ui.input(|i| {
                    if i.has_accesskit_action_request(id, Action::ScrollIntoView) {
                        commands.push(Command::Reach { tab, part: part.id });
                    }
                    if i.has_accesskit_action_request(id, Action::Click) || i.has_accesskit_action_request(id, Action::Focus) {
                        commands.push(Command::Use { tab, part: part.id });
                    }
                });
                let response = ui.interact(at, id, egui::Sense::empty());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &part.text));
                ui.ctx().accesskit_node_builder(id, |node| {
                    node.set_role(match part.kind {
                        PartKind::Heading(_) => Role::Heading,
                        PartKind::Words => Role::Paragraph,
                        PartKind::Link => Role::Link,
                        PartKind::Button => Role::Button,
                        PartKind::Tick => Role::CheckBox,
                        PartKind::Box => Role::TextInput,
                        PartKind::Secret => Role::PasswordInput,
                        PartKind::List => Role::ComboBox,
                        PartKind::Picture => Role::Image,
                    });
                    node.set_label(part.text.as_str());
                    node.clear_value();
                    match part.kind {
                        PartKind::Heading(level) => node.set_level(usize::from(level.saturating_sub(1))),
                        PartKind::Tick => node.set_toggled(if part.value == "on" { Toggled::True } else { Toggled::False }),
                        PartKind::Box | PartKind::List => node.set_value(part.value.as_str()),
                        _ => {}
                    }
                    if !matches!(part.kind, PartKind::Heading(_) | PartKind::Words | PartKind::Picture) {
                        node.add_action(Action::Click);
                        node.add_action(Action::Focus);
                    }
                    // Heard once already, as part of the writing around it.
                    if part.inside {
                        node.set_description(INSIDE);
                    }
                });
            }
        });
        for command in commands {
            self.web.tell(&command);
        }
    }

    fn web_mouse(&mut self, page: &egui::Response, rect: Rect, scale: f32) {
        use companion_core::browse::Mouse;
        let ctx = &page.ctx;
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let inside = page.contains_pointer() || page.is_pointer_button_down_on();
        let Some(at) = pointer.filter(|_| inside) else {
            self.web.turn = egui::Vec2::ZERO;
            if self.web.mouse != egui::Pos2::ZERO {
                self.web.mouse = egui::Pos2::ZERO;
                self.web.tell(&Command::Mouse { x: 0.0, y: 0.0, what: Mouse::Leave });
            }
            return;
        };
        ctx.set_cursor_icon(match self.web.cursor {
            Cursor::Arrow => egui::CursorIcon::Default,
            Cursor::Hand => egui::CursorIcon::PointingHand,
            Cursor::Text => egui::CursorIcon::Text,
        });
        let place = |at: egui::Pos2| (f64::from((at.x - rect.left()) * scale), f64::from((at.y - rect.top()) * scale));
        // Every press is passed on by itself, so quick double clicks are not lost.
        let events = ctx.input(|i| i.events.clone());
        let mut now = egui::Vec2::ZERO;
        for event in events {
            match event {
                egui::Event::PointerMoved(at) if self.web.mouse != at => {
                    self.web.mouse = at;
                    let (x, y) = place(at);
                    self.web.tell(&Command::Mouse { x, y, what: Mouse::Move });
                }
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } if !pressed || rect.contains(pos) => {
                    if pressed {
                        page.request_focus();
                        self.web.focus(true);
                        self.web.pressed_at = Some(std::time::Instant::now());
                        self.web.since_press = Some(String::new());
                    }
                    let (x, y) = place(pos);
                    self.web.tell(&Command::Mouse { x, y, what: if pressed { Mouse::Press } else { Mouse::Release } });
                }
                egui::Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.ctrl => {
                    // In clicks of the wheel. One click moves the page by about an inch
                    // more than most browsers do.
                    let clicks = match unit {
                        egui::MouseWheelUnit::Point => delta / 40.0,
                        egui::MouseWheelUnit::Line => delta * 2.2,
                        egui::MouseWheelUnit::Page => delta * 10.0,
                    };
                    // A touchpad already sends many small steps, and is followed exactly.
                    let small = unit == egui::MouseWheelUnit::Point || delta.length() < 0.9;
                    if small { now += clicks } else { self.web.turn += clicks }
                }
                _ => {}
            }
        }
        // A whole click is spread over the next few pictures, so that the eye can
        // follow where the writing went.
        let (step, left) = glide(self.web.turn, ctx.input(|i| i.stable_dt));
        self.web.turn = left;
        now += step;
        if left != egui::Vec2::ZERO {
            ctx.request_repaint();
        }
        if now != egui::Vec2::ZERO {
            let (x, y) = place(at);
            self.web.tell(&Command::Mouse { x, y, what: Mouse::Wheel { right: f64::from(-now.x), down: f64::from(-now.y) } });
        }
    }

    fn web_keys(&mut self, page: &egui::Response, ctx: &Context) {
        let focused = page.has_focus();
        self.web.focus(focused);
        if !focused {
            return;
        }
        // These keys belong to the page while it is being used. Ctrl and Tab go on
        // to the next button, so that nobody using only a keyboard gets stuck.
        ctx.memory_mut(|memory| {
            memory.set_focus_lock_filter(page.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true });
        });
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                    if let Some(since) = &mut self.web.since_press {
                        since.push_str(&text);
                    }
                    self.web.tell(&Command::Type(text));
                }
                egui::Event::Copy => self.web.tell(&Command::Edit("Copy".into())),
                egui::Event::Cut => self.web.tell(&Command::Edit("Cut".into())),
                egui::Event::Paste(_) => self.web.tell(&Command::Edit("Paste".into())),
                egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } if modifiers.ctrl => {
                    page.surrender_focus();
                    ctx.memory_mut(|memory| memory.move_focus(if modifiers.shift { egui::FocusDirection::Previous } else { egui::FocusDirection::Next }));
                }
                egui::Event::Key { key, pressed, modifiers, .. } => {
                    let held = modifiers.ctrl || modifiers.alt;
                    if let Some(name) = key_name(key, held) {
                        if pressed {
                            self.web.since_press = None;
                        }
                        self.web.tell(&Command::Key(Key { name, down: pressed, ctrl: modifiers.ctrl, shift: modifiers.shift, alt: modifiers.alt }));
                    }
                }
                _ => {}
            }
        }
    }

    /// After everything has been drawn: a page nobody can see is not kept busy.
    pub fn web_rest(&mut self) {
        if !std::mem::take(&mut self.web.wanted) && self.web.shown.is_some() {
            self.web.focus(false);
            self.web.tell(&Command::Hide);
            self.web.shown = None;
        }
    }

    /// Lists, questions and requests for files, which pages can't open themselves.
    pub fn web_boxes(&mut self, ctx: &Context) {
        let look = self.look;
        let frame = || egui::Frame::new().fill(look.surface).stroke(egui::Stroke::new(5.0, look.ink)).corner_radius(18).inner_margin(30);
        let show = |ui: egui::Id, add: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Modal::new(ui).frame(frame()).backdrop_color(egui::Color32::from_black_alpha(170)).show(ctx, |ui| {
                ui.set_width(620.0);
                add(ui);
            }).should_close()
        };
        if let Some(list) = self.web.list.clone() {
            let mut picked = None;
            let new = just_opened(ctx, "page list");
            let begin = list.iter().position(|item| item.on && item.chosen).or_else(|| list.iter().position(|item| item.on));
            let left = show(egui::Id::unique("page list"), &mut |ui| {
                widgets::ink(ui, &look, "Choose one", 26.0, true);
                egui::ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                    for (index, item) in list.iter().enumerate() {
                        if !item.on {
                            widgets::ink(ui, &look, &item.name, 18.0, true);
                        } else {
                            let shown = widgets::choice(ui, &look, &item.name, "", item.chosen, true);
                            // So that the arrow keys and Enter work at once.
                            if new && begin == Some(index) {
                                shown.request_focus();
                            }
                            if shown.clicked() {
                                picked = Some(Some(index as u32));
                            }
                        }
                    }
                });
                if widgets::button(ui, &look, None, "Leave it as it is", Style::Outline).clicked() {
                    picked = Some(None);
                }
            });
            if let Some(choice) = picked.or(left.then_some(None)) {
                self.web.list = None;
                self.web.tell(&Command::Pick(choice));
            }
        }
        if let Some((kind, text, mut typed)) = self.web.question.clone() {
            let mut answer = None;
            let new = just_opened(ctx, "page question");
            let left = show(egui::Id::unique("page question"), &mut |ui| {
                let title = if kind == Question::Leave { "Leave this page?" } else { "The website says" };
                widgets::ink(ui, &look, title, 26.0, true);
                let text = if kind == Question::Leave { "Something you typed on it may not be saved." } else { &text };
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| widgets::ink(ui, &look, text, 20.0, false));
                if kind == Question::Type {
                    let field = widgets::wording(ui, &look, "Your answer", &mut typed, 560.0, false);
                    if new {
                        field.request_focus();
                    } else if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        answer = Some(true);
                    }
                }
                let (yes, no) = match kind {
                    Question::Tell => ("OK", None),
                    Question::YesOrNo => ("OK, yes", Some("Cancel")),
                    Question::Type => ("Send", Some("Cancel")),
                    Question::Leave => ("Leave the page", Some("Stay on it")),
                };
                let agree = widgets::button(ui, &look, None, yes, Style::Main);
                let refuse = no.map(|no| widgets::button(ui, &look, None, no, Style::Outline));
                // The keyboard begins on the answer that changes nothing.
                if new && kind != Question::Type {
                    refuse.as_ref().unwrap_or(&agree).request_focus();
                }
                if agree.clicked() {
                    answer = Some(true);
                }
                if refuse.is_some_and(|refuse| refuse.clicked()) {
                    answer = Some(false);
                }
            });
            match answer.or(left.then_some(false)) {
                Some(yes) => {
                    self.web.question = None;
                    self.web.tell(&Command::Reply { yes, text: typed });
                }
                None => self.web.question = Some((kind, text, typed)),
            }
        }
        if let Some((many, mut search)) = self.web.wants_files.clone() {
            let find = search.to_lowercase();
            let files: Vec<_> = self.files.iter().filter(|item| item.name.to_lowercase().contains(&find)).take(30).cloned().collect();
            let mut answer = None;
            let new = just_opened(ctx, "page files");
            let left = show(egui::Id::unique("page files"), &mut |ui| {
                widgets::ink(ui, &look, "The website asks for a file", 26.0, true);
                widgets::ink(ui, &look, "Only send files to people and websites that you trust.", 20.0, false);
                let field = widgets::field(ui, &look, "Type a word from its name", &mut search, 560.0, false);
                if new {
                    field.request_focus();
                }
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for item in &files {
                        let about = format!("{} in {}", item.kind.name(), item.folder);
                        if widgets::row(ui, &look, crate::pages::devices::kind_icon(Some(item.kind)), &item.name, &about, "Send").clicked() {
                            answer = Some(vec![item.path.clone()]);
                        }
                    }
                });
                if widgets::button(ui, &look, None, "Don't send anything", Style::Outline).clicked() {
                    answer = Some(Vec::new());
                }
            });
            match answer.or(left.then(Vec::new)) {
                Some(files) => {
                    self.web.wants_files = None;
                    self.web.tell(&Command::GiveFiles(files));
                }
                None => self.web.wants_files = Some((many, search)),
            }
        }
    }

    /// Asks for the page as it would be printed.
    pub fn print_web(&mut self, tab: Tab) {
        let path = self.scratch.join("web page.pdf");
        self.web.tell(&Command::SavePdf { tab, path });
        self.say("I am getting the page ready to print.");
    }

    fn print_page(&mut self, path: &std::path::Path, ok: bool, ctx: &Context) {
        if !ok {
            return self.say("I could not get this page ready to print.");
        }
        let (title, site) = self.web.page().map(|page| (page.title.clone(), host(&page.address).unwrap_or_default().to_owned())).unwrap_or_default();
        self.print(crate::widgets::Icon::Globe, format!("Internet, {site}"), &title, companion_paper::Source::Pdf(path.into()), ctx);
    }

    // ---- Passwords --------------------------------------------------------

    /// Returns false when the PIN is needed first.
    pub fn open_logins(&mut self) -> bool {
        if self.web.logins.is_none() {
            self.web.logins = self.vault.load::<Logins>("passwords").map(|(logins, _)| logins);
        }
        self.web.logins.is_some()
    }

    pub fn save_logins(&mut self) -> bool {
        let Some(logins) = &self.web.logins else { return false };
        let saved = self.vault.save("passwords", logins).is_ok();
        if !saved {
            self.say("I could not save that. The disk may be full.");
        }
        saved
    }

    pub fn keep_offer(&mut self) {
        if !self.open_logins() {
            self.web.view = View::Unlock;
            return;
        }
        if let (Some(login), Some(logins)) = (self.web.offer.take(), &mut self.web.logins) {
            let site = login.host.clone();
            logins.keep(login);
            if self.save_logins() {
                self.say(format!("I will remember your password for {site}."));
            }
        }
        self.web.view = View::Pages;
    }

    pub fn fill_password(&mut self) {
        if !self.open_logins() {
            self.web.view = View::Unlock;
            return;
        }
        let Some((tab, site)) = self.web.page().and_then(|page| Some((page.tab, host(&page.address)?.to_owned()))) else { return };
        let login = self.web.logins.as_ref().and_then(|logins| logins.for_host(&site).next().cloned());
        self.web.view = View::Pages;
        match login {
            Some(login) => {
                self.web.tell(&Command::Fill { tab, host: login.host, user: login.user, password: login.password });
                self.say("I have filled in your password. Check the page, then press its own sign-in button.");
            }
            None => self.say("I don't have a password for this website yet. Sign in once, and I will offer to remember it."),
        }
    }
}

/// Whether a box opened a moment ago. It takes a few passes before what is in a
/// new box can be given the keyboard.
fn just_opened(ctx: &Context, name: &str) -> bool {
    let (id, now) = (egui::Id::unique(("opened", name)), ctx.cumulative_pass_nr());
    ctx.data_mut(|data| {
        let (opened, last) = data.get_temp::<(u64, u64)>(id).filter(|(_, last)| last + 2 >= now).unwrap_or((now, now));
        data.insert_temp(id, (opened, last.max(now)));
        now < opened + 4
    })
}
