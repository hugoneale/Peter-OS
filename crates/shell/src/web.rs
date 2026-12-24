//! SafeSerf from the main screen's side: starting the browser, its tabs, and
//! where on the screen the page goes.

use crate::app::App;
use companion_core::browse::{Command, CookieQuestion, Cookies, Event, FIRST_TAB, Favourites, Login, Logins, Tab, host};
use eframe::egui::{self, Context, Rect, ViewportCommand};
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
    /// This page has asked for a password, so what it shows may be private.
    pub private: bool,
    pub warning: Option<String>,
    pub cookies: Option<CookieQuestion>,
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
    /// The PIN is needed before a password can be filled in or kept.
    Unlock,
}

struct Running {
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

pub struct Web {
    folder: PathBuf,
    downloads: PathBuf,
    /// The main window, so the page can stay attached to it.
    parent: u64,
    running: Option<Running>,
    faults: Vec<Instant>,
    pub pages: Vec<Page>,
    pub current: Option<Tab>,
    next: Tab,
    pub view: View,
    pub favourites: Favourites,
    pub logins: Option<Logins>,
    /// A sign-in that was just typed, waiting for a yes or no.
    pub offer: Option<Login>,
    pub notice: Option<String>,
    pub typed: String,
    pub editing: bool,
    pub popup: Option<Popup>,
    pub focused: bool,
    cookies: Cookies,
    pub large: bool,
    /// A question about the page, while the box for one is open.
    pub asking: Option<String>,
    /// Where this frame wants the page, and where it is now.
    wanted: Option<(Tab, Rect)>,
    shown: Option<Command>,
}

impl Web {
    pub fn new(folder: PathBuf, downloads: PathBuf, parent: u64, favourites: Favourites, cookies: Cookies) -> Self {
        Self {
            cookies,
            folder,
            downloads,
            parent,
            running: None,
            faults: Vec::new(),
            pages: Vec::new(),
            current: None,
            next: FIRST_TAB,
            view: View::Pages,
            favourites,
            logins: None,
            offer: None,
            notice: None,
            typed: String::new(),
            editing: false,
            popup: None,
            focused: false,
            large: false,
            asking: None,
            wanted: None,
            shown: None,
        }
    }

    fn program() -> Option<PathBuf> {
        let here = std::env::current_exe().ok()?;
        let beside = here.with_file_name("companion-safeserf");
        [beside, "/usr/libexec/companion-desktop/companion-safeserf".into()].into_iter().find(|path| path.is_file())
    }

    /// The tests must not open real windows.
    pub fn is_possible(&self) -> bool {
        cfg!(all(target_os = "linux", not(test))) && self.parent != 0 && self.faults.len() < 3 && (self.running.is_some() || Self::program().is_some())
    }

    fn start(&mut self, ctx: &Context) -> bool {
        if self.running.is_some() {
            return true;
        }
        if !self.is_possible() {
            return false;
        }
        let Some(program) = Self::program() else { return false };
        let mut command = std::process::Command::new(program);
        command.arg(&self.folder).arg(&self.downloads).arg(self.parent.to_string()).env("GDK_BACKEND", "x11");
        if !self.faults.is_empty() {
            // Some graphics drivers cannot share pictures between programs.
            command.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        let Ok(mut child) = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return false };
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
        self.running = Some(Running { child, commands, events });
        self.shown = None;
        self.tell(&Command::Cookies(self.cookies));
        true
    }

    pub fn set_cookies(&mut self, cookies: Cookies) {
        self.cookies = cookies;
        self.tell(&Command::Cookies(cookies));
    }

