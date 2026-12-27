//! Letters, spreadsheets and slides, by LibreOffice's own engine but without any
//! of its windows. The main screen draws the buttons, and tells this program
//! what to do through a pipe.

#[cfg(any(target_os = "linux", windows))]
mod engine;
#[cfg(any(target_os = "linux", windows))]
mod kit;

pub fn run(arguments: Vec<std::path::PathBuf>) {
    #[cfg(any(target_os = "linux", windows))]
    engine::run(arguments);
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = arguments;
}
