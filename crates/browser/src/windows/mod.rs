//! The same pages on Windows, drawn by WebView2. They are never a window that
//! anybody sees: pictures of them go to the main screen, as on Linux.

mod capture;
mod engine;
mod hands;
mod unasked;
mod whole;

pub use whole::whole;

use crate::shared::{self, APART, MOST_TABS, NOT_OPENED, NOT_PROVED, PICTURES, STOPPED, WORDS, is_this_computer, not_protected, place_for};
use base64::{Engine, engine::general_purpose::STANDARD};
use capture::Capture;
use companion_core::{
    browse::{Choice, Command, Cookies, Cursor, Event, FIRST_PAGE_TAB, Mouse, PageColours, Question, Tab, host},
    safety,
};
use engine::{truth, words};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io::BufRead,
    os::windows::fs::FileExt,
    path::{Path, PathBuf},
    rc::Rc,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{Compositor, ContainerVisual},
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            DataExchange::{AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard},
            LibraryLoader::GetModuleHandleW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::CF_UNICODETEXT,
            WinRT::{CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, IDC_HAND, IDC_IBEAM, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
                TranslateMessage, WM_APP, WM_CLIPBOARDUPDATE, WNDCLASSW, WS_EX_NOACTIVATE, WS_POPUP,
            },
        },
    },
    core::{HSTRING, Interface, Result, w},
};
use windows_numerics::Vector2;

/// What the engine is told when it starts. The main screen has already spread
/// each turn of the wheel over many small steps, so pages must not do it again.
/// The rest keeps pages at work although their window is never on the screen,
/// and lets no film start by itself.
const ARGUMENTS: &str = "--disable-smooth-scrolling --disable-backgrounding-occluded-windows --autoplay-policy=user-gesture-required --disable-features=CalculateNativeWinOcclusion,msWebOOUI,msPdfOOUI";
const COMMANDS: u32 = WM_APP + 1;
/// There is work that was put off until nothing else was happening.
const LATER: u32 = WM_APP + 2;

struct View {
    web: ICoreWebView2,
    controller: ICoreWebView2Controller,
    hands: ICoreWebView2CompositionController,
}

type Waiting = Box<dyn FnOnce(&Rc<Browser>, &View)>;

struct Page {
    tab: Tab,
    place: ContainerVisual,
    view: RefCell<Option<View>>,
    /// What is to be done once the engine has made the page.
    waiting: RefCell<Vec<Waiting>>,
    loading: Cell<bool>,
    /// How many boxes this page has opened.
    dialogs: Cell<u8>,
    /// What was asked for turned out to be a file, so no page is coming.
    file: Cell<bool>,
    /// This address was stopped here, and why has been said already.
    stopped: Cell<bool>,
}

/// A list that is open, in this page, session and space.
struct List(Tab, String, i64);

struct Browser {
    /// Never on the screen. It only receives messages.
    window: HWND,
    data: PathBuf,
    downloads: PathBuf,
    compositor: Compositor,
    /// What is captured. The page being shown is the only thing in it.
    root: ContainerVisual,
    capture: RefCell<Option<Capture>>,
    engine: RefCell<Option<ICoreWebView2Environment>>,
    starting: Cell<bool>,
    tries: Cell<u32>,
    /// Waiting for the engine itself.
    before: RefCell<Vec<Box<dyn FnOnce(&Rc<Browser>, &ICoreWebView2Environment)>>>,
    later: RefCell<Vec<Box<dyn FnOnce(&Rc<Browser>)>>>,
    shown: Cell<Tab>,
    size: Cell<(u32, u32)>,
    held: Cell<bool>,
    /// Parts of a turn of the wheel that were too small to pass on yet.
    turned: Cell<(f64, f64)>,
    cursor: Cell<Cursor>,
    canvas: std::fs::File,
    changed: Cell<bool>,
    waiting: Cell<u32>,
    place: Cell<u32>,
    sent: RefCell<Vec<u8>>,
    drawn: RefCell<(Vec<u8>, (u32, u32))>,
    watched: Cell<Option<Tab>>,
    looks: Cell<(PageColours, u32)>,
    list: RefCell<Option<List>>,
    /// The page that asked for files, its session, and the box they go in.
    files: RefCell<Option<(Tab, String, i64)>>,
    question: RefCell<Option<(ICoreWebView2ScriptDialogOpeningEventArgs, ICoreWebView2Deferral)>>,
    pages: RefCell<HashMap<Tab, Rc<Page>>>,
    next: Cell<Tab>,
    accepted: RefCell<HashSet<String>>,
    tried: RefCell<HashMap<String, String>>,
    watching: Cell<bool>,
    cookies: Cell<Cookies>,
    checks: RefCell<Vec<String>>,
    /// The pages on which robot checks may keep cookies now.
    allowing: RefCell<HashSet<Tab>>,
}

thread_local! {
    static BROWSER: RefCell<Option<Rc<Browser>>> = const { RefCell::new(None) };
    static COMMANDS_IN: RefCell<Option<std::sync::mpsc::Receiver<Command>>> = const { RefCell::new(None) };
}

fn tell(event: &Event) {
    if !shared::tell(event) {
        // SAFETY: only leaves a message for this thread.
        unsafe { PostQuitMessage(0) };
    }
}

fn browser() -> Option<Rc<Browser>> {
    BROWSER.with(|slot| slot.borrow().clone())
}

unsafe extern "system" fn heard(window: HWND, message: u32, with: WPARAM, more: LPARAM) -> LRESULT {
    match (message, browser()) {
        (COMMANDS, Some(browser)) => {
            while let Some(command) = COMMANDS_IN.with(|slot| slot.borrow().as_ref().and_then(|commands| commands.try_recv().ok())) {
                browser.obey(command);
            }
        }
        (LATER, Some(browser)) => {
            for work in browser.later.take() {
                work(&browser);
            }
        }
        (WM_CLIPBOARDUPDATE, Some(browser)) if browser.watching.get() => {
            if let Some(text) = copied(window).filter(|text| text.len() < 400) {
                tell(&Event::Copied(text));
            }
        }
        // SAFETY: passes on what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, with, more) },
    }
    LRESULT(0)
}

fn copied(window: HWND) -> Option<String> {
    // SAFETY: the words belong to the clipboard, and are copied while it is held
    // open. No more is read than Windows says is there.
    unsafe {
        OpenClipboard(Some(window)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0.into()).ok().and_then(|HANDLE(data)| {
            let place = windows::Win32::Foundation::HGLOBAL(data);
            let start = GlobalLock(place).cast::<u16>();
            let all = (!start.is_null()).then(|| std::slice::from_raw_parts(start, GlobalSize(place) / 2));
            let text = all.map(|all| String::from_utf16_lossy(all.split(|letter| *letter == 0).next().unwrap_or_default()));
            let _ = GlobalUnlock(place);
            text
        });
        let _ = CloseClipboard();
        text
    }
}

