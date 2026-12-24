//! Plays music and films for Companion Desktop. It is a program of its own, so
//! that a damaged film can never take the screen with it. It has no window: it
//! puts each picture in a file in memory, and the screen shows it.
//!
//! It is told what to do in lines on its input. Asked for a "still", it saves one
//! picture out of a film and leaves.

#[cfg(target_os = "linux")]
mod engine;

fn main() {
    #[cfg(target_os = "linux")]
    engine::run();
}
