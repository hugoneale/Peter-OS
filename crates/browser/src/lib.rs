//! SafeSerf's pages. This program draws only the web page itself. The tabs,
//! buttons and warnings around it belong to the main screen, which tells this
//! one what to do through a pipe.

#[cfg(target_os = "linux")]
mod browser;
#[cfg(target_os = "linux")]
mod checks;
#[cfg(target_os = "linux")]
mod hands;
mod shared;
#[cfg(target_os = "linux")]
mod unseen;
#[cfg(windows)]
mod windows;

/// Arguments: the data folder, the downloads folder, and the file for pictures.
#[cfg(target_os = "linux")]
pub use browser::run;
#[cfg(windows)]
pub use self::windows::{run, whole};
