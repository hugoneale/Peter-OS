//! Plays music and films for Companion Desktop. It is a program of its own, so
//! that a damaged film can never take the screen with it. It has no window: it
//! puts each picture in a file, and the screen shows it.
//!
//! It is told what to do in lines on its input. Asked for a "still", it saves one
//! picture out of a film and leaves.

#[cfg(target_os = "linux")]
#[path = "engine.rs"]
mod engine;
#[cfg(windows)]
#[path = "windows/engine.rs"]
mod engine;
#[cfg(windows)]
#[path = "windows/disc.rs"]
mod disc;
#[cfg(windows)]
#[path = "windows/effect.rs"]
mod effect;
#[cfg(any(windows, test))]
#[path = "windows/inside.rs"]
mod inside;
#[cfg(any(target_os = "linux", windows))]
mod film;
#[cfg(any(target_os = "linux", windows))]
#[path = "windows/shape.rs"]
mod shape;

#[cfg(any(target_os = "linux", windows))]
use companion_core::player::Event;
use std::path::PathBuf;

/// Larger covers are not worth the wait.
#[cfg(any(target_os = "linux", windows))]
const LARGEST_COVER: usize = 8_000_000;

pub fn run(arguments: Vec<PathBuf>) {
    #[cfg(any(target_os = "linux", windows))]
    engine::run(arguments);
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = arguments;
}

#[cfg(any(target_os = "linux", windows))]
fn say(event: &Event) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(event).unwrap_or_default();
    // The screen has gone if nobody is reading this.
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

/// A name from inside a file, made safe to show.
#[cfg(any(target_os = "linux", windows))]
fn clean(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_control()).take(120).collect::<String>().trim().to_owned()
}

#[cfg(any(target_os = "linux", windows))]
fn language(code: &str) -> String {
    match code.get(..2).unwrap_or(code) {
        "en" => "English",
        "cy" | "we" => "Welsh",
        "gd" | "gl" => "Gaelic",
        "ga" => "Irish",
        "fr" => "French",
        "de" | "ge" => "German",
        "es" | "sp" => "Spanish",
        "it" => "Italian",
        "pl" | "po" => "Polish",
        "pt" => "Portuguese",
        "pa" => "Punjabi",
        "ur" => "Urdu",
        "hi" => "Hindi",
        "bn" | "be" => "Bengali",
        "gu" => "Gujarati",
        _ => return format!("Language “{code}”"),
    }
    .into()
}
