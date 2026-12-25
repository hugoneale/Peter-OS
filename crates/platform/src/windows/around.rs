//! Not built for Windows yet. Each says where to find it instead.

use crate::{Network, Online, Result};
use std::{
    path::Path,
    process::{Child, Command},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE},
    },
    core::{PCWSTR, w},
};

const ELSEWHERE: &str = "Please use the bottom right corner of the normal desktop for this.";

pub fn online() -> Online {
    Online { works: true, ..Online::default() }
}

pub fn switch_wifi(_: bool) -> Result<()> {
    Err(ELSEWHERE.into())
}

pub fn networks(_: bool) -> Result<Vec<Network>> {
    Err(ELSEWHERE.into())
}

pub fn join_network(_: &Network, _: &str) -> Result<()> {
    Err(ELSEWHERE.into())
}

pub fn forget_network(_: &str) -> Result<()> {
    Err(ELSEWHERE.into())
}

pub fn volume() -> Option<(u8, bool)> {
    None
}

pub fn set_volume(_: u8, _: bool) -> Result<()> {
    Err(ELSEWHERE.into())
}

pub fn brightness() -> Option<u8> {
    None
}

pub fn set_brightness(_: u8) -> Result<()> {
    Err(ELSEWHERE.into())
}

/// Edge is part of Windows, so it is always there for a website that does not
/// work inside Companion.
pub fn other_browser() -> Option<&'static str> {
    Some("Edge")
}

pub fn open_in_other_browser(address: &str) -> Result<()> {
    super::open_web(address)
}

pub fn can_call() -> bool {
    true
}

/// A video call or a show that is open. It ends when this is dropped.
pub struct Call(Child);

impl Call {
    pub fn is_open(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        // Asked first, so that the others see that it has ended.
        let (id, mut last) = (self.0.id(), None);
        // SAFETY: the windows are only looked at and sent a message.
        unsafe {
            while let Ok(window) = FindWindowExW(None, last, w!("CompanionWhole"), PCWSTR::null()) {
                let mut owner = 0;
                GetWindowThreadProcessId(window, Some(&mut owner));
                if owner == id {
                    let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                last = Some(window);
            }
        }
        for _ in 0..30 {
            if !self.is_open() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Opens a call on the whole screen, with the camera and microphone allowed. The
/// settings folder is only ever used for calls, so nothing else gets that.
pub fn open_call(address: &str, folder: &Path) -> Result<Call> {
    whole_screen(address, folder, true)
}

/// Opens television, films or music on the whole screen, without the camera or
/// microphone. It has its own settings folder, so that people stay signed in.
pub fn open_show(address: &str, folder: &Path) -> Result<Call> {
    whole_screen(address, folder, false)
}

/// Companion starts itself again for this, as a program that only shows one page.
fn whole_screen(address: &str, folder: &Path, camera: bool) -> Result<Call> {
    let failed = || "I could not open that.".to_owned();
    if !super::is_safe_address(address) {
        return Err(failed());
    }
    std::fs::create_dir_all(folder).map_err(|_| failed())?;
    let program = std::env::current_exe().map_err(|_| failed())?;
    Command::new(program).args(["--part", "whole", address]).arg(folder).args(camera.then_some("camera")).spawn().map(Call).map_err(|_| failed())
}

pub fn about_computer() -> String {
    "Windows".into()
}

/// Films are not played by Companion on Windows yet.
pub fn keep_awake(_on: bool) {}
