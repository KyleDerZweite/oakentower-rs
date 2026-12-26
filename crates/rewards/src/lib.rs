//! Presents, chests and item merges outside of fights.
//!
//! Opening a container draws ordered [`Offers`], and [`Offers::choose`] takes one of them.
//! [`merge`](merge::merge) combines copies of an item and names the chest it grants.

pub mod merge;
mod open;

pub use open::{Offers, OpenContext, OpenError, RarityPools, open_chest, open_present};