/// Gets this thread ready for WebView2: its messages, and drawing without a window.
fn prepare() -> Result<DispatcherQueueController> {
    // SAFETY: called once, before anything else on this thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE })
    }
}

fn messages() {
    let mut message = MSG::default();
    // SAFETY: the usual loop.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Arguments: the data folder, the downloads folder, and the file for pictures.
pub fn run(args: &[String]) {
    let [data, downloads, canvas, ..] = args else {
        eprintln!("This is part of Companion Desktop, and is started by it.");
        return;
    };
    let Ok(_queue) = prepare() else { return };
    let Ok(canvas) = std::fs::OpenOptions::new().write(true).open(canvas) else { return };
    let Ok(window) = window() else { return };
    let _hidden = unasked::hide();
    let Ok(browser) = Browser::new(window, data.into(), downloads.into(), canvas) else { return };
    BROWSER.with(|slot| *slot.borrow_mut() = Some(browser));
    let (send, commands) = std::sync::mpsc::channel();
    COMMANDS_IN.with(|slot| *slot.borrow_mut() = Some(commands));
    let to = window.0 as usize;
    std::thread::spawn(move || {
        let window = HWND(to as *mut _);
        for line in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
            if let Ok(command) = serde_json::from_str::<Command>(&line) {
                let _ = send.send(command);
                // SAFETY: a message to our own window may come from any thread.
                let _ = unsafe { PostMessageW(Some(window), COMMANDS, WPARAM(0), LPARAM(0)) };
            }
        }
        // The main screen has closed, so this must too.
        // SAFETY: as above.
        let _ = unsafe { PostMessageW(Some(window), windows::Win32::UI::WindowsAndMessaging::WM_QUIT, WPARAM(0), LPARAM(0)) };
    });
    messages();
    // Each page is closed properly, so that cookies are written down.
    let browser = BROWSER.with(|slot| slot.borrow_mut().take());
    if let Some(browser) = browser {
        for page in browser.pages.take().into_values() {
            page.shut();
        }
    }
}

fn window() -> Result<HWND> {
    // SAFETY: the class and its name last as long as the program.
    unsafe {
        let program = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: program.into(), lpszClassName: w!("CompanionPages"), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(WS_EX_NOACTIVATE, class.lpszClassName, w!("Companion pages"), WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(program.into()), None)
    }
}

impl Page {
    fn shut(&self) {
        self.waiting.take();
        if let Some(view) = self.view.take() {
            // SAFETY: nothing uses the page after this.
            let _ = unsafe { view.controller.Close() };
        }
    }
}

impl Browser {
    fn new(window: HWND, data: PathBuf, downloads: PathBuf, canvas: std::fs::File) -> Result<Rc<Self>> {
        let compositor = Compositor::new()?;
        let root = compositor.CreateContainerVisual()?;
        root.SetSize(Vector2 { X: 800.0, Y: 600.0 })?;
        root.SetIsVisible(true)?;
        Ok(Rc::new(Self {
            window,
            data,
            downloads,
            compositor,
            root,
            capture: RefCell::default(),
            engine: RefCell::default(),
            starting: Cell::new(false),
            tries: Cell::new(0),
            before: RefCell::default(),
            later: RefCell::default(),
            shown: Cell::new(0),
            size: Cell::new((800, 600)),
            held: Cell::new(false),
            turned: Cell::default(),
            cursor: Cell::default(),
            canvas,
            changed: Cell::new(false),
            waiting: Cell::new(0),
            place: Cell::new(0),
            sent: RefCell::default(),
            drawn: RefCell::default(),
            watched: Cell::new(None),
            looks: Cell::default(),
            list: RefCell::default(),
            files: RefCell::default(),
            question: RefCell::default(),
            pages: RefCell::default(),
            next: Cell::new(FIRST_PAGE_TAB),
            accepted: RefCell::default(),
            tried: RefCell::default(),
            watching: Cell::new(false),
            cookies: Cell::default(),
            checks: RefCell::default(),
            allowing: RefCell::default(),
        }))
    }

    /// Does this once everything that is happening now has finished.
    fn soon(&self, work: impl FnOnce(&Rc<Browser>) + 'static) {
        self.later.borrow_mut().push(Box::new(work));
        // SAFETY: a message to our own window.
        let _ = unsafe { PostMessageW(Some(self.window), LATER, WPARAM(0), LPARAM(0)) };
    }

    /// The engine starts with the first page, when the smallest size of writing
    /// is known. That can only be chosen as it starts.
    fn with_engine(self: &Rc<Self>, then: impl FnOnce(&Rc<Browser>, &ICoreWebView2Environment) + 'static) {
        let engine = self.engine.borrow().clone();
        if let Some(engine) = engine {
            return then(self, &engine);
        }
        self.before.borrow_mut().push(Box::new(then));
        if self.starting.replace(true) {
            return;
        }
        let smallest = self.looks.get().1;
        let arguments = if smallest > 0 { format!("{ARGUMENTS} --blink-settings=minimumFontSize={smallest},minimumLogicalFontSize={smallest}") } else { ARGUMENTS.to_owned() };
        let browser = Rc::downgrade(self);
        let started = engine::start(&self.data, &self.data.join("pages"), &arguments, move |engine| {
            let Some(browser) = browser.upgrade() else { return };
            let Some(engine) = engine else { return browser.try_engine_again() };
            *browser.engine.borrow_mut() = Some(engine.clone());
            for work in browser.before.take() {
                work(&browser, &engine);
            }
        });
        if !started {
            self.try_engine_again();
        }
    }

