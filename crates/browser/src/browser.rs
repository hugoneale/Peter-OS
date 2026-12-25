use crate::{checks, hands::{self, Held}, unseen};
use base64::{Engine, engine::general_purpose::STANDARD};
use companion_core::{
    browse::{Choice, Command, CookieQuestion, Cookies, Cursor, Event, FIRST_PAGE_TAB, Key, Login, Mouse, PageColours, PageBox, Part, Question, RobotCheck, Tab, host},
    details::Form,
    files::Kind,
    safety,
};
use gtk::{cairo, gdk, gio, glib, glib::prelude::*, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io::{BufRead, Write},
    path::{Path, PathBuf},
    rc::Rc,
};
use webkit2gtk::{
    CacheModel, CookieAcceptPolicy, HardwareAccelerationPolicy, FileChooserRequest, LoadEvent, NavigationPolicyDecision, OptionMenu, PolicyDecision, PolicyDecisionType, PrintOperation,
    ResponsePolicyDecision, ScriptDialog, ScriptDialogType, SnapshotOptions, SnapshotRegion, UserContentInjectedFrames,
    UserContentManager, UserScript, UserScriptInjectionTime, UserStyleLevel, UserStyleSheet, WebContext, WebView, WebsiteDataManager, WebsiteDataTypes,
    CookieManagerExt, DownloadExt, FileChooserRequestExt, OptionMenuExt, NavigationPolicyDecisionExt, PermissionRequestExt, PolicyDecisionExt, PrintOperationExt,
    ResponsePolicyDecisionExt, SettingsExt, URIRequestExt, URIResponseExt, UserContentManagerExt, WebContextExt, WebViewExt,
    WebsiteDataManagerExt, WebsiteDataManagerExtManual,
};

/// The name of the private space our script runs in.
const APART: &str = "companion";
const MOST_TABS: usize = 12;
/// How many pictures of a page may be on their way to the screen at once.
const PICTURES: u32 = 2;

struct Browser {
    window: gtk::Window,
    shown: Cell<Tab>,
    size: Cell<(u32, u32)>,
    held: Cell<Held>,
    cursor: Cell<Cursor>,
    /// The file that the pictures of the page go into.
    canvas: std::fs::File,
    /// Something has changed since the last picture.
    changed: Cell<bool>,
    /// A picture is about to be taken.
    drawing: Cell<bool>,
    /// How many pictures the main screen has not taken yet, and where in the
    /// file the next one goes. One is drawn while the last is being shown.
    waiting: Cell<u32>,
    place: Cell<u32>,
    /// The part of the last picture that was sent, kept so that its memory is used again.
    sent: RefCell<Vec<u8>>,
    /// What the shared file holds now, and its size.
    drawn: RefCell<(Vec<u8>, (u32, u32))>,
    /// The page whose parts are wanted.
    watched: Cell<Option<Tab>>,
    looks: Cell<(PageColours, u32)>,
    list: RefCell<Option<OptionMenu>>,
    files: RefCell<Option<FileChooserRequest>>,
    question: RefCell<Option<ScriptDialog>>,
    stack: gtk::Stack,
    context: WebContext,
    pages: RefCell<HashMap<Tab, WebView>>,
    next: Cell<Tab>,
    /// Sites the user has chosen to open after a warning, until SafeSerf closes.
    accepted: RefCell<HashSet<String>>,
    /// Protected addresses that were tried in place of plain ones.
    tried: Rc<RefCell<HashMap<String, String>>>,
    watching: Cell<bool>,
    cookies: Cell<Cookies>,
    /// Websites whose robot checks may keep cookies, because the user said so.
    checks: RefCell<Vec<String>>,
    /// Takes cookies away from everybody but the checks. Nothing is allowed before it is ready.
    rule: RefCell<Option<checks::Rule>>,
    /// Cookies of other websites are getting through to that rule now.
    allowing: Cell<bool>,
    downloads: PathBuf,
}

thread_local! {
    static BROWSER: RefCell<Option<Rc<Browser>>> = const { RefCell::new(None) };
}

fn tell(event: &Event) {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(event).unwrap_or_default();
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        gtk::main_quit();
    }
}

/// Arguments: the data folder, the downloads folder, and the file for pictures.
pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, downloads, canvas, rest @ ..] = &args[..] else {
        eprintln!("This is part of Companion Desktop, and is started by it.");
        return;
    };
    if gtk::init().is_err() {
        return;
    }
    let Ok(canvas) = std::fs::OpenOptions::new().write(true).open(canvas) else { return };
    let browser = Rc::new(Browser::new(Path::new(data), downloads.into(), canvas, !rest.iter().any(|a| a == "--without-sandbox")));
    browser.start(Path::new(data));
    BROWSER.with(|slot| *slot.borrow_mut() = Some(browser));
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(command) = serde_json::from_str::<Command>(&line) {
                glib::idle_add_once(move || {
                    if let Some(browser) = BROWSER.with(|slot| slot.borrow().clone()) {
                        browser.obey(command);
                    }
                });
            }
        }
        // The main screen has closed, so this must too.
        glib::idle_add_once(gtk::main_quit);
    });
    gtk::main();
}

