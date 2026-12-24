//! Letters, spreadsheets and slides, by LibreOffice's own engine but without any
//! of its windows. The main screen draws the buttons, and tells this program
//! what to do through a pipe.

#[cfg(target_os = "linux")]
mod engine;
#[cfg(target_os = "linux")]
mod kit;

fn main() {
    #[cfg(target_os = "linux")]
    engine::run();
}
