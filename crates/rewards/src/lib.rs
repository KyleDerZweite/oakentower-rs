//! Presents, chests and item merges outside of fights.
//!
//! Opening a container draws ordered [`Offers`], and [`Offers::choose`] takes one of them.
//! [`chest_chances`] and [`present_chances`] give the chance of every reward without a draw.
//! [`merge`](merge::merge) combines copies of an item and names the chest it grants.

mod chances;
pub mod merge;
mod open;

pub use chances::{RewardChance, chest_chances, present_chances};
pub use open::{Offers, OpenContext, OpenError, RarityPools, open_chest, open_present};