impl Browser {
    fn new(data: &Path, downloads: PathBuf, canvas: std::fs::File, sandbox: bool) -> Self {
        let folder = |name: &str| data.join(name).to_string_lossy().into_owned();
        let manager = WebsiteDataManager::builder().base_data_directory(folder("site-data")).base_cache_directory(folder("cache")).build();
        // Stops advertisers following somebody from one site to another.
        manager.set_itp_enabled(true);
        let context = WebContext::with_website_data_manager(&manager);
        context.set_cache_model(CacheModel::WebBrowser);
        context.set_sandbox_enabled(sandbox);
        context.set_spell_checking_enabled(true);
        context.set_spell_checking_languages(&["en_GB"]);
        if let Some(cookies) = context.cookie_manager() {
            cookies.set_accept_policy(CookieAcceptPolicy::NoThirdParty);
            cookies.set_persistent_storage(&folder("cookies.sqlite"), webkit2gtk::CookiePersistentStorage::Sqlite);
        }
        let window = unseen::window();
        let stack = gtk::Stack::new();
        window.add(&stack);
        Self {
            window,
            shown: Cell::new(0),
            size: Cell::new((800, 600)),
            held: Cell::default(),
            cursor: Cell::default(),
            canvas,
            changed: Cell::new(false),
            drawing: Cell::new(false),
            waiting: Cell::new(0),
            place: Cell::new(0),
            sent: RefCell::default(),
            drawn: RefCell::default(),
            watched: Cell::new(None),
            looks: Cell::default(),
            list: RefCell::default(),
            files: RefCell::default(),
            question: RefCell::default(),
            stack,
            context,
            pages: RefCell::default(),
            next: Cell::new(FIRST_PAGE_TAB),
            accepted: RefCell::default(),
            tried: Rc::default(),
            watching: Cell::new(false),
            cookies: Cell::default(),
            checks: RefCell::default(),
            rule: RefCell::default(),
            allowing: Cell::new(false),
            downloads,
        }
    }

