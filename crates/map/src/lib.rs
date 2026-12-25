//! Turns OpenStreetMap data into a picture of a map. The data comes in square
//! pieces, as vector tiles in the OpenMapTiles arrangement. Drawing them here
//! means that the map follows the user's colours, and that its names are written
//! by the screen, in the user's own letters and size.

mod draw;
mod names;
mod piece;

pub use draw::{Colours, draw};
pub use names::{Class, Name, Near, Subject, names, near, place, road_at, town_at, Placed};
pub use piece::{Piece, open};

/// The closest pieces there are. Closer than this, a part of one is drawn larger.
pub const DEEPEST: u8 = 14;
/// How close the map goes, where houses have their numbers.
pub const CLOSEST: u8 = 18;
pub const FURTHEST: u8 = 4;

/// One square of the world: how close it is, and its column and row.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl Key {
    /// The larger square that this one is in, this many steps further away.
    pub fn above(self, steps: u8) -> Self {
        Self { z: self.z - steps, x: self.x >> steps, y: self.y >> steps }
    }

    /// The piece that holds what is needed to draw this square.
    pub fn source(self) -> Self {
        self.above(self.z.saturating_sub(DEEPEST))
    }
}
