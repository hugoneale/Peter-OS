//! The engine shows a few things in windows of its own, such as the words that
//! come up when the mouse rests on something. It believes that the page is in the
//! corner of the screen, so they would come up there, over whatever is open. They
//! are kept out of sight here. Lists and questions are shown by the main screen.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{
            CWPRETSTRUCT, CallNextHookEx, GetClassNameW, HHOOK, SetWindowsHookExW, UnhookWindowsHookEx, WH_CALLWNDPROCRET, WM_CREATE, WM_NCCREATE, WM_SHOWWINDOW, WM_WINDOWPOSCHANGING,
        },
    },
    core::BOOL,
};

/// Windows are hidden for as long as this is kept.
pub struct Hidden(HHOOK);

/// Hides every window that the engine makes on this thread from now on.
pub fn hide() -> Option<Hidden> {
    // SAFETY: the function below lasts as long as the program, and is only for this thread.
    unsafe { SetWindowsHookExW(WH_CALLWNDPROCRET, Some(happened), None, GetCurrentThreadId()) }.ok().map(Hidden)
}

impl Drop for Hidden {
    fn drop(&mut self) {
        // SAFETY: it is ours, and is taken away once.
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

unsafe extern "system" fn happened(code: i32, with: WPARAM, about: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: Windows promises this structure for this kind of news.
        let news = unsafe { &*(about.0 as *const CWPRETSTRUCT) };
        // All of these come before a window can be seen.
        if [WM_NCCREATE, WM_CREATE, WM_WINDOWPOSCHANGING, WM_SHOWWINDOW].contains(&news.message) && is_the_engines(news.hwnd) {
            let yes = BOOL(1);
            // SAFETY: the answer outlives the call, and its size is right.
            let _ = unsafe { DwmSetWindowAttribute(news.hwnd, DWMWA_CLOAK, (&raw const yes).cast(), size_of::<BOOL>() as u32) };
        }
    }
    // SAFETY: passes on what Windows gave us.
    unsafe { CallNextHookEx(None, code, with, about) }
}

fn is_the_engines(window: HWND) -> bool {
    let mut name = [0; 32];
    // SAFETY: writes no more than fits.
    let long = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..long.max(0) as usize]).starts_with("Chrome_WidgetWin")
}