    fn start(self: &Rc<Self>, data: &Path) {
        let browser = Rc::downgrade(self);
        checks::make(&data.join("rules"), move |rule| {
            let Some(browser) = browser.upgrade() else { return };
            for view in browser.pages.borrow().values() {
                if let Some(scripts) = view.user_content_manager() {
                    rule.add_to(&scripts);
                }
            }
            *browser.rule.borrow_mut() = Some(rule);
            browser.mind_cookies();
        });
        // The page's window is never on the screen, and some parts of GTK ask the
        // screen about it. By default an answer of "no such window" would stop the
        // program. SAFETY: called once, after GTK has started.
        unsafe { gdk::ffi::gdk_error_trap_push() };
        self.window.show_all();
        let browser = Rc::downgrade(self);
        self.window.connect_damage_event(move |_, _| {
            if let Some(browser) = browser.upgrade() {
                browser.has_changed();
            }
            false
        });
        let browser = Rc::downgrade(self);
        self.context.connect_download_started(move |_, download| {
            let Some(browser) = browser.upgrade() else { return };
            let folder = browser.downloads.clone();
            let refused = Rc::new(Cell::new(false));
            let (stopped, name) = (refused.clone(), Rc::new(RefCell::new(String::new())));
            let saved_as = name.clone();
            download.connect_decide_destination(move |download, suggested| {
                let Some(path) = place_for(&folder, suggested) else {
                    stopped.set(true);
                    let name = if suggested.is_empty() { "this file" } else { suggested };
                    tell(&Event::NotSaved { name: name.to_owned() });
                    download.cancel();
                    return true;
                };
                *saved_as.borrow_mut() = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                download.set_destination(&gio::File::for_path(&path).uri());
                true
            });
            download.connect_failed({
                let (refused, name) = (refused.clone(), name.clone());
                move |_, _| {
                    if !refused.replace(true) && !name.borrow().is_empty() {
                        tell(&Event::NotSaved { name: name.borrow().clone() });
                    }
                }
            });
            download.connect_finished(move |_| {
                if !refused.get() {
                    tell(&Event::Saved { name: name.borrow().clone() });
                }
            });
        });
        let browser = Rc::downgrade(self);
        gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).connect_owner_change(move |clipboard, _| {
            if browser.upgrade().is_some_and(|browser| browser.watching.get()) {
                clipboard.request_text(|_, text| {
                    if let Some(text) = text.filter(|text| text.len() < 400) {
                        tell(&Event::Copied(text.to_owned()));
                    }
                });
            }
        });
    }

    fn view(&self, tab: Tab) -> Option<WebView> {
        self.pages.borrow().get(&tab).cloned()
    }

    fn obey(self: &Rc<Self>, command: Command) {
        match command {
            Command::Open { tab, address, accepted } => {
                if accepted {
                    self.accepted.borrow_mut().extend(host(&address).map(str::to_owned));
                }
                let view = self.view(tab).unwrap_or_else(|| self.add(tab, None));
                view.load_uri(&address);
            }
            Command::Show { tab, width, height, zoom } => {
                let Some(view) = self.view(tab) else { return };
                self.shown.set(tab);
                self.mind_cookies();
                view.set_zoom_level(zoom);
                self.stack.show();
                self.stack.set_visible_child(&view);
                self.size.set((width.max(1), height.max(1)));
                // The first picture of another page is always sent.
                self.drawn.borrow_mut().1 = (0, 0);
                self.window.set_default_size(width as i32, height as i32);
                self.window.resize(width as i32, height as i32);
                self.stack.set_size_request(width as i32, height as i32);
                self.has_changed();
            }
            Command::Hide => {
                self.shown.set(0);
                self.mind_cookies();
                // Pages stop moving, so that they do not slow down the other screens.
                self.stack.hide();
            }
            Command::AllowChecks(sites) => {
                *self.checks.borrow_mut() = sites;
                self.mind_cookies();
            }
            Command::Taken => {
                self.waiting.set(self.waiting.get().saturating_sub(1));
                if self.changed.get() {
                    self.has_changed();
                }
            }
            Command::Mouse { x, y, what } => {
                let Some(view) = self.view(self.shown.get()) else { return };
                match what {
                    Mouse::Wheel { .. } => glides(&view, false),
                    Mouse::Press => glides(&view, true),
                    _ => {}
                }
                let mut held = self.held.get();
                hands::mouse(&view, &mut held, x, y, what);
                self.held.set(held);
                // The page answers a moment later.
                let browser = Rc::downgrade(self);
                glib::timeout_add_local_once(std::time::Duration::from_millis(40), move || {
                    let Some(browser) = browser.upgrade() else { return };
                    let cursor = hands::cursor(&view);
                    if browser.cursor.replace(cursor) != cursor {
                        tell(&Event::Cursor(cursor));
                    }
                });
            }
            Command::Key(key) => drop(self.view(self.shown.get()).map(|view| {
                glides(&view, true);
                hands::key(&view, &key);
            })),
            Command::Type(text) => drop(self.view(self.shown.get()).map(|view| hands::typed(&view, &text))),
            Command::Edit(what) => drop(self.view(self.shown.get()).map(|view| view.execute_editing_command(&what))),
            Command::Focus(on) => drop(self.view(self.shown.get()).map(|view| hands::focus(&self.window, &view, on))),
            Command::Pick(choice) => {
                if let Some(list) = self.list.take() {
                    match choice {
                        Some(index) => list.activate_item(index),
                        None => list.close(),
                    }
                }
            }
            Command::GiveFiles(files) => {
                if let Some(request) = self.files.take() {
                    let files: Vec<_> = files.iter().map(|file| file.to_string_lossy()).collect();
                    if files.is_empty() { request.cancel() } else { request.select_files(&files.iter().map(|file| &**file).collect::<Vec<_>>()) }
                }
            }
            Command::Reply { yes, text } => {
                if let Some(question) = self.question.take() {
                    match question.dialog_type() {
                        ScriptDialogType::Prompt if yes => question.prompt_set_text(&text),
                        ScriptDialogType::Confirm | ScriptDialogType::BeforeUnloadConfirm => question.confirm_set_confirmed(yes),
                        _ => {}
                    }
                    question.close();
                }
            }
            Command::SavePdf { tab, path } => self.save_pdf(tab, path),
            Command::Close { tab } => self.close(tab),
            Command::Back { tab } => drop(self.view(tab).map(|view| view.go_back())),
            Command::Forward { tab } => drop(self.view(tab).map(|view| view.go_forward())),
            Command::Reload { tab } => drop(self.view(tab).map(|view| view.reload())),
            Command::Fill { tab, host, user, password } => {
                let Some(view) = self.view(tab) else { return };
                let details = [host, user, password].map(|text| serde_json::Value::from(text).to_string()).join(",");
                view.evaluate_javascript(&format!("companionFill({details})"), Some(APART), None, gio::Cancellable::NONE, |_| {});
            }
            Command::FillForm { tab, host, answers, password } => {
                let Some(view) = self.view(tab) else { return };
                let answers: serde_json::Map<_, _> = answers.into_iter().filter_map(|(ask, text)| Some((serde_json::to_value(ask).ok()?.as_str()?.to_owned(), text.into()))).collect();
                let host = serde_json::Value::String(host);
                self.ask(&view, &format!("companionFillForm({host}, {}, {})", serde_json::Value::Object(answers), serde_json::Value::from(password)));
            }
            Command::ReadText { tab } => match self.view(tab) {
                Some(view) => read(&view, move |text| tell(&Event::Text { tab, text })),
                None => tell(&Event::Text { tab, text: String::new() }),
            },
            Command::Watch(tab) => {
                self.watched.set(tab);
                for (tab, view) in self.pages.borrow().iter() {
                    self.watch(*tab, view);
                }
            }
            Command::Reach { tab, part } => drop(self.view(tab).map(|view| self.ask(&view, &format!("companionReach({part})")))),
            Command::Use { tab, part } => drop(self.view(tab).map(|view| self.use_part(&view, part))),
            Command::Put { tab, part, text, enter } => {
                let text = serde_json::Value::String(text);
                if let Some(view) = self.view(tab) {
                    self.press_after(&view, &format!("companionPut({part}, {text}, {enter})"));
                }
            }
            Command::Looks { colours, smallest } => {
                self.looks.set((colours, smallest));
                for view in self.pages.borrow().values() {
                    self.colour(view);
                }
            }
            Command::TakePicture { tab } => match self.view(tab) {
                Some(view) => view.snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, gio::Cancellable::NONE, move |picture| {
                    let jpeg = picture.ok().and_then(jpeg).map(|jpeg| STANDARD.encode(jpeg));
                    tell(&Event::Picture { tab, jpeg });
                }),
                None => tell(&Event::Picture { tab, jpeg: None }),
            },
            Command::Cookies(rule) => {
                self.cookies.set(rule);
                for view in self.pages.borrow().values() {
                    self.answer_cookies(view);
                }
            }
            Command::AnswerCookies { tab, yes } => {
                if let Some(view) = self.view(tab) {
                    let answer = if yes { "yes" } else { "no" };
                    view.evaluate_javascript(&format!("companionAnswer('{answer}')"), Some(APART), None, gio::Cancellable::NONE, |_| {});
                }
            }
            Command::WatchCopying(on) => self.watching.set(on),
            Command::ClearCopied => gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(""),
            Command::ForgetEverything => {
                if let Some(manager) = self.context.website_data_manager() {
                    manager.clear(WebsiteDataTypes::ALL, glib::TimeSpan::from_seconds(0), gio::Cancellable::NONE, |_| {});
                }
            }
        }
    }

    /// Draws the page once everything that is happening now has finished.
    fn has_changed(self: &Rc<Self>) {
        self.changed.set(true);
        if self.waiting.get() >= PICTURES || self.drawing.replace(true) {
            return;
        }
        let browser = Rc::downgrade(self);
        // GTK does its own drawing before anything of this priority.
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            if let Some(browser) = browser.upgrade() {
                browser.drawing.set(false);
                browser.draw();
            }
            glib::ControlFlow::Break
        });
    }

    fn draw(&self) {
        let (width, height) = self.size.get();
        let whole = self.drawn.borrow().1 != (width, height);
        // A picture of another size would be written over the ones still to be taken.
        let most = if whole { 1 } else { PICTURES };
        if self.waiting.get() >= most || !self.changed.replace(false) || self.shown.get() == 0 {
            return;
        }
        if self.window.allocated_width() != width as i32 || self.window.allocated_height() != height as i32 {
            // Still changing size. Another picture follows when it has.
            return;
        }
        let Some(surface) = unseen::picture(&self.window) else { return };
        let big_enough = |picture: &cairo::ImageSurface| picture.width() >= width as i32 && picture.height() >= height as i32;
        match cairo::ImageSurface::try_from(surface) {
            // The page is in this program's own memory, so it is read where it is.
            Ok(picture) if big_enough(&picture) => {
                let row = picture.stride() as usize;
                let _ = picture.with_data(|data| self.send(data, row, whole));
            }
            Ok(_) => {}
            Err(surface) => {
                let Ok(mut picture) = cairo::ImageSurface::create(cairo::Format::Rgb24, width as i32, height as i32) else { return };
                let painted = cairo::Context::new(&picture).and_then(|context| {
                    context.set_source_surface(&surface, 0.0, 0.0)?;
                    context.paint()
                });
                let row = picture.stride() as usize;
                if let (Ok(()), Ok(data)) = (painted, picture.data()) {
                    self.send(&data, row, whole);
                }
            }
        }
    }

    /// Only the rows that are different are sent. Most changes are small, such as
    /// one letter being typed.
    fn send(&self, data: &[u8], row: usize, whole: bool) {
        let (width, height) = self.size.get();
        let line = width as usize * 4;
        let mut drawn = self.drawn.borrow_mut();
        if whole {
            *drawn = (vec![0; line * height as usize], (width, height));
        }
        let old = &mut drawn.0;
        let differs = |y: &usize| data[y * row..y * row + line] != old[y * line..(y + 1) * line];
        let (top, bottom) = if whole {
            (0, height as usize)
        } else {
            let Some(top) = (0..height as usize).find(differs) else { return };
            (top, (top..height as usize).rfind(differs).unwrap_or(top) + 1)
        };
        let mut pixels = self.sent.borrow_mut();
        pixels.resize((bottom - top) * line, 0);
        for (y, out) in (top..bottom).zip(pixels.chunks_exact_mut(line)) {
            let new = &data[y * row..y * row + line];
            old[y * line..(y + 1) * line].copy_from_slice(new);
            for (out, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(new.as_chunks::<4>().0) {
                // From blue, green, red to red, green, blue, several at a time.
                let p = u32::from_le_bytes(*p);
                *out = (0xff00_0000 | (p >> 16 & 0xff) | (p & 0xff00) | (p & 0xff) << 16).to_le_bytes();
            }
        }
        // Nothing is written where the last one is still being read.
        use std::os::unix::fs::FileExt;
        let place = self.place.get();
        if self.canvas.write_all_at(&pixels, (place as usize * height as usize * line + top * line) as u64).is_ok() {
            self.waiting.set(self.waiting.get() + 1);
            self.place.set((place + 1) % PICTURES);
            tell(&Event::Frame { tab: self.shown.get(), top: top as u32, bottom: bottom as u32, width, height, whole, place });
        } else {
            drawn.1 = (0, 0);
        }
    }

    fn ask(&self, view: &WebView, script: &str) {
        view.evaluate_javascript(script, Some(APART), None, gio::Cancellable::NONE, |_| {});
    }

    fn watch(&self, tab: Tab, view: &WebView) {
        self.ask(view, &format!("window.companionWatch?.({})", self.watched.get() == Some(tab)));
    }

    /// Presses a part the way a person at a keyboard would, so that the page
    /// treats it as a real press.
    fn use_part(self: &Rc<Self>, view: &WebView, part: u32) {
        hands::focus(&self.window, view, true);
        self.press_after(view, &format!("companionUse({part})"));
    }

    /// Runs something on the page, which answers with the key to press then.
    fn press_after(&self, view: &WebView, script: &str) {
        let pressed = view.clone();
        view.evaluate_javascript(script, Some(APART), None, gio::Cancellable::NONE, move |answer| {
            let name = match answer.map(|value| value.to_string()).unwrap_or_default().as_str() {
                "press" => "Return",
                "tick" => "space",
                _ => return,
            };
            for down in [true, false] {
                hands::key(&pressed, &Key { name: name.into(), down, ctrl: false, shift: false, alt: false });
            }
        });
    }

    fn colour(&self, view: &WebView) {
        let (colours, smallest) = self.looks.get();
        if let Some(settings) = WebViewExt::settings(view) {
            settings.set_minimum_font_size(smallest);
        }
        let name = match colours {
            PageColours::AsMade => "",
            PageColours::Stronger => "stronger",
            PageColours::Dark => "dark",
        };
        self.ask(view, &format!("window.companionColours?.('{name}')"));
    }

    fn save_pdf(&self, tab: Tab, path: PathBuf) {
        let failed = |path: &Path| tell(&Event::PdfSaved { tab, path: path.into(), ok: false });
        let Some(view) = self.view(tab) else { return failed(&path) };
        let settings = gtk::PrintSettings::new();
        settings.set_printer("Print to File");
        settings.set("output-file-format", Some("pdf"));
        settings.set("output-uri", Some(&gio::File::for_path(&path).uri()));
        let paper = gtk::PageSetup::new();
        paper.set_paper_size(&gtk::PaperSize::new(Some("iso_a4")));
        let print = PrintOperation::new(&view);
        print.set_print_settings(&settings);
        print.set_page_setup(&paper);
        let bad = Rc::new(Cell::new(false));
        let was_bad = bad.clone();
        print.connect_failed(move |_, _| bad.set(true));
        let keep = RefCell::new(Some(print.clone()));
        print.connect_finished(move |_| {
            tell(&Event::PdfSaved { tab, path: path.clone(), ok: !was_bad.get() });
            // It must last until it has finished.
            keep.take();
        });
        print.print();
    }

    /// Lets a robot check keep its cookies while the user is on a website where
    /// they have allowed it, and at no other time.
    fn mind_cookies(&self) {
        let address = self.view(self.shown.get()).and_then(|view| view.uri()).unwrap_or_default();
        let allow = self.rule.borrow().is_some() && address.starts_with("https://") && host(&address).is_some_and(|site| self.checks.borrow().iter().any(|allowed| allowed == site));
        if self.allowing.replace(allow) == allow {
            return;
        }
        if let Some(manager) = self.context.website_data_manager() {
            manager.set_itp_enabled(!allow);
        }
        if let Some(cookies) = self.context.cookie_manager() {
            cookies.set_accept_policy(if allow { CookieAcceptPolicy::Always } else { CookieAcceptPolicy::NoThirdParty });
        }
    }

    fn answer_cookies(&self, view: &WebView) {
        let rule = match self.cookies.get() {
            Cookies::Essential => "no",
            Cookies::Accept => "yes",
            Cookies::NotChosen | Cookies::AskEachTime => "ask",
        };
        view.evaluate_javascript(&format!("window.companionAnswer?.('{rule}')"), Some(APART), None, gio::Cancellable::NONE, |_| {});
    }

    fn close(&self, tab: Tab) {
        let page = self.pages.borrow_mut().remove(&tab);
        if let Some(page) = page {
            self.stack.remove(&page);
            page.try_close();
            tell(&Event::Closed { tab });
        }
    }

    /// `opener` is the page that asked for this tab. Some sign-in pages only work
    /// if the two can still talk to each other.
    fn add(self: &Rc<Self>, tab: Tab, opener: Option<&WebView>) -> WebView {
        let scripts = UserContentManager::new();
        scripts.add_script(&UserScript::for_world(
            include_str!("page.js"),
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::End,
            APART,
            &[],
            &[],
        ));
        scripts.add_script(&UserScript::for_world(
            include_str!("cookies.js"),
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::End,
            APART,
            &[],
            &[],
        ));
        scripts.add_script(&UserScript::new(include_str!("frames.js"), UserContentInjectedFrames::AllFrames, UserScriptInjectionTime::Start, &[], &[]));
        scripts.add_style_sheet(&UserStyleSheet::new(include_str!("bars.css"), UserContentInjectedFrames::AllFrames, UserStyleLevel::User, &[], &[]));
        scripts.register_script_message_handler_in_world(APART, APART);
        if let Some(rule) = &*self.rule.borrow() {
            rule.add_to(&scripts);
        }
        let mut builder = WebView::builder().user_content_manager(&scripts);
        builder = match opener {
            Some(opener) => builder.related_view(opener),
            None => builder.web_context(&self.context),
        };
        let view = builder.build();
        if let Some(settings) = WebViewExt::settings(&view) {
            settings.set_enable_developer_extras(false);
            // On some computers the graphics card leaves an old picture of the page
            // on the screen, so that it seems not to answer. Drawing it without the
            // card is a little slower and works everywhere.
            if std::env::var_os("SAFESERF_USE_GRAPHICS_CARD").is_none() {
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            }
            settings.set_media_playback_requires_user_gesture(true);
            settings.set_javascript_can_open_windows_automatically(false);
            settings.set_enable_back_forward_navigation_gestures(false);
        }
        scripts.connect_script_message_received(Some(APART), {
            // A tab opened by a page shares these scripts with it, so each message
            // says which tab it is from.
            let browser = Rc::downgrade(self);
            move |_, message| {
                let Some(browser) = browser.upgrade() else { return };
                let text = message.js_value().map(|value| value.to_string()).unwrap_or_default();
                browser.heard(&text);
            }
        });
        let changed = move |view: &WebView| {
            tell(&Event::Changed {
                tab,
                address: view.uri().unwrap_or_default().into(),
                title: view.title().unwrap_or_default().into(),
                loading: view.is_loading(),
                back: view.can_go_back(),
                forward: view.can_go_forward(),
            });
        };
        view.connect_title_notify(changed);
        view.connect_uri_notify(changed);
        let dialogs = Rc::new(Cell::new(0u8));
        let count = dialogs.clone();
        let browser = Rc::downgrade(self);
        view.connect_load_changed(move |view, event| {
            if event == LoadEvent::Committed {
                count.set(0);
                tell(&Event::PasswordBox { tab, there: false });
                tell(&Event::Form { tab, form: None });
                tell(&Event::RobotCheck { tab, check: None });
            }
            changed(view);
            if event == LoadEvent::Started || event == LoadEvent::Redirected {
                if let Some(browser) = browser.upgrade() {
                    browser.check_address(tab, view);
                    browser.mind_cookies();
                }
            }
            if event == LoadEvent::Committed || event == LoadEvent::Finished {
                if let Some(browser) = browser.upgrade() {
                    browser.mind_cookies();
                    browser.answer_cookies(view);
                }
                let name = format!("window.companionTab = {tab}; window.companionLook?.(true)");
                view.evaluate_javascript(&name, Some(APART), None, gio::Cancellable::NONE, |_| {});
                if let Some(browser) = browser.upgrade() {
                    browser.watch(tab, view);
                    browser.colour(view);
                }
            }
            if event == LoadEvent::Finished {
                read(view, move |text| {
                    if let Some(why) = safety::words_warning(&text) {
                        tell(&Event::Warning { tab, why: why.into() });
                    }
                });
            }
        });
        view.connect_is_loading_notify(changed);
        let tried = self.tried.clone();
        view.connect_load_failed(move |_, _, address, error| {
            // Stopping a page on purpose is reported as a failure too.
            let on_purpose = error.matches(webkit2gtk::NetworkError::Cancelled) || error.matches(webkit2gtk::PolicyError::FrameLoadInterruptedByPolicyChange);
            if !on_purpose {
                if let Some(plain) = tried.borrow().get(address) {
                    return not_protected(tab, plain);
                }
                let why = "I could not open this page. The address may be wrong, or the internet may be off.".into();
                tell(&Event::Stopped { tab, address: address.into(), why, can_accept: false });
            }
            true
        });
        view.connect_load_failed_with_tls_errors(move |_, address, _, _| {
            let why = "This website could not prove who it is, so I have not opened it. Please do not type anything private there.".into();
            tell(&Event::Stopped { tab, address: address.into(), why, can_accept: false });
            true
        });
        view.connect_web_process_terminated(move |view, _| {
            let why = "This page stopped working. Press Try again.".into();
            tell(&Event::Stopped { tab, address: view.uri().unwrap_or_default().into(), why, can_accept: false });
        });
        view.connect_permission_request(|_, request| {
            // Pages can't use the microphone, camera, location or notifications.
            request.deny();
            true
        });
        let count = dialogs.clone();
        let browser = Rc::downgrade(self);
        view.connect_script_dialog(move |_, dialog| {
            // A page that keeps opening boxes is trying to trap somebody.
            count.set(count.get().saturating_add(1));
            let kind = match dialog.dialog_type() {
                ScriptDialogType::Confirm => Question::YesOrNo,
                ScriptDialogType::Prompt => Question::Type,
                ScriptDialogType::BeforeUnloadConfirm => Question::Leave,
                _ => Question::Tell,
            };
            let Some(browser) = browser.upgrade().filter(|_| count.get() <= 3 || kind == Question::Leave) else { return true };
            let text = dialog.message().unwrap_or_default().chars().take(600).collect();
            let start = if kind == Question::Type { dialog.prompt_get_default_text().unwrap_or_default().into() } else { String::new() };
            if let Some(before) = browser.question.replace(Some(dialog.clone())) {
                before.close();
            }
            tell(&Event::Question { kind, text, start });
            true
        });
        let browser = Rc::downgrade(self);
        view.connect_show_option_menu(move |_, menu, _, _| {
            let Some(browser) = browser.upgrade() else { return false };
            let items = (0..menu.n_items()).filter_map(|index| menu.item(index)).map(|mut item| Choice {
                name: item.label().unwrap_or_default().into(),
                on: item.is_enabled() && !item.is_group_label(),
                chosen: item.is_selected(),
            });
            tell(&Event::List { items: items.collect() });
            *browser.list.borrow_mut() = Some(menu.clone());
            true
        });
        let browser = Rc::downgrade(self);
        view.connect_run_file_chooser(move |_, request| {
            let Some(browser) = browser.upgrade() else { return false };
            tell(&Event::WantsFiles { many: request.selects_multiple() });
            *browser.files.borrow_mut() = Some(request.clone());
            true
        });
        // Menus of the browser's own would open outside the page.
        view.connect_context_menu(|_, _, _, _| true);
        // The engine would open a window of its own.
        view.connect_print(move |_, _| {
            tell(&Event::WantsPrint { tab });
            true
        });
        let browser = Rc::downgrade(self);
        view.connect_decide_policy(move |_, decision, kind| {
            let Some(browser) = browser.upgrade() else { return false };
            browser.decide(tab, decision, kind)
        });
        let browser = Rc::downgrade(self);
        view.connect_create(move |view, action| {
            let browser = browser.upgrade()?;
            if !action.is_user_gesture() || browser.pages.borrow().len() >= MOST_TABS {
                return None;
            }
            let tab = browser.next.get();
            browser.next.set(tab + 2);
            tell(&Event::NewTab { tab });
            Some(browser.add(tab, Some(view)).upcast())
        });
        let browser = Rc::downgrade(self);
        view.connect_close(move |_| {
            let browser = browser.clone();
            glib::idle_add_local_once(move || {
                if let Some(browser) = browser.upgrade() {
                    browser.close(tab);
                }
            });
        });
        self.stack.add(&view);
        view.show();
        self.pages.borrow_mut().insert(tab, view.clone());
        view
    }

    /// Returns true when the decision has been made here. This is asked about
    /// every frame inside a page as well, so nothing here may stop the whole page.
    fn decide(&self, tab: Tab, decision: &PolicyDecision, kind: PolicyDecisionType) -> bool {
        if kind == PolicyDecisionType::Response {
            let Some(response) = decision.downcast_ref::<ResponsePolicyDecision>() else { return false };
            if response.is_mime_type_supported() {
                return false;
            }
            let whole_page = response.is_main_frame_main_resource();
            let answer = response.response();
            if answer.as_ref().is_some_and(|answer| answer.status_code() >= 400) {
                // An error, not a file.
                decision.ignore();
                if whole_page {
                    let address = answer.and_then(|answer| answer.uri()).unwrap_or_default().into();
                    let why = "I could not open this page. The address may be wrong, or the internet may be off.".into();
                    tell(&Event::Stopped { tab, address, why, can_accept: false });
                }
                return true;
            }
            decision.download();
            return true;
        }
        if kind != PolicyDecisionType::NavigationAction {
            return false;
        }
        let address = decision
            .downcast_ref::<NavigationPolicyDecision>()
            .and_then(|decision| decision.navigation_action())
            .and_then(|action| action.request())
            .and_then(|request| request.uri())
            .unwrap_or_default();
        let scheme = address.split(':').next().unwrap_or_default().to_lowercase();
        let known = ["https", "http", "about", "blob", "data", "javascript"].contains(&scheme.as_str());
        if !known {
            // Such as links that try to start another program.
            decision.ignore();
        }
        !known
    }

    /// The page itself, and not a part of it, has started to open an address.
    fn check_address(self: &Rc<Self>, tab: Tab, view: &WebView) {
        let address: String = view.uri().unwrap_or_default().into();
        let Some(site) = host(&address).map(str::to_owned) else { return };
        if self.accepted.borrow().contains(&site) || is_this_computer(&site) {
            return;
        }
        if address.starts_with("http://") {
            view.stop_loading();
            // Nearly every site has a protected version, so that is tried first.
            let secure = address.replacen("http://", "https://", 1);
            if self.tried.borrow_mut().insert(secure.clone(), address.clone()).is_some() {
                not_protected(tab, &address);
                return;
            }
            let view = view.clone();
            glib::idle_add_local_once(move || view.load_uri(&secure));
        } else if let Some(why) = safety::site_warning(&site) {
            view.stop_loading();
            tell(&Event::Stopped { tab, address, why, can_accept: true });
        }
    }
}