    /// The last one may still be putting its files away, so it is given a while.
    fn try_engine_again(self: &Rc<Self>) {
        self.starting.set(false);
        let tries = self.tries.get();
        if tries >= 20 {
            return self.no_engine();
        }
        self.tries.set(tries + 1);
        self.later.borrow_mut().push(Box::new(|browser| browser.with_engine(|_, _| {})));
        let window = self.window.0 as usize;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            // SAFETY: a message to our own window may come from any thread.
            let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), LATER, WPARAM(0), LPARAM(0)) };
        });
    }

    fn no_engine(&self) {
        self.before.take();
        for page in self.pages.take().into_values() {
            let why = "Pages can't be shown, because a part of Windows called WebView2 is missing. A helper can get it free from Microsoft.".into();
            tell(&Event::Stopped { tab: page.tab, address: String::new(), why, can_accept: false });
        }
    }

    fn page(&self, tab: Tab) -> Option<Rc<Page>> {
        self.pages.borrow().get(&tab).cloned()
    }

    /// Does something to a page, now or as soon as it has been made.
    fn on(self: &Rc<Self>, tab: Tab, work: impl FnOnce(&Rc<Browser>, &View) + 'static) {
        let Some(page) = self.page(tab) else { return };
        let view = page.view.borrow();
        match &*view {
            Some(view) => work(self, view),
            None => page.waiting.borrow_mut().push(Box::new(work)),
        }
    }

    fn web(&self, tab: Tab) -> Option<ICoreWebView2> {
        self.page(tab)?.view.borrow().as_ref().map(|view| view.web.clone())
    }

    fn ask(self: &Rc<Self>, tab: Tab, script: String) {
        self.on(tab, move |_, view| engine::ask(&view.web, &script, |_| {}));
    }

    fn input(self: &Rc<Self>, method: &'static str, with: Value) {
        self.on(self.shown.get(), move |_, view| engine::tell(&view.web, "", method, &with));
    }

    fn obey(self: &Rc<Self>, command: Command) {
        let quoted = |text: &str| Value::from(text).to_string();
        match command {
            Command::Open { tab, address, accepted } => {
                if accepted {
                    self.accepted.borrow_mut().extend(host(&address).map(str::to_owned));
                }
                if self.page(tab).is_none() {
                    self.add(tab, |_, _| {});
                }
                self.on(tab, move |_, view| go(&view.web, &address));
            }
            Command::Show { tab, width, height, zoom } => self.show(tab, (width.max(1), height.max(1)), zoom),
            Command::Hide => {
                let before = self.shown.replace(0);
                self.changed.set(false);
                // Pages stop moving, so that they do not slow down the other screens.
                self.on(before, |_, view| {
                    // SAFETY: only hides it.
                    let _ = unsafe { view.controller.SetIsVisible(false) };
                });
            }
            Command::AllowChecks(sites) => {
                *self.checks.borrow_mut() = sites;
                let tabs: Vec<Tab> = self.pages.borrow().keys().copied().collect();
                for tab in tabs {
                    if let Some(address) = self.web(tab).map(|web| address(&web)) {
                        self.mind_cookies(tab, &address);
                    }
                }
            }
            Command::Taken => {
                self.waiting.set(self.waiting.get().saturating_sub(1));
                self.draw();
            }
            Command::Mouse { x, y, what } => self.mouse(x, y, what),
            Command::Key(key) => {
                if let Some(event) = hands::key(&key) {
                    self.input("Input.dispatchKeyEvent", event);
                }
            }
            Command::Type(text) => {
                for letter in text.chars() {
                    for event in hands::letter(letter) {
                        self.input("Input.dispatchKeyEvent", event);
                    }
                }
            }
            Command::Edit(what) => {
                if let Some(event) = hands::edit(&what) {
                    let mut up = json!({ "type": "keyUp" });
                    for name in ["modifiers", "windowsVirtualKeyCode", "nativeVirtualKeyCode", "code", "key"] {
                        up[name] = event[name].clone();
                    }
                    self.input("Input.dispatchKeyEvent", event);
                    self.input("Input.dispatchKeyEvent", up);
                }
            }
            Command::Focus(on) => self.input("Emulation.setFocusEmulationEnabled", json!({ "enabled": on })),
            Command::Pick(choice) => {
                if let (Some(List(tab, session, space)), Some(index)) = (self.list.take(), choice)
                    && let Some(web) = self.web(tab)
                {
                    engine::ask_in(&web, &session, space, &format!("companionPick({index})"), |_| {});
                }
            }
            Command::GiveFiles(files) => {
                if let Some((tab, session, place)) = self.files.take().filter(|_| !files.is_empty())
                    && let Some(web) = self.web(tab)
                {
                    engine::tell(&web, &session, "DOM.setFileInputFiles", &json!({ "files": files, "backendNodeId": place }));
                }
            }
            Command::Reply { yes, text } => {
                if let Some((question, wait)) = self.question.take() {
                    // SAFETY: the page waits for this answer, and gets it once.
                    let _ = unsafe {
                        if yes {
                            let _ = question.SetResultText(&HSTRING::from(text));
                            let _ = question.Accept();
                        }
                        wait.Complete()
                    };
                }
            }
            Command::SavePdf { tab, path } => self.save_pdf(tab, path),
            Command::Close { tab } => self.close(tab),
            // SAFETY: these only ask the page to move.
            Command::Back { tab } => self.on(tab, |_, view| drop(unsafe { view.web.GoBack() })),
            Command::Forward { tab } => self.on(tab, |_, view| drop(unsafe { view.web.GoForward() })),
            Command::Reload { tab } => self.on(tab, |_, view| drop(unsafe { view.web.Reload() })),
            Command::Fill { tab, host, user, password } => self.ask(tab, format!("companionFill({}, {}, {})", quoted(&host), quoted(&user), quoted(&password))),
            Command::FillForm { tab, host, answers, password } => {
                let answers: serde_json::Map<_, _> = answers.into_iter().filter_map(|(ask, text)| Some((serde_json::to_value(ask).ok()?.as_str()?.to_owned(), text.into()))).collect();
                self.ask(tab, format!("companionFillForm({}, {}, {})", quoted(&host), Value::Object(answers), Value::from(password)));
            }
            Command::ReadText { tab } => match self.web(tab) {
                Some(web) => engine::ask(&web, WORDS, move |text| tell(&Event::Text { tab, text: text.as_str().unwrap_or_default().into() })),
                None => tell(&Event::Text { tab, text: String::new() }),
            },
            Command::Watch(tab) => {
                let before = self.watched.replace(tab);
                for tab in before.into_iter().chain(tab) {
                    self.watch(tab);
                }
            }
            Command::Reach { tab, part } => self.ask(tab, format!("companionReach({part})")),
            Command::Use { tab, part } => self.press_after(tab, format!("companionUse({part})")),
            Command::Put { tab, part, text, enter } => self.press_after(tab, format!("companionPut({part}, {}, {enter})", quoted(&text))),
            Command::Looks { colours, smallest } => {
                self.looks.set((colours, smallest));
                let tabs: Vec<Tab> = self.pages.borrow().keys().copied().collect();
                tabs.into_iter().for_each(|tab| self.colour(tab));
            }
            Command::TakePicture { tab } => match self.web(tab) {
                Some(web) => engine::call(&web, "", "Page.captureScreenshot", &json!({ "format": "jpeg", "quality": 85 }), move |picture| {
                    let jpeg = picture.and_then(|picture| smaller(picture["data"].as_str()?));
                    tell(&Event::Picture { tab, jpeg });
                }),
                None => tell(&Event::Picture { tab, jpeg: None }),
            },
            Command::Cookies(rule) => {
                self.cookies.set(rule);
                let tabs: Vec<Tab> = self.pages.borrow().keys().copied().collect();
                tabs.into_iter().for_each(|tab| self.answer_cookies(tab));
            }
            Command::AnswerCookies { tab, yes } => self.ask(tab, format!("companionAnswer('{}')", if yes { "yes" } else { "no" })),
            Command::WatchCopying(on) => {
                if on && !self.watching.get() {
                    // SAFETY: the window is ours. Asking twice does no harm.
                    let _ = unsafe { AddClipboardFormatListener(self.window) };
                }
                self.watching.set(on);
            }
            // SAFETY: opened, emptied and closed again.
            Command::ClearCopied => unsafe {
                if OpenClipboard(Some(self.window)).is_ok() {
                    let _ = EmptyClipboard();
                    let _ = CloseClipboard();
                }
            },
            Command::ForgetEverything => self.forget(),
        }
    }

    /// Any page will do to reach what they all share, so one is made if need be.
    fn forget(self: &Rc<Self>) {
        let some = self.pages.borrow().keys().next().copied();
        let tab = some.unwrap_or(0);
        if some.is_none() {
            self.add(tab, |_, _| {});
        }
        self.on(tab, move |browser, view| {
            let browser = Rc::downgrade(browser);
            let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |_| {
                if let Some(browser) = browser.upgrade().filter(|_| some.is_none()) {
                    browser.soon(|browser| {
                        if let Some(page) = browser.pages.borrow_mut().remove(&0) {
                            page.shut();
                        }
                    });
                }
                Ok(())
            }));
            // SAFETY: the engine keeps its own hold on the handler.
            let _ = unsafe { view.web.cast::<ICoreWebView2_13>().and_then(|web| web.Profile()).and_then(|own| own.cast::<ICoreWebView2Profile2>()).and_then(|own| own.ClearBrowsingDataAll(&done)) };
        });
    }

    fn show(self: &Rc<Self>, tab: Tab, size: (u32, u32), zoom: f64) {
        let Some(page) = self.page(tab) else { return };
        let before = self.shown.replace(tab);
        if before != tab {
            self.on(before, |_, view| {
                // SAFETY: only hides it.
                let _ = unsafe { view.controller.SetIsVisible(false) };
            });
            if let Ok(inside) = self.root.Children() {
                let _ = inside.RemoveAll();
                let _ = inside.InsertAtTop(&page.place);
            }
        }
        let whole = Vector2 { X: size.0 as f32, Y: size.1 as f32 };
        let _ = self.root.SetSize(whole);
        let _ = page.place.SetSize(whole);
        self.size.set(size);
        // The first picture of another page is always sent.
        self.drawn.borrow_mut().1 = (0, 0);
        self.changed.set(false);
        let mut capture = self.capture.borrow_mut();
        match &mut *capture {
            Some(capture) => {
                if before != tab {
                    capture.forget();
                }
                let _ = capture.resize(size);
            }
            None => {
                drop(capture);
                self.capture_again(size);
                return self.shown_at(tab, size, zoom);
            }
        }
        drop(capture);
        self.shown_at(tab, size, zoom);
        // A page that stood still keeps its last picture.
        if self.capture.borrow().as_ref().is_some_and(Capture::has_one) {
            self.changed.set(true);
            self.draw();
        }
    }

    fn shown_at(self: &Rc<Self>, tab: Tab, size: (u32, u32), zoom: f64) {
        self.on(tab, move |_, view| {
            // SAFETY: only changes how large it is and whether it moves.
            let _ = unsafe {
                let _ = view.controller.SetBounds(RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 });
                let _ = view.controller.SetZoomFactor(zoom);
                view.controller.SetIsVisible(true)
            };
        });
    }

    fn mouse(self: &Rc<Self>, x: f64, y: f64, what: Mouse) {
        const DOWN: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON;
        const NONE: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE;
        let at = POINT { x: x as i32, y: y as i32 };
        let held = if self.held.get() { DOWN } else { NONE };
        let mut events = Vec::new();
        match what {
            Mouse::Move => events.push((COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, held, 0, at)),
            Mouse::Press => {
                // Pages only answer to a mouse that they have seen arrive.
                events.push((COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, held, 0, at));
                events.push((COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, DOWN, 0, at));
                self.held.set(true);
            }
            Mouse::Release => {
                events.push((COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP, NONE, 0, at));
                self.held.set(false);
            }
            Mouse::Leave => events.push((COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, NONE, 0, POINT::default())),
            Mouse::Wheel { right, down } => {
                let (mut across, mut along) = self.turned.get();
                // Windows counts the other way for up and down.
                let (across_now, along_now) = (hands::wheel(right, &mut across), hands::wheel(-down, &mut along));
                self.turned.set((across, along));
                if along_now != 0 {
                    events.push((COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL, held, along_now as u32, at));
                }
                if across_now != 0 {
                    events.push((COREWEBVIEW2_MOUSE_EVENT_KIND_HORIZONTAL_WHEEL, held, across_now as u32, at));
                }
            }
        }
        self.on(self.shown.get(), move |_, view| {
            for (kind, held, more, at) in events {
                // SAFETY: plain numbers.
                let _ = unsafe { view.hands.SendMouseInput(kind, held, more, at) };
            }
        });
    }

    /// Windows has another picture of the page.
    fn fetch(self: &Rc<Self>) {
        let taken = self.capture.borrow_mut().as_mut().map(|capture| capture.take());
        match taken {
            Some(Ok(true)) => {
                self.changed.set(true);
                self.draw();
            }
            Some(Err(why)) => {
                // Such as after the graphics card was started again. It is made
                // afresh the next time a page is shown.
                eprintln!("Pictures of pages: {why}");
                self.capture.borrow_mut().take();
                let tab = self.shown.get();
                let size = self.size.get();
                self.soon(move |browser| {
                    if browser.shown.get() == tab && tab != 0 && browser.capture.borrow().is_none() {
                        browser.capture_again(size);
                    }
                });
            }
            _ => {}
        }
    }

    fn capture_again(self: &Rc<Self>, size: (u32, u32)) {
        let browser = Rc::downgrade(self);
        let made = self.root.cast().and_then(|root| Capture::new(&root, size, move || {
            if let Some(browser) = browser.upgrade() {
                browser.fetch();
            }
        }));
        match made {
            Ok(made) => *self.capture.borrow_mut() = Some(made),
            // Without pictures there is nothing to show, so the main screen starts this afresh.
            // SAFETY: only leaves a message.
            Err(_) => unsafe { PostQuitMessage(1) },
        }
    }

    fn draw(&self) {
        let whole = self.drawn.borrow().1 != self.size.get();
        // A picture of another size would be written over the ones still to be taken.
        let most = if whole { 1 } else { PICTURES };
        if self.waiting.get() >= most || !self.changed.replace(false) || self.shown.get() == 0 {
            return;
        }
        if let Some(capture) = &*self.capture.borrow() {
            let _ = capture.read(|data, row| self.send(data, row, whole));
        }
    }

    /// Only the rows that are different are sent. Most changes are small, such as
    /// one letter being typed.
    fn send(&self, data: &[u8], row: usize, whole: bool) {
        let (width, height) = self.size.get();
        let mut drawn = self.drawn.borrow_mut();
        let mut pixels = self.sent.borrow_mut();
        let Some((top, bottom)) = shared::different(data, row, (width, height), whole, &mut drawn, &mut pixels) else { return };
        // Nothing is written where the last one is still being read.
        let place = self.place.get();
        let line = width as usize * 4;
        if write_at(&self.canvas, &pixels, (place as usize * height as usize * line + top * line) as u64) {
            self.waiting.set(self.waiting.get() + 1);
            self.place.set((place + 1) % PICTURES);
            tell(&Event::Frame { tab: self.shown.get(), top: top as u32, bottom: bottom as u32, width, height, whole, place });
        } else {
            drawn.1 = (0, 0);
        }
    }

    fn watch(self: &Rc<Self>, tab: Tab) {
        self.ask(tab, format!("window.companionWatch?.({})", self.watched.get() == Some(tab)));
    }

    /// Runs something on the page, which answers with the key to press then. The
    /// page treats that as a real press.
    fn press_after(self: &Rc<Self>, tab: Tab, script: String) {
        self.on(tab, move |_, view| {
            let web = view.web.clone();
            engine::tell(&web, "", "Emulation.setFocusEmulationEnabled", &json!({ "enabled": true }));
            engine::ask(&view.web, &script, move |answer| {
                let name = match answer.as_str() {
                    Some("press") => "Return",
                    Some("tick") => "space",
                    _ => return,
                };
                for down in [true, false] {
                    if let Some(event) = hands::key(&companion_core::browse::Key { name: name.into(), down, ctrl: false, shift: false, alt: false }) {
                        engine::tell(&web, "", "Input.dispatchKeyEvent", &event);
                    }
                }
            });
        });
    }

    fn colour(self: &Rc<Self>, tab: Tab) {
        let name = match self.looks.get().0 {
            PageColours::AsMade => "",
            PageColours::Stronger => "stronger",
            PageColours::Dark => "dark",
        };
        self.ask(tab, format!("window.companionColours?.('{name}')"));
    }

    fn answer_cookies(self: &Rc<Self>, tab: Tab) {
        let rule = match self.cookies.get() {
            Cookies::Essential => "no",
            Cookies::Accept => "yes",
            Cookies::NotChosen | Cookies::AskEachTime => "ask",
        };
        self.ask(tab, format!("window.companionAnswer?.('{rule}')"));
    }

    /// Other websites inside a page can't keep cookies, except on a website where
    /// the user has allowed its robot check to.
    fn mind_cookies(&self, tab: Tab, address: &str) {
        let Some(web) = self.web(tab) else { return };
        let allow = address.starts_with("https://") && host(address).is_some_and(|site| self.checks.borrow().iter().any(|allowed| allowed == site));
        let mut allowing = self.allowing.borrow_mut();
        let changed = if allow { allowing.insert(tab) } else { allowing.remove(&tab) };
        if changed {
            cookie_rule(&web, "", allow);
        }
    }

    fn save_pdf(self: &Rc<Self>, tab: Tab, path: PathBuf) {
        let failed = path.clone();
        let engine = self.engine.borrow().clone();
        let print = |web: ICoreWebView2| -> Result<()> {
            // SAFETY: the engine keeps its own hold on what it is given.
            unsafe {
                let choices = engine.ok_or_else(windows::core::Error::empty)?.cast::<ICoreWebView2Environment6>()?.CreatePrintSettings()?;
                // A4, in inches.
                choices.SetPageWidth(8.27)?;
                choices.SetPageHeight(11.69)?;
                choices.SetShouldPrintHeaderAndFooter(false)?;
                let saved = path.clone();
                let done = PrintToPdfCompletedHandler::create(Box::new(move |result, ok| {
                    tell(&Event::PdfSaved { tab, path: saved, ok: result.is_ok() && ok });
                    Ok(())
                }));
                web.cast::<ICoreWebView2_7>()?.PrintToPdf(&HSTRING::from(path.as_path()), &choices, &done)
            }
        };
        if !self.web(tab).is_some_and(|web| print(web).is_ok()) {
            tell(&Event::PdfSaved { tab, path: failed, ok: false });
        }
    }

    fn close(&self, tab: Tab) {
        let page = self.pages.borrow_mut().remove(&tab);
        if let Some(page) = page {
            self.allowing.borrow_mut().remove(&tab);
            if self.shown.get() == tab {
                self.shown.set(0);
                if let Ok(inside) = self.root.Children() {
                    let _ = inside.RemoveAll();
                }
            }
            page.shut();
            tell(&Event::Closed { tab });
        }
    }

    /// Makes a page. `ready` is called before anything else is done to it.
    fn add(self: &Rc<Self>, tab: Tab, ready: impl FnOnce(&Rc<Browser>, &View) + 'static) {
        let Ok(place) = self.compositor.CreateContainerVisual() else { return };
        let page = Rc::new(Page {
            tab,
            place,
            view: RefCell::default(),
            waiting: RefCell::default(),
            loading: Cell::new(false),
            dialogs: Cell::new(0),
            file: Cell::new(false),
            stopped: Cell::new(false),
        });
        self.pages.borrow_mut().insert(tab, page.clone());
        self.with_engine(move |browser, engine| {
            let me = Rc::downgrade(browser);
            let made = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |result, hands| {
                let Some(browser) = me.upgrade() else { return Ok(()) };
                let view = result.and_then(|()| hands.ok_or_else(windows::core::Error::empty)).and_then(|hands| browser.fit(&page, hands));
                // It may have been closed while it was being made.
                let wanted = browser.page(page.tab).is_some_and(|now| Rc::ptr_eq(&now, &page));
                match view {
                    Ok(view) if wanted => {
                        ready(&browser, &view);
                        *page.view.borrow_mut() = Some(view);
                        for work in page.waiting.take() {
                            if let Some(view) = &*page.view.borrow() {
                                work(&browser, view);
                            }
                        }
                    }
                    Ok(view) => {
                        // SAFETY: nobody uses it.
                        let _ = unsafe { view.controller.Close() };
                    }
                    Err(_) if wanted => tell(&Event::Stopped { tab: page.tab, address: String::new(), why: STOPPED.into(), can_accept: false }),
                    Err(_) => {}
                }
                Ok(())
            }));
            // SAFETY: the window is ours and lasts as long as the pages.
            let asked = unsafe { engine.cast::<ICoreWebView2Environment3>().and_then(|engine| engine.CreateCoreWebView2CompositionController(browser.window, &made)) };
            if asked.is_err() {
                tell(&Event::Stopped { tab, address: String::new(), why: STOPPED.into(), can_accept: false });
            }
        });
    }

    /// Settings, scripts and everything the page may tell us.
    fn fit(self: &Rc<Self>, page: &Rc<Page>, hands: ICoreWebView2CompositionController) -> Result<View> {
        let controller: ICoreWebView2Controller = hands.cast()?;
        // SAFETY: everything below runs on the thread that made the page, and the
        // engine keeps its own hold on what it is given.
        unsafe {
            hands.SetRootVisualTarget(&page.place)?;
            let exact = controller.cast::<ICoreWebView2Controller3>()?;
            exact.SetShouldDetectMonitorScaleChanges(false)?;
            exact.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)?;
            exact.SetRasterizationScale(1.0)?;
            let web = controller.CoreWebView2()?;
            settings(&web, false)?;
            self.scripts(page.tab, &web)?;
            self.follow(page, &web, &hands)?;
            Ok(View { web, controller, hands })
        }
    }

    /// Puts our scripts in a private space in every part of every page.
    fn scripts(self: &Rc<Self>, tab: Tab, web: &ICoreWebView2) -> Result<()> {
        prepare_session(web, "", tab);
        engine::tell(web, "", "Emulation.setFocusEmulationEnabled", &json!({ "enabled": true }));
        cookie_rule(web, "", false);
        let me = Rc::downgrade(self);
        let page = web.clone();
        engine::listen(web, "Target.attachedToTarget", move |_, about| {
            let Some(session) = about["sessionId"].as_str() else { return };
            let part_of_page = about["targetInfo"]["type"] == "iframe";
            if part_of_page {
                prepare_session(&page, session, tab);
                let allow = me.upgrade().is_some_and(|browser| browser.allowing.borrow().contains(&tab));
                cookie_rule(&page, session, allow);
            }
            // Everything waits to be told to start. The rule about cookies only
            // holds for a part of a page if it was there before the part opened.
            engine::tell(&page, session, "Runtime.runIfWaitingForDebugger", &json!({}));
            if !part_of_page {
                return;
            }
            // It may have opened before we were told about it.
            let (part, own) = (page.clone(), session.to_owned());
            engine::call(&page, session, "Page.getFrameTree", &json!({}), move |tree| {
                if let Some(frame) = tree.as_ref().and_then(|tree| tree["frameTree"]["frame"]["id"].as_str()) {
                    engine::hear(&part, &own, frame);
                }
            });
        })?;
        let page = web.clone();
        engine::listen(web, "Page.frameNavigated", move |session, about| {
            if let Some(frame) = about["frame"]["id"].as_str() {
                engine::hear(&page, session, frame);
            }
        })?;
        let (me, page) = (Rc::downgrade(self), web.clone());
        engine::listen(web, "Runtime.bindingCalled", move |session, about| {
            let Some(browser) = me.upgrade() else { return };
            let Some(message) = about["payload"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()) else { return };
            if message["list"].is_array() {
                let items: Vec<Choice> = serde_json::from_value(message["list"].clone()).unwrap_or_default();
                *browser.list.borrow_mut() = about["executionContextId"].as_i64().map(|space| List(tab, session.to_owned(), space));
                return tell(&Event::List { items });
            }
            if message["print"] == true {
                return tell(&Event::WantsPrint { tab });
            }
            if let Some(event) = shared::heard(tab, &message, &address(&page)) {
                tell(&event);
            }
        })?;
        let me = Rc::downgrade(self);
        engine::listen(web, "Page.fileChooserOpened", move |session, about| {
            let (Some(browser), Some(place)) = (me.upgrade(), about["backendNodeId"].as_i64()) else { return };
            *browser.files.borrow_mut() = Some((tab, session.to_owned(), place));
            tell(&Event::WantsFiles { many: about["mode"] == "selectMultiple" });
        })
    }

    fn arrived(self: &Rc<Self>, tab: Tab) {
        self.answer_cookies(tab);
        self.ask(tab, "window.companionLook?.(true)".into());
        if self.watched.get() == Some(tab) {
            self.watch(tab);
        }
        if self.looks.get().0 != PageColours::AsMade {
            self.colour(tab);
        }
    }

    /// SAFETY: to be called on the thread that made the page.
    unsafe fn follow(self: &Rc<Self>, page: &Rc<Page>, web: &ICoreWebView2, hands: &ICoreWebView2CompositionController) -> Result<()> {
        let tab = page.tab;
        let mut token = 0;
        let me = || Rc::downgrade(self);
        let changed = {
            let page = Rc::downgrade(page);
            Rc::new(move |web: &ICoreWebView2| {
                let Some(page) = page.upgrade() else { return };
                tell(&Event::Changed {
                    tab,
                    address: address(web),
                    // SAFETY: each call fills in one answer.
                    title: words(|text| unsafe { web.DocumentTitle(text) }),
                    loading: page.loading.get(),
                    back: truth(|answer| unsafe { web.CanGoBack(answer) }),
                    forward: truth(|answer| unsafe { web.CanGoForward(answer) }),
                });
            })
        };
        // SAFETY: as for the whole function. Each handler is kept by the engine.
        unsafe {
            let says = changed.clone();
            web.add_DocumentTitleChanged(&DocumentTitleChangedEventHandler::create(Box::new(move |web, _| {
                web.iter().for_each(|web| says(web));
                Ok(())
            })), &mut token)?;
            let says = changed.clone();
            web.add_SourceChanged(&SourceChangedEventHandler::create(Box::new(move |web, _| {
                web.iter().for_each(|web| says(web));
                Ok(())
            })), &mut token)?;
            let says = changed.clone();
            web.add_HistoryChanged(&HistoryChangedEventHandler::create(Box::new(move |web, _| {
                web.iter().for_each(|web| says(web));
                Ok(())
            })), &mut token)?;

            let (browser, own, says) = (me(), page.clone(), changed.clone());
            web.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |web, about| {
                let (Some(browser), Some(web), Some(about)) = (browser.upgrade(), web, about) else { return Ok(()) };
                let to = words(|text| about.Uri(text));
                own.file.set(false);
                own.stopped.set(false);
                if browser.check_address(&own, &web, &to) {
                    browser.mind_cookies(tab, &to);
                    own.loading.set(true);
                } else {
                    own.stopped.set(true);
                    about.SetCancel(true)?;
                }
                says(&web);
                Ok(())
            })), &mut token)?;

            let (own, says) = (page.clone(), changed.clone());
            web.add_ContentLoading(&ContentLoadingEventHandler::create(Box::new(move |web, _| {
                own.dialogs.set(0);
                tell(&Event::PasswordBox { tab, there: false });
                tell(&Event::Form { tab, form: None });
                tell(&Event::RobotCheck { tab, check: None });
                web.iter().for_each(|web| says(web));
                Ok(())
            })), &mut token)?;

            let browser = me();
            web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(&DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                browser.upgrade().iter().for_each(|browser| browser.arrived(tab));
                Ok(())
            })), &mut token)?;

            let (browser, own, says) = (me(), page.clone(), changed);
            web.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |web, about| {
                let (Some(browser), Some(web), Some(about)) = (browser.upgrade(), web, about) else { return Ok(()) };
                if own.stopped.get() {
                    return Ok(());
                }
                own.loading.set(false);
                says(&web);
                let mut why = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                let _ = about.WebErrorStatus(&mut why);
                if truth(|answer| about.IsSuccess(answer)) || why == COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN {
                    // A page that says "not found" is still a page.
                    browser.arrived(tab);
                    engine::ask(&web, WORDS, move |text| {
                        if let Some(why) = text.as_str().and_then(safety::words_warning) {
                            tell(&Event::Warning { tab, why: why.into() });
                        }
                    });
                } else if !own.file.get() && ![COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED].contains(&why) {
                    let to = address(&web);
                    match browser.tried.borrow().get(&to) {
                        Some(plain) => tell(&not_protected(tab, plain)),
                        None => tell(&Event::Stopped { tab, address: to, why: NOT_OPENED.into(), can_accept: false }),
                    }
                }
                Ok(())
            })), &mut token)?;

            let own = page.clone();
            web.cast::<ICoreWebView2_14>()?.add_ServerCertificateErrorDetected(&ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, about| {
                let Some(about) = about else { return Ok(()) };
                about.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)?;
                own.stopped.set(true);
                own.loading.set(false);
                tell(&Event::Stopped { tab, address: words(|text| about.RequestUri(text)), why: NOT_PROVED.into(), can_accept: false });
                Ok(())
            })), &mut token)?;

            web.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(move |web, about| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_UNKNOWN_PROCESS_EXITED;
                if let Some(about) = about {
                    about.ProcessFailedKind(&mut kind)?;
                }
                match kind {
                    // The main screen starts everything again, and the pages come back.
                    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => PostQuitMessage(1),
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => {
                        tell(&Event::Stopped { tab, address: web.as_ref().map(address).unwrap_or_default(), why: STOPPED.into(), can_accept: false });
                    }
                    _ => {}
                }
                Ok(())
            })), &mut token)?;

            web.add_PermissionRequested(&PermissionRequestedEventHandler::create(Box::new(|_, about| {
                // Pages can't use the microphone, camera, location or notifications.
                about.map_or(Ok(()), |about| about.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY))
            })), &mut token)?;

            let (browser, own) = (me(), page.clone());
            web.add_ScriptDialogOpening(&ScriptDialogOpeningEventHandler::create(Box::new(move |_, about| {
                let Some(about) = about else { return Ok(()) };
                // A page that keeps opening boxes is trying to trap somebody.
                own.dialogs.set(own.dialogs.get().saturating_add(1));
                let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT;
                about.Kind(&mut kind)?;
                let kind = match kind {
                    COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => Question::YesOrNo,
                    COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => Question::Type,
                    COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => Question::Leave,
                    _ => Question::Tell,
                };
                let Some(browser) = browser.upgrade().filter(|_| own.dialogs.get() <= 3 || kind == Question::Leave) else { return Ok(()) };
                let text = words(|text| about.Message(text)).chars().take(600).collect();
                let start = if kind == Question::Type { words(|text| about.DefaultText(text)) } else { String::new() };
                let wait = about.GetDeferral()?;
                if let Some((_, before)) = browser.question.replace(Some((about, wait))) {
                    before.Complete()?;
                }
                tell(&Event::Question { kind, text, start });
                Ok(())
            })), &mut token)?;

            let browser = me();
            web.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(move |_, about| {
                let (Some(browser), Some(about)) = (browser.upgrade(), about) else { return Ok(()) };
                about.SetHandled(true)?;
                if !truth(|answer| about.IsUserInitiated(answer)) || browser.pages.borrow().len() >= MOST_TABS {
                    return Ok(());
                }
                // Some sign-in pages only work if the two can still talk to each
                // other, so the engine waits and puts its page in ours.
                let wait = about.GetDeferral()?;
                let tab = browser.next.get();
                browser.next.set(tab + 2);
                tell(&Event::NewTab { tab });
                browser.add(tab, move |_, view| {
                    let _ = about.SetNewWindow(&view.web);
                    let _ = wait.Complete();
                });
                Ok(())
            })), &mut token)?;

            let browser = me();
            web.add_WindowCloseRequested(&WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                browser.upgrade().iter().for_each(|browser| browser.soon(move |browser| browser.close(tab)));
                Ok(())
            })), &mut token)?;

            // Links that try to start another program.
            web.cast::<ICoreWebView2_18>()?.add_LaunchingExternalUriScheme(&LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, about| about.map_or(Ok(()), |about| about.SetCancel(true)))), &mut token)?;

            let (browser, own) = (me(), page.clone());
            web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(&DownloadStartingEventHandler::create(Box::new(move |_, about| {
                let (Some(browser), Some(about)) = (browser.upgrade(), about) else { return Ok(()) };
                own.file.set(true);
                about.SetHandled(true)?;
                download(&about, &browser.downloads)
            })), &mut token)?;

            let browser = me();
            hands.add_CursorChanged(&CursorChangedEventHandler::create(Box::new(move |hands, _| {
                let (Some(browser), Some(hands)) = (browser.upgrade(), hands) else { return Ok(()) };
                let mut number = 0;
                hands.SystemCursorId(&mut number)?;
                let cursor = match number as usize {
                    hand if hand == IDC_HAND.0 as usize => Cursor::Hand,
                    text if text == IDC_IBEAM.0 as usize => Cursor::Text,
                    _ => Cursor::Arrow,
                };
                if browser.cursor.replace(cursor) != cursor {
                    tell(&Event::Cursor(cursor));
                }
                Ok(())
            })), &mut token)
        }
    }

    /// Whether the page itself, and not a part of it, may open this address.
    fn check_address(self: &Rc<Self>, page: &Rc<Page>, web: &ICoreWebView2, address: &str) -> bool {
        let tab = page.tab;
        let scheme = address.split(':').next().unwrap_or_default().to_lowercase();
        if !["https", "http", "about", "blob", "data", "javascript"].contains(&scheme.as_str()) {
            return false;
        }
        let Some(site) = host(address).map(str::to_owned) else { return true };
        if self.accepted.borrow().contains(&site) || is_this_computer(&site) {
            return true;
        }
        if address.starts_with("http://") {
            // Nearly every site has a protected version, so that is tried first.
            let secure = address.replacen("http://", "https://", 1);
            if self.tried.borrow_mut().insert(secure.clone(), address.to_owned()).is_some() {
                page.loading.set(false);
                tell(&not_protected(tab, address));
                return false;
            }
            let web = web.clone();
            self.soon(move |_| go(&web, &secure));
            return false;
        }
        if let Some(why) = safety::site_warning(&site) {
            page.loading.set(false);
            tell(&Event::Stopped { tab, address: address.to_owned(), why, can_accept: true });
            return false;
        }
        true
    }
}

