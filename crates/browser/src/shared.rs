//! What is the same whichever engine draws the pages.

use companion_core::{
    browse::{CookieQuestion, Event, Login, PageBox, Part, RobotCheck, Tab, host},
    details::Form,
    files::Kind,
};
use std::{io::Write, path::{Path, PathBuf}};

/// The name of the private space our script runs in.
pub const APART: &str = "companion";
pub const MOST_TABS: usize = 12;
/// How many pictures of a page may be on their way to the screen at once.
pub const PICTURES: u32 = 2;
pub const NOT_OPENED: &str = "I could not open this page. The address may be wrong, or the internet may be off.";
pub const NOT_PROVED: &str = "This website could not prove who it is, so I have not opened it. Please do not type anything private there.";
pub const STOPPED: &str = "This page stopped working. Press Try again.";
/// The words a person would see, up to a sensible length.
pub const WORDS: &str = "(document.body ? document.body.innerText : '').replace(/\\n\\s*\\n+/g, '\\n').slice(0, 12000)";

/// False when the main screen has gone.
pub fn tell(event: &Event) -> bool {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(event).unwrap_or_default();
    writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
}

pub fn not_protected(tab: Tab, address: &str) -> Event {
    let why = "This website does not protect what you type or read, so other people could see it.".into();
    Event::Stopped { tab, address: address.into(), why, can_accept: true }
}

pub fn is_this_computer(site: &str) -> bool {
    let name = site.split(':').next().unwrap_or_default();
    name == "localhost" || name == "127.0.0.1"
}

/// What a message from our script on the page means.
pub fn heard(tab: Tab, message: &serde_json::Value, address: &str) -> Option<Event> {
    if let Some(there) = message["box"].as_bool() {
        return Some(Event::PasswordBox { tab, there });
    }
    if !message["form"].is_null() {
        let form = serde_json::from_value::<Form>(message["form"].clone()).ok();
        return Some(Event::Form { tab, form });
    }
    if message["filled"].is_object() {
        let boxes = message["filled"]["boxes"].as_u64().unwrap_or_default() as u32;
        return Some(Event::Filled { tab, boxes, password: message["filled"]["password"] == true });
    }
    if message["robot"].is_string() {
        let check = match message["robot"].as_str() {
            Some("inside") => Some(RobotCheck::Inside),
            Some("own") => Some(RobotCheck::Own),
            _ => None,
        };
        return Some(Event::RobotCheck { tab, check });
    }
    if message["typing"].is_object() {
        return serde_json::from_value::<PageBox>(message["typing"].clone()).ok().map(|place| Event::Typing { tab, place });
    }
    if message["parts"].is_array() {
        return serde_json::from_value::<Vec<Part>>(message["parts"].clone()).ok().map(|parts| Event::Outline { tab, parts });
    }
    if let Some(state) = message["cookies"].as_str() {
        let question = match state {
            "asking" => CookieQuestion::YesOrNo,
            "only-yes" => CookieQuestion::OnlyYes,
            "stuck" => CookieQuestion::Stuck,
            _ => CookieQuestion::Gone,
        };
        return Some(Event::CookieQuestion { tab, question });
    }
    let part = |name: &str| message[name].as_str().unwrap_or_default().chars().take(500).collect::<String>();
    let login = Login { host: part("host"), user: part("user"), password: part("password") };
    // Passwords are only kept for protected sites.
    let protected = address.starts_with("https://") || host(address).is_some_and(is_this_computer);
    (protected && !login.password.is_empty()).then_some(Event::SignedIn { tab, login })
}

/// Compares a new picture of a page with what was sent last, `drawn`, which it
/// then becomes. Puts the rows that differ in `out`, in the order of colours that
/// the main screen uses, and says which rows they are.
pub fn different(data: &[u8], row: usize, (width, height): (u32, u32), whole: bool, drawn: &mut (Vec<u8>, (u32, u32)), out: &mut Vec<u8>) -> Option<(usize, usize)> {
    let line = width as usize * 4;
    if whole {
        *drawn = (vec![0; line * height as usize], (width, height));
    }
    let old = &mut drawn.0;
    let differs = |y: &usize| data[y * row..y * row + line] != old[y * line..(y + 1) * line];
    let (top, bottom) = if whole {
        (0, height as usize)
    } else {
        let top = (0..height as usize).find(differs)?;
        (top, (top..height as usize).rfind(differs).unwrap_or(top) + 1)
    };
    out.resize((bottom - top) * line, 0);
    for (y, out) in (top..bottom).zip(out.chunks_exact_mut(line)) {
        let new = &data[y * row..y * row + line];
        old[y * line..(y + 1) * line].copy_from_slice(new);
        for (out, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(new.as_chunks::<4>().0) {
            // From blue, green, red to red, green, blue, several at a time.
            let p = u32::from_le_bytes(*p);
            *out = (0xff00_0000 | (p >> 16 & 0xff) | (p & 0xff00) | (p & 0xff) << 16).to_le_bytes();
        }
    }
    Some((top, bottom))
}

/// Only documents and pictures may be saved. Programs never are.
pub fn place_for(folder: &Path, suggested: &str) -> Option<PathBuf> {
    let clean: String = suggested.chars().filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c)).take(120).collect();
    let name = Path::new(clean.trim_start_matches('.').trim());
    Kind::of(name)?;
    std::fs::create_dir_all(folder).ok()?;
    let (stem, ext) = (name.file_stem()?.to_string_lossy(), name.extension()?.to_string_lossy());
    let names = std::iter::once(format!("{stem}.{ext}")).chain((2..1000).map(|n| format!("{stem} {n}.{ext}")));
    names.map(|name| folder.join(name)).find(|path| !path.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rows_that_changed_are_sent() {
        // Two dots across and three down, with four spare bytes after each row.
        let mut page = vec![0u8; 3 * 12];
        let (mut drawn, mut out) = (Default::default(), Vec::new());
        assert_eq!(different(&page, 12, (2, 3), true, &mut drawn, &mut out), Some((0, 3)));
        assert_eq!(different(&page, 12, (2, 3), false, &mut drawn, &mut out), None);
        page[12..16].copy_from_slice(&[1, 2, 3, 255]);
        page[8] = 9;
        assert_eq!(different(&page, 12, (2, 3), false, &mut drawn, &mut out), Some((1, 2)));
        assert_eq!(out, [3, 2, 1, 255, 0, 0, 0, 255]);
    }
}