/// Whether the page glides to a new place by itself, as it should for the Page
/// Down key. The main screen has already spread each turn of the wheel over many
/// small steps, and gliding for every one of those makes the page speed up and
/// slow down again and again.
fn glides(view: &WebView, on: bool) {
    if let Some(settings) = WebViewExt::settings(view).filter(|settings| settings.enables_smooth_scrolling() != on) {
        settings.set_enable_smooth_scrolling(on);
    }
}

fn not_protected(tab: Tab, address: &str) -> bool {
    let why = "This website does not protect what you type or read, so other people could see it.".into();
    tell(&Event::Stopped { tab, address: address.into(), why, can_accept: true });
    true
}

fn is_this_computer(site: &str) -> bool {
    let name = site.split(':').next().unwrap_or_default();
    name == "localhost" || name == "127.0.0.1"
}

impl Browser {
    fn heard(&self, text: &str) {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(text) else { return };
        let Some(tab) = message["tab"].as_u64().and_then(|tab| Tab::try_from(tab).ok()) else { return };
        let Some(view) = self.pages.borrow().get(&tab).cloned() else { return };
        if let Some(there) = message["box"].as_bool() {
            return tell(&Event::PasswordBox { tab, there });
        }
        if !message["form"].is_null() {
            let form = serde_json::from_value::<Form>(message["form"].clone()).ok();
            return tell(&Event::Form { tab, form });
        }
        if message["filled"].is_object() {
            let boxes = message["filled"]["boxes"].as_u64().unwrap_or_default() as u32;
            return tell(&Event::Filled { tab, boxes, password: message["filled"]["password"] == true });
        }
        if message["robot"].is_string() {
            let check = match message["robot"].as_str() {
                Some("inside") => Some(RobotCheck::Inside),
                Some("own") => Some(RobotCheck::Own),
                _ => None,
            };
            return tell(&Event::RobotCheck { tab, check });
        }
        if message["typing"].is_object() {
            if let Ok(place) = serde_json::from_value::<PageBox>(message["typing"].clone()) {
                tell(&Event::Typing { tab, place });
            }
            return;
        }
        if message["parts"].is_array() {
            if let Ok(parts) = serde_json::from_value::<Vec<Part>>(message["parts"].clone()) {
                tell(&Event::Outline { tab, parts });
            }
            return;
        }
        if let Some(state) = message["cookies"].as_str() {
            let question = match state {
                "asking" => CookieQuestion::YesOrNo,
                "only-yes" => CookieQuestion::OnlyYes,
                "stuck" => CookieQuestion::Stuck,
                _ => CookieQuestion::Gone,
            };
            return tell(&Event::CookieQuestion { tab, question });
        }
        let part = |name: &str| message[name].as_str().unwrap_or_default().chars().take(500).collect::<String>();
        let login = Login { host: part("host"), user: part("user"), password: part("password") };
        // Passwords are only kept for protected sites.
        let protected = view.uri().is_some_and(|uri| uri.starts_with("https://") || host(&uri).is_some_and(is_this_computer));
        if protected && !login.password.is_empty() {
            tell(&Event::SignedIn { tab, login });
        }
    }
}

