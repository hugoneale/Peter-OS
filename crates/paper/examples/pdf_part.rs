//! Stands in for `CompanionDesktop.exe --part pdf` when the tests run on
//! Windows, where a test program can't start itself again as the part.

fn main() {
    #[cfg(windows)]
    companion_paper::part(&std::env::args().skip(3).collect::<Vec<_>>());
}
