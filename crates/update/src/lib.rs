//! New versions of Companion, fetched from where they are published, proved to
//! come from its makers, tried beside the old one, and taken back if they fail.
//!
//! 1. `fetch::look` reads the signed notice of the newest version and fetches it.
//! 2. The copy that is running tries the new one from a folder of its own
//!    (`trial`), after putting the user's records by.
//! 3. Only once it has worked is it put where Companion is installed. The copy
//!    before it is kept, for `Go back` and for faults that show later.

pub mod fetch;
pub mod notice;
pub mod place;
pub mod state;
pub mod trial;

pub use notice::{Notice, Version};
pub use state::{Folder, State};

/// This program's own version.
pub fn own() -> Version {
    // For scripts/try-updates.py, which needs two versions of the same program.
    Version::read(option_env!("COMPANION_TEST_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))).expect("the version in Cargo.toml is three numbers")
}

/// Goes up when records are saved in a way that the version before could not
/// read. Going back to an older copy is then not offered, because it would lose
/// what has been written since. While a new version is being tried it does not
/// matter, as the records are put back too.
pub const RECORDS: u32 = 1;

/// The screen closes with this so that the watching process can change copies.
pub const EXIT_TO_UPDATE: i32 = 75;