/// The words a person would see, up to a sensible length.
fn read(view: &WebView, then: impl FnOnce(String) + 'static) {
    let script = "(document.body ? document.body.innerText : '').replace(/\\n\\s*\\n+/g, '\\n').slice(0, 12000)";
    view.evaluate_javascript(script, Some(APART), None, gio::Cancellable::NONE, move |result| {
        then(result.map(|value| value.to_string()).unwrap_or_default());
    });
}

fn jpeg(picture: cairo::Surface) -> Option<Vec<u8>> {
    let mut picture = cairo::ImageSurface::try_from(picture).ok()?;
    let (width, height, row) = (picture.width() as usize, picture.height() as usize, picture.stride() as usize);
    let data = picture.data().ok()?;
    let pixels = (0..height).flat_map(|y| data[y * row..y * row + width * 4].as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]])).collect();
    let image = image::RgbImage::from_raw(width as u32, height as u32, pixels)?;
    let image = image::DynamicImage::from(image).thumbnail(1280, 1280);
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75)).ok()?;
    Some(out.into_inner())
}

/// Only documents and pictures may be saved. Programs never are.
fn place_for(folder: &Path, suggested: &str) -> Option<PathBuf> {
    let clean: String = suggested.chars().filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c)).take(120).collect();
    let name = Path::new(clean.trim_start_matches('.').trim());
    Kind::of(name)?;
    std::fs::create_dir_all(folder).ok()?;
    let (stem, ext) = (name.file_stem()?.to_string_lossy(), name.extension()?.to_string_lossy());
    let names = std::iter::once(format!("{stem}.{ext}")).chain((2..1000).map(|n| format!("{stem} {n}.{ext}")));
    names.map(|name| folder.join(name)).find(|path| !path.exists())
}