fn go(web: &ICoreWebView2, address: &str) {
    // SAFETY: the words outlive the call.
    let _ = unsafe { web.Navigate(&HSTRING::from(address)) };
}

fn address(web: &ICoreWebView2) -> String {
    // SAFETY: the call fills in one answer.
    words(|text| unsafe { web.Source(text) })
}

/// What every page is allowed. `whole` is for one with a window of its own.
///
/// SAFETY: to be called on the thread that made the page.
unsafe fn settings(web: &ICoreWebView2, whole: bool) -> Result<()> {
    // SAFETY: plain switches.
    unsafe {
        let all = web.Settings()?;
        all.SetAreDevToolsEnabled(false)?;
        // Menus and boxes of the engine's own would open outside the page.
        all.SetAreDefaultContextMenusEnabled(false)?;
        all.SetAreDefaultScriptDialogsEnabled(whole)?;
        all.SetIsStatusBarEnabled(false)?;
        all.SetIsZoomControlEnabled(whole)?;
        all.SetIsBuiltInErrorPageEnabled(whole)?;
        all.SetIsWebMessageEnabled(false)?;
        all.cast::<ICoreWebView2Settings3>()?.SetAreBrowserAcceleratorKeysEnabled(false)?;
        // SafeSerf has its own places for passwords and for the user's details.
        let filling = all.cast::<ICoreWebView2Settings4>()?;
        filling.SetIsPasswordAutosaveEnabled(false)?;
        filling.SetIsGeneralAutofillEnabled(false)?;
        all.cast::<ICoreWebView2Settings6>()?.SetIsSwipeNavigationEnabled(false)?;
        all.cast::<ICoreWebView2Settings7>()?.SetHiddenPdfToolbarItems(
            COREWEBVIEW2_PDF_TOOLBAR_ITEMS_PRINT | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE_AS | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_FULL_SCREEN | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_MORE_SETTINGS,
        )?;
        let own = web.cast::<ICoreWebView2_13>()?.Profile()?;
        // Companion darkens pages itself when that is wanted, whatever Windows looks like.
        own.SetPreferredColorScheme(COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT)?;
        // Stops advertisers following somebody from one site to another.
        own.cast::<ICoreWebView2Profile3>()?.SetPreferredTrackingPreventionLevel(COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED)
    }
}

