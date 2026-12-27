//! Starting WebView2, and talking to the pages in it the way its own developer
//! tools do. That is the only way to keep our scripts where a page can't see them.

use crate::shared::APART;
use serde_json::{Value, json};
use std::{path::Path, sync::OnceLock};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CoreWebView2EnvironmentOptions, CreateCoreWebView2EnvironmentCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
    Microsoft::Web::WebView2::Win32::*, take_pwstr,
};
use windows::{
    Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW},
    core::{BOOL, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Result, s},
};

/// Microsoft's own small part that finds WebView2. It is kept inside this
/// program, so that Companion stays one file.
const LOADER: &[u8] = include_bytes!("WebView2Loader.dll");

type Create = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut std::ffi::c_void, *mut std::ffi::c_void) -> HRESULT;

fn loader(data: &Path) -> Option<Create> {
    static FOUND: OnceLock<Option<Create>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let place = data.join("WebView2Loader.dll");
        // Written afresh, unless it is right already or in use by another part of us.
        if std::fs::read(&place).ok().as_deref() != Some(LOADER) {
            std::fs::create_dir_all(data).ok()?;
            std::fs::write(&place, LOADER).ok()?;
        }
        // SAFETY: the file is Microsoft's, checked above, and this is the type it documents.
        unsafe {
            let library = LoadLibraryW(&HSTRING::from(place.as_path())).ok()?;
            GetProcAddress(library, s!("CreateCoreWebView2EnvironmentWithOptions")).map(|found| std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(found))
        }
    })
}

/// Calls back once with the engine, or with nothing if it can't be used here.
pub fn start(data: &Path, folder: &Path, arguments: &str, ready: impl FnOnce(Option<ICoreWebView2Environment>) + 'static) -> bool {
    let Some(create) = loader(data) else { return false };
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: nobody else has the options yet.
    unsafe {
        options.set_additional_browser_arguments(arguments.to_owned());
        options.set_language("en-GB".into());
        options.set_enable_tracking_prevention(true);
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, engine| {
        ready(result.ok().and(engine));
        Ok(())
    }));
    // SAFETY: everything outlives the call, and the engine keeps its own hold on both objects.
    unsafe { create(PCWSTR::null(), PCWSTR(HSTRING::from(folder).as_ptr()), options.as_raw(), handler.as_raw()) }.is_ok()
}

/// Words that a call hands over to us.
pub fn words(ask: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut text = PWSTR::null();
    if ask(&mut text).is_ok() && !text.is_null() { take_pwstr(text) } else { String::new() }
}

pub fn truth(ask: impl FnOnce(*mut BOOL) -> Result<()>) -> bool {
    let mut answer = BOOL(0);
    ask(&mut answer).is_ok() && answer.as_bool()
}

/// One frame of a page may live in a program of its own, called a session here.
/// The page itself is the empty one.
pub fn call(web: &ICoreWebView2, session: &str, method: &str, with: &Value, then: impl FnOnce(Option<Value>) + 'static) {
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, answer| {
        then(result.ok().and_then(|()| serde_json::from_str(&answer).ok()));
        Ok(())
    }));
    let (method, with) = (HSTRING::from(method), HSTRING::from(with.to_string()));
    // SAFETY: the words outlive the call.
    let _ = unsafe {
        if session.is_empty() {
            web.CallDevToolsProtocolMethod(&method, &with, &handler)
        } else {
            web.cast::<ICoreWebView2_11>().and_then(|web| web.CallDevToolsProtocolMethodForSession(&HSTRING::from(session), &method, &with, &handler))
        }
    };
}

pub fn tell(web: &ICoreWebView2, session: &str, method: &str, with: &Value) {
    call(web, session, method, with, |_| {});
}

/// `heard` gets the session and what happened.
pub fn listen(web: &ICoreWebView2, event: &str, heard: impl Fn(&str, Value) + 'static) -> Result<()> {
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, about| {
        let Some(about) = about else { return Ok(()) };
        // SAFETY: each call hands over words that are then let go of.
        let (session, with) = unsafe { (about.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>().map(|about| words(|text| about.SessionId(text))).unwrap_or_default(), words(|text| about.ParameterObjectAsJson(text))) };
        if let Ok(with) = serde_json::from_str(&with) {
            heard(&session, with);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: the engine keeps its own hold on the handler.
    unsafe { web.GetDevToolsProtocolEventReceiver(&HSTRING::from(event))?.add_DevToolsProtocolEventReceived(&handler, &mut token) }
}

/// Runs something in our private space on the page, and passes on the answer.
///
/// The usual way to find that space is to ask for news of every one there is.
/// Robot checks notice that, and then never let anybody through, so this asks
/// for the space by its name instead.
pub fn ask(web: &ICoreWebView2, script: &str, then: impl FnOnce(Value) + 'static) {
    let (page, script) = (web.clone(), script.to_owned());
    call(web, "", "Page.getFrameTree", &json!({}), move |tree| {
        let Some(frame) = tree.as_ref().and_then(|tree| tree["frameTree"]["frame"]["id"].as_str()) else { return then(Value::Null) };
        let next = page.clone();
        call(&page, "", "Page.createIsolatedWorld", &json!({ "frameId": frame, "worldName": APART }), move |space| {
            let Some(space) = space.and_then(|space| space["executionContextId"].as_i64()) else { return then(Value::Null) };
            ask_in(&next, "", space, &script, then);
        });
    });
}

/// Lets our private space in one part of a page talk to this program.
///
/// Asking for this by the name of the space only works for spaces that are there
/// already, unless we also ask for the news described above. So it is done for
/// each part of a page as it opens. Doing it twice does no harm.
pub fn hear(web: &ICoreWebView2, session: &str, frame: &str) {
    let (page, own) = (web.clone(), session.to_owned());
    call(web, session, "Page.createIsolatedWorld", &json!({ "frameId": frame, "worldName": APART }), move |space| {
        let Some(space) = space.and_then(|space| space["executionContextId"].as_i64()) else { return };
        let next = (page.clone(), own.clone());
        call(&page, &own, "Runtime.addBinding", &json!({ "name": "companionTell", "executionContextId": space }), move |_| {
            ask_in(&next.0, &next.1, space, "window.companionHeard?.()", |_| {});
        });
    });
}

/// The same, where the space is known already.
pub fn ask_in(web: &ICoreWebView2, session: &str, space: i64, script: &str, then: impl FnOnce(Value) + 'static) {
    call(web, session, "Runtime.evaluate", &json!({ "expression": script, "contextId": space, "returnByValue": true }), |answer| {
        then(answer.map(|mut answer| answer["result"]["value"].take()).unwrap_or_default());
    });
}
