//! A video call, or a service with films, music or television, on the whole
//! screen. It has a window of its own, because the big services lock their films
//! so that no picture can be taken of them. Companion's Home button stays on top.

use super::{engine, prepare, settings};
use std::{cell::RefCell, path::Path};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics, PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SetForegroundWindow, WM_CLOSE, WM_DESTROY,
            WM_SETFOCUS, WM_SIZE, WNDCLASSW, WS_EX_APPWINDOW, WS_POPUP, WS_VISIBLE,
        },
    },
    core::{HSTRING, Interface, Result, w},
};

thread_local! {
    static SHOWN: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
}

unsafe extern "system" fn heard(window: HWND, message: u32, with: WPARAM, more: LPARAM) -> LRESULT {
    let shown = SHOWN.with(|slot| slot.borrow().clone());
    // SAFETY: the window is ours, and the page is used on the thread that made it.
    unsafe {
        match message {
            WM_SIZE => {
                let mut size = RECT::default();
                if let Some(shown) = shown.filter(|_| GetClientRect(window, &mut size).is_ok()) {
                    let _ = shown.SetBounds(size);
                }
            }
            WM_SETFOCUS => {
                if let Some(shown) = shown {
                    let _ = shown.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_CLOSE => {
                // Closed properly, so that the others in a call see that it has ended.
                if let Some(shown) = SHOWN.with(|slot| slot.borrow_mut().take()) {
                    let _ = shown.Close();
                }
                let _ = DestroyWindow(window);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, with, more),
        }
    }
    LRESULT(0)
}

/// Arguments: the address, the folder for its settings, and "camera" for a call.
pub fn whole(args: &[String]) {
    let [address, folder, rest @ ..] = args else { return };
    if !address.starts_with("https://") {
        return;
    }
    let Ok(_queue) = prepare() else { return };
    if open(address, Path::new(folder), rest.iter().any(|one| one == "camera")).is_ok() {
        super::messages();
    }
}

fn open(address: &str, folder: &Path, camera: bool) -> Result<()> {
    // SAFETY: the class lasts as long as the program, and the window is ours.
    let window = unsafe {
        let program = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: program.into(), lpszClassName: w!("CompanionWhole"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
        RegisterClassW(&class);
        let title = if camera { w!("Companion call") } else { w!("Companion show") };
        CreateWindowExW(WS_EX_APPWINDOW, class.lpszClassName, title, WS_POPUP | WS_VISIBLE, 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), None, None, Some(program.into()), None)?
    };
    let to = address.to_owned();
    let started = engine::start(folder, &folder.join("pages"), "--autoplay-policy=no-user-gesture-required", move |found| {
        let made = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, shown| {
            let ready = result.and_then(|()| shown.ok_or_else(windows::core::Error::empty)).and_then(|shown| fill(window, shown, &to, camera));
            if ready.is_err() {
                // SAFETY: only leaves a message.
                unsafe { PostQuitMessage(1) };
            }
            Ok(())
        }));
        // SAFETY: the window lasts longer than the page.
        if !found.is_some_and(|engine| unsafe { engine.CreateCoreWebView2Controller(window, &made) }.is_ok()) {
            // SAFETY: only leaves a message.
            unsafe { PostQuitMessage(1) };
        }
    });
    if started { Ok(()) } else { Err(windows::core::Error::empty()) }
}

fn fill(window: HWND, shown: ICoreWebView2Controller, address: &str, camera: bool) -> Result<()> {
    // SAFETY: on the thread that made the page. The engine keeps each handler.
    unsafe {
        let web = shown.CoreWebView2()?;
        settings(&web, true)?;
        let mut token = 0;
        web.add_PermissionRequested(&PermissionRequestedEventHandler::create(Box::new(move |_, about| {
            let Some(about) = about else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
            about.PermissionKind(&mut kind)?;
            // The user has just been told that they will be seen and heard.
            let allow = camera && [COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE].contains(&kind) || kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY;
            about.SetState(if allow { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY })
        })), &mut token)?;
        // Everything stays in this one window, where the Home button is.
        web.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(|web, about| {
            let (Some(web), Some(about)) = (web, about) else { return Ok(()) };
            about.SetHandled(true)?;
            let to = engine::words(|text| about.Uri(text));
            if to.starts_with("https://") && engine::truth(|answer| about.IsUserInitiated(answer)) {
                web.Navigate(&HSTRING::from(to))?;
            }
            Ok(())
        })), &mut token)?;
        web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(&DownloadStartingEventHandler::create(Box::new(|_, about| about.map_or(Ok(()), |about| about.SetCancel(true)))), &mut token)?;
        web.cast::<ICoreWebView2_18>()?.add_LaunchingExternalUriScheme(&LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, about| about.map_or(Ok(()), |about| about.SetCancel(true)))), &mut token)?;
        let mut size = RECT::default();
        GetClientRect(window, &mut size)?;
        shown.SetBounds(size)?;
        web.Navigate(&HSTRING::from(address))?;
        let _ = SetForegroundWindow(window);
        let _ = shown.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        SHOWN.with(|slot| *slot.borrow_mut() = Some(shown));
        Ok(())
    }
}