    pub fn tell(&mut self, command: &Command) {
        if let Some(running) = &mut self.running {
            let line = serde_json::to_string(command).unwrap_or_default();
            let _ = writeln!(running.commands, "{line}").and_then(|()| running.commands.flush());
        }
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

    /// Asks for the page to fill this part of the screen, for this frame.
    pub fn place(&mut self, tab: Tab, rect: Rect) {
        self.wanted = Some((tab, rect));
    }
}

impl Drop for Web {
    fn drop(&mut self) {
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
        loop {
            let Some(running) = &mut self.web.running else { return };
            match running.events.try_recv() {
                Ok(event) => self.web_event(event, ctx),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    let _ = running.child.kill();
                    let _ = running.child.wait();
                    self.web_stopped(ctx);
                }
            }
        }
    }

    /// The browser has failed. The desktop carries on, and the pages come back.
    fn web_stopped(&mut self, ctx: &Context) {
        self.web.running = None;
        self.web.focused = false;
        self.web.popup = None;
        self.page_read(None);
        self.web.faults.retain(|at| at.elapsed() < Duration::from_secs(300));
        self.web.faults.push(Instant::now());
        let old = std::mem::take(&mut self.web.pages);
        self.web.current = None;
        if self.web.is_possible() {
            for page in old.iter().filter(|page| !page.address.is_empty()) {
                self.web.open(&page.address, true, false, ctx);
            }
            self.say("SafeSerf had a problem and has started again. Your pages are coming back.");
        } else {
            self.say("SafeSerf keeps having a problem, so web pages will open in your usual browser for now.");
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
                (page.address, page.title, page.loading, page.back, page.forward) = (address, title, loading, back, forward);
            }
            Event::PasswordBox { tab, there } => {
                if let Some(page) = self.web.get(tab) {
                    page.password_box = there;
                    page.private |= there;
                }
            }
            Event::SignedIn { tab, login } => {
                let popup = self.web.popup.as_ref().is_some_and(|popup| popup.tab == tab);
                let known = self.web.logins.as_ref().is_some_and(|logins| logins.0.contains(&login));
                if !popup && !self.settings.signed_in.contains(&login.host) {
                    self.settings.signed_in.push(login.host.clone());
                    self.settings_changed(ctx);
                }
                if !popup && !known && !self.settings.never_save.contains(&login.host) {
                    self.web.offer = Some(login);
                }
            }
            Event::Stopped { tab, address, why, can_accept } => {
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
            Event::Focus(on) => self.web.focused = on,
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
        if self.web.start(ctx) {
            self.web.tell(&Command::ForgetEverything);
            self.settings.signed_in.clear();
            self.settings_changed(ctx);
            for tab in self.web.pages.iter().map(|page| page.tab).collect::<Vec<_>>() {
                self.web.close_tab(tab);
            }
            self.say("I have forgotten where you have been.");
        } else {
            self.say("There is nothing to forget. Pages have been opening in your usual browser.");
        }
    }

    /// Moves the real page to where this frame left room for it.
    pub fn place_web(&mut self, ctx: &Context) {
        let wanted = self.web.wanted.take().filter(|_| self.dialog.is_none());
        let command = match wanted {
            None => Command::Hide,
            Some((tab, rect)) => {
                let scale = ctx.pixels_per_point();
                let corner = ctx.input(|i| i.viewport().inner_rect).map_or(egui::Vec2::ZERO, |inner| inner.min.to_vec2());
                let at = (rect.min + corner).to_vec2() * scale;
                let size = rect.size() * scale;
                Command::Show {
                    tab,
                    x: at.x.round() as i32,
                    y: at.y.round() as i32,
                    width: size.x.round() as i32,
                    height: size.y.round() as i32,
                    // Halfway between the size of everything else here and what the
                    // website expects, so that its buttons still fit on the screen.
                    zoom: f64::from(scale.sqrt().max(scale * 0.8) * self.look.scale.sqrt() * self.settings.web_size),
                }
            }
        };
        if self.web.running.is_none() || self.web.shown.as_ref() == Some(&command) {
            return;
        }
        let was_showing = matches!(self.web.shown, Some(Command::Show { .. }));
        self.web.tell(&command);
        if command == Command::Hide && was_showing {
            // The keyboard comes back to this window.
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            self.web.focused = false;
        }
        self.web.shown = Some(command);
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
