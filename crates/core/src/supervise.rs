//! Decides what happens when the Companion window closes or fails. The rule that
//! matters: a fault must always end at a working Windows desktop.

use std::time::{Duration, Instant};

/// The window closed because the user chose to go back to Windows.
pub const EXIT_TO_WINDOWS: i32 = 0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Graphics {
    OpenGl,
    Alternative,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Next {
    ShowWindows,
    TryAgain(Graphics),
    /// Too many failures. Show Windows, and stop replacing it.
    GiveUp,
}

pub struct Supervisor {
    graphics: Graphics,
    failures: Vec<Instant>,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self { graphics: Graphics::OpenGl, failures: Vec::new() }
    }
}

impl Supervisor {
    const WINDOW: Duration = Duration::from_secs(120);
    const MOST_FAILURES: usize = 4;

    pub fn graphics(&self) -> Graphics {
        self.graphics
    }

    /// For trying a new version again before it is blamed for the graphics driver.
    pub fn other_graphics(&mut self) {
        self.graphics = match self.graphics {
            Graphics::OpenGl => Graphics::Alternative,
            Graphics::Alternative => Graphics::OpenGl,
        };
    }

    pub fn closed(&mut self, code: Option<i32>, ran_for: Duration, now: Instant) -> Next {
        if code == Some(EXIT_TO_WINDOWS) {
            return Next::ShowWindows;
        }
        self.failures.retain(|at| now.duration_since(*at) < Self::WINDOW);
        self.failures.push(now);
        if self.failures.len() >= Self::MOST_FAILURES {
            return Next::GiveUp;
        }
        // Failing straight away usually means the graphics driver is at fault.
        if ran_for < Duration::from_secs(10) {
            self.other_graphics();
        }
        Next::TryAgain(self.graphics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const QUICK: Duration = Duration::from_secs(1);

    #[test]
    fn repeated_failure_ends_at_windows() {
        let mut s = Supervisor::default();
        let now = Instant::now();
        assert_eq!(s.closed(Some(101), QUICK, now), Next::TryAgain(Graphics::Alternative));
        assert_eq!(s.closed(Some(101), QUICK, now), Next::TryAgain(Graphics::OpenGl));
        assert_eq!(s.closed(None, QUICK, now), Next::TryAgain(Graphics::Alternative));
        assert_eq!(s.closed(Some(1), QUICK, now), Next::GiveUp);
    }

    #[test]
    fn rare_failures_never_give_up() {
        let mut s = Supervisor::default();
        let start = Instant::now();
        for hour in 0..20 {
            let now = start + Duration::from_secs(hour * 3600);
            assert_eq!(s.closed(Some(101), Duration::from_secs(3600), now), Next::TryAgain(Graphics::OpenGl));
        }
        assert_eq!(s.closed(Some(0), QUICK, start), Next::ShowWindows);
    }
}
