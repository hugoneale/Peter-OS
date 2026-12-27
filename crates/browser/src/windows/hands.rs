//! Passes the mouse and keyboard on to a page. The page is never a window of its
//! own, so it can't be misplaced, covered or left without the keyboard.

use companion_core::browse::Key;
use serde_json::{Value, json};
use windows::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;

/// The number Windows has for a key, its name on the web, and what it types.
fn known(name: &str) -> Option<(u32, &'static str, &'static str)> {
    Some(match name {
        "Up" => (0x26, "ArrowUp", ""),
        "Down" => (0x28, "ArrowDown", ""),
        "Left" => (0x25, "ArrowLeft", ""),
        "Right" => (0x27, "ArrowRight", ""),
        "Page_Up" => (0x21, "PageUp", ""),
        "Page_Down" => (0x22, "PageDown", ""),
        "Home" => (0x24, "Home", ""),
        "End" => (0x23, "End", ""),
        "Return" => (0x0d, "Enter", "\r"),
        "Tab" => (0x09, "Tab", ""),
        "Escape" => (0x1b, "Escape", ""),
        "BackSpace" => (0x08, "Backspace", ""),
        "Delete" => (0x2e, "Delete", ""),
        "Insert" => (0x2d, "Insert", ""),
        "space" => (0x20, "Space", " "),
        _ => return None,
    })
}

/// What `Input.dispatchKeyEvent` needs for this key.
pub fn key(key: &Key) -> Option<Value> {
    let held = u32::from(key.alt) | u32::from(key.ctrl) << 1 | u32::from(key.shift) << 3;
    let (number, code, name, text) = match known(&key.name) {
        Some((number, code, text)) => (number, code.to_owned(), if text == " " { " " } else { code }.to_owned(), text),
        None => {
            let letter = key.name.chars().next().filter(|letter| key.name.len() == 1 && letter.is_ascii_alphanumeric())?.to_ascii_uppercase();
            (letter as u32, format!("{}{letter}", if letter.is_ascii_digit() { "Digit" } else { "Key" }), key.name.clone(), "")
        }
    };
    let text = if key.ctrl || key.alt { "" } else { text };
    let kind = if !key.down { "keyUp" } else if text.is_empty() { "rawKeyDown" } else { "keyDown" };
    let mut event = json!({ "type": kind, "modifiers": held, "windowsVirtualKeyCode": number, "nativeVirtualKeyCode": number, "code": code, "key": name });
    if key.down && !text.is_empty() {
        event["text"] = text.into();
    }
    Some(event)
}

/// One letter that was typed, as a key going down and coming up.
pub fn letter(letter: char) -> [Value; 2] {
    let mut two = [0; 2];
    let one = letter.encode_utf16(&mut two);
    // SAFETY: only looks at the keyboard's own table.
    let scan = if one.len() == 1 { unsafe { VkKeyScanW(one[0]) } } else { -1 };
    let (number, held) = if scan == -1 { (0, 0) } else { (scan & 0xff, if scan & 0x100 != 0 { 8 } else { 0 }) };
    let event = |kind: &str| json!({ "type": kind, "modifiers": held, "windowsVirtualKeyCode": number, "nativeVirtualKeyCode": number, "key": letter.to_string() });
    let mut down = event("keyDown");
    down["text"] = letter.to_string().into();
    [down, event("keyUp")]
}

/// One of the editing commands: Copy, Cut, Paste or SelectAll.
pub fn edit(what: &str) -> Option<Value> {
    let (letter, name) = match what {
        "Copy" => ('C', "copy"),
        "Cut" => ('X', "cut"),
        "Paste" => ('V', "paste"),
        "SelectAll" => ('A', "selectAll"),
        _ => return None,
    };
    let number = letter as u32;
    Some(json!({ "type": "rawKeyDown", "modifiers": 2, "windowsVirtualKeyCode": number, "nativeVirtualKeyCode": number, "code": format!("Key{letter}"), "key": letter.to_ascii_lowercase().to_string(), "commands": [name] }))
}

/// A part of a turn of the wheel in the whole numbers that Windows uses, and
/// what is left over for next time.
pub fn wheel(clicks: f64, left: &mut f64) -> i32 {
    let all = clicks * 120.0 + *left;
    let whole = all.trunc();
    *left = all - whole;
    whole as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_turns_of_the_wheel_are_not_lost() {
        let mut left = 0.0;
        let moved: i32 = (0..1000).map(|_| wheel(0.003, &mut left)).sum();
        assert!((359..=360).contains(&moved), "{moved}");
        assert_eq!(wheel(-1.0, &mut 0.0), -120);
    }

    #[test]
    fn keys_have_the_names_that_websites_know() {
        let press = |name: &str, ctrl| key(&Key { name: name.into(), down: true, ctrl, shift: false, alt: false }).unwrap();
        assert_eq!((press("Return", false)["key"].as_str(), press("Return", false)["text"].as_str()), (Some("Enter"), Some("\r")));
        assert_eq!((press("space", false)["key"].as_str(), press("space", false)["code"].as_str()), (Some(" "), Some("Space")));
        let find = press("f", true);
        assert_eq!((find["code"].as_str(), find["modifiers"].as_u64(), find["type"].as_str()), (Some("KeyF"), Some(2), Some("rawKeyDown")));
        assert_eq!(edit("Paste").unwrap()["commands"][0], "paste");
    }
}