/// Everything our scripts need in one session, for pages that open from now on.
fn prepare_session(web: &ICoreWebView2, session: &str, tab: Tab) {
    // Waits for the page, as the other scripts expect it to be there.
    let later = |script: &str| format!("(() => {{ const go = () => {{ {script}\n }}; document.readyState === 'loading' ? addEventListener('DOMContentLoaded', go, {{ once: true }}) : go(); }})();");
    let extra = include_str!("extra.js").replace("TAB;", &format!("{tab};")).replace("BARS", &Value::from(include_str!("../bars.css")).to_string());
    let own = [extra, later(&format!("if (window === window.top) {{ {} }}", include_str!("../page.js"))), later(include_str!("../cookies.js"))].join("\n");
    engine::tell(web, session, "Page.enable", &json!({}));
    engine::tell(web, session, "Page.addScriptToEvaluateOnNewDocument", &json!({ "source": own, "worldName": APART, "runImmediately": !session.is_empty() }));
    engine::tell(web, session, "Page.addScriptToEvaluateOnNewDocument", &json!({ "source": include_str!("../frames.js"), "runImmediately": !session.is_empty() }));
    // The engine would open a window of its own to print.
    let print = "window.print = new Proxy(window.print, { apply() { dispatchEvent(new Event('companion-print')); } });";
    engine::tell(web, session, "Page.addScriptToEvaluateOnNewDocument", &json!({ "source": print, "runImmediately": !session.is_empty() }));
    engine::tell(web, session, "Page.setInterceptFileChooserDialog", &json!({ "enabled": true }));
    // Parts of a page that belong to another website are kept in a program of their own.
    engine::tell(web, session, "Target.setAutoAttach", &json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }));
}

