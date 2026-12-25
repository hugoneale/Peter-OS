//! On Linux the pages are a program of their own. On Windows they are part of
//! CompanionDesktop.exe, which starts itself again to show them.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    companion_browser::run(&args);
}
