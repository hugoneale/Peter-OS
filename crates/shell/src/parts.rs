//! The parts of Companion that run by themselves, so that a fault in a web page,
//! a film or a document can never take the screen down. On Linux each is a
//! program beside this one. On Windows, Companion is one file that starts itself
//! again.

use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Pages,
    Player,
    Office,
}

#[cfg(target_os = "linux")]
pub fn part(which: Part) -> Option<Command> {
    let name = match which {
        Part::Pages => "companion-safeserf",
        Part::Player => "companion-player",
        Part::Office => "companion-office",
    };
    let here = std::env::current_exe().ok()?;
    [here.with_file_name(name), std::path::Path::new("/usr/libexec/companion-desktop").join(name)].into_iter().find(|path| path.is_file()).map(Command::new)
}

#[cfg(windows)]
pub fn part(which: Part) -> Option<Command> {
    let name = match which {
        Part::Pages => "pages",
        Part::Player => "player",
        Part::Office => "office",
    };
    let mut command = Command::new(whole()?);
    command.args(["--part", name]);
    Some(command)
}

/// The program that has the parts, which is this one.
#[cfg(all(windows, not(test)))]
fn whole() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()
}

/// A test is not Companion, so it starts the real one, which cargo has built
/// beside it for `tests/parts.rs`.
#[cfg(all(windows, test))]
pub fn whole() -> Option<std::path::PathBuf> {
    let test = std::env::current_exe().ok()?;
    Some(test.ancestors().skip(2).map(|folder| folder.join("CompanionDesktop.exe")).find(|path| path.is_file()).expect("CompanionDesktop.exe has been built: run all the tests of companion_shell, not only those in the program"))
}

/// Whether this copy was started as one of the parts. It has then finished.
pub fn was_part(args: &[String]) -> bool {
    let [first, which, rest @ ..] = args else { return false };
    if first != "--part" {
        return false;
    }
    companion_core::log::start_part(match which.as_str() {
        "pages" => "pages",
        "whole" => "call",
        "player" => "player",
        "office" => "office",
        "pdf" => "pdf",
        _ => "part",
    });
    #[cfg(windows)]
    match which.as_str() {
        "pages" => companion_browser::run(rest),
        "whole" => companion_browser::whole(rest),
        "player" => companion_player::run(rest.iter().map(Into::into).collect()),
        "office" => companion_office::run(rest.iter().map(Into::into).collect()),
        "pdf" => companion_paper::part(rest),
        _ => {}
    }
    #[cfg(not(windows))]
    let _ = (which, rest);
    true
}
