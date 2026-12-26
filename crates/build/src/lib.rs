//! Reads the build codes that players copy from the game, and writes them.
//!
//! [`decode`] turns a code into a [`Build`] and [`Build::to_board`] into the board of a fight.
//! [`Build::from_board`] and [`encode`] go the other way. The name and profile of the player who
//! copied the code are dropped.

mod board;
mod build;
mod decode;
mod encode;
mod error;
mod names;
mod text;

pub use build::{Build, BuildItem, BuildStats, RunStats};
pub use decode::{Decoded, decode};
pub use encode::{CodeDate, encode};
pub use error::{DecodeError, ExportError, Warning};
