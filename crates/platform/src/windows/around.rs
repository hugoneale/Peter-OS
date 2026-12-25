//! Not built for Windows yet. Each says where to find it instead.

use crate::{Network, Online, Result};
use std::path::Path;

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

/// SafeSerf's pages open in the usual browser on Windows already.
pub fn other_browser() -> Option<&'static str> {
    None
}

pub fn open_in_other_browser(address: &str) -> Result<()> {
    super::open_web(address)
}

pub fn can_call() -> bool {
    false
}

pub struct Call;

impl Call {
    pub fn is_open(&mut self) -> bool {
        false
    }
}

pub fn open_call(_: &str, _: &Path) -> Result<Call> {
    Err("Video calls are not ready on Windows yet.".into())
}

pub fn about_computer() -> String {
    "Windows".into()
}

pub fn open_show(_: &str, _: &Path) -> Result<Call> {
    Err("Opening this on the whole screen is not ready on Windows yet.".into())
}

/// Films are not played by Companion on Windows yet.
pub fn keep_awake(_on: bool) {}