fn cookie_rule(web: &ICoreWebView2, session: &str, allow: bool) {
    // The rule only reaches what is sent and fetched while this is on. Nothing is
    // kept in memory for it, and pages can't tell.
    engine::tell(web, session, "Network.enable", &json!({ "maxTotalBufferSize": 0, "maxResourceBufferSize": 0 }));
    engine::tell(web, session, "Network.setCookieControls", &json!({ "enableThirdPartyCookieRestriction": !allow, "disableThirdPartyCookieMetadata": !allow, "disableThirdPartyCookieHeuristics": !allow }));
}

/// SAFETY: to be called on the thread that made the page.
unsafe fn download(about: &ICoreWebView2DownloadStartingEventArgs, folder: &Path) -> Result<()> {
    // SAFETY: each call fills in one answer, and the engine keeps the handler.
    unsafe {
        let suggested = PathBuf::from(words(|text| about.ResultFilePath(text))).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some(path) = place_for(folder, &suggested) else {
            tell(&Event::NotSaved { name: if suggested.is_empty() { "this file".into() } else { suggested } });
            return about.SetCancel(true);
        };
        about.SetResultFilePath(&HSTRING::from(path.as_path()))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut token = 0;
        about.DownloadOperation()?.add_StateChanged(&StateChangedEventHandler::create(Box::new(move |file, _| {
            let Some(file) = file else { return Ok(()) };
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            file.State(&mut state)?;
            match state {
                COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => tell(&Event::Saved { name: name.clone() }),
                COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => tell(&Event::NotSaved { name: name.clone() }),
                _ => {}
            }
            Ok(())
        })), &mut token)
    }
}

/// A picture that is no larger than an assistant needs.
fn smaller(jpeg: &str) -> Option<String> {
    let picture = image::load_from_memory(&STANDARD.decode(jpeg).ok()?).ok()?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.thumbnail(1280, 1280).write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75)).ok()?;
    Some(STANDARD.encode(out.into_inner()))
}

fn write_at(file: &std::fs::File, mut bytes: &[u8], mut place: u64) -> bool {
    while !bytes.is_empty() {
        match file.seek_write(bytes, place) {
            Ok(count) if count > 0 => {
                bytes = &bytes[count..];
                place += count as u64;
            }
            _ => return false,
        }
    }
    true
}
