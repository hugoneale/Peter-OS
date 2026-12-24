//! SafeSerf's pages. This program draws only the web page itself. The tabs,
//! buttons and warnings around it belong to the main screen, which tells this
//! one what to do through a pipe.

#[cfg(target_os = "linux")]
mod browser;
#[cfg(target_os = "linux")]
mod hands;

fn main() {
    #[cfg(target_os = "linux")]
    browser::run();
}
