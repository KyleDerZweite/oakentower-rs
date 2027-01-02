//! Stable JSON contract of the simulators, for a website, a bot or any other consumer.
//!
//! Every module stands alone. It takes all it needs as input:
//!
//! - [`shop`]: open, reroll, buy, freeze and go to the next day, with prices and chances.
//! - [`loot`]: open chests and presents, once or many times, with the chance of every reward.
//! - [`health`]: XP, income and max HP per level.
//! - [`progression`]: multi-day economy and fight-reward progression state.
//! - [`encounters`]: what a day offers and what an option changes.
//! - [`fight`]: fights between two towers or against the Oak, once or many times.
//! - [`placement`]: the order of the items on a tower that deals the most damage, to a target or the
//!   Oak, or beats a rival.
//! - [`build_code`]: the tower in a code that players copy from the game, and the way back.
//! - [`static_rules`]: all fixed numbers and the rules of every module in one value.
//!
//! No module plays a whole run. A caller that needs one joins the modules in its own loop.
//!
//! Each entry point takes one request and returns one result. [`call`] runs it on JSON text.
//! The types here are separate from those of the simulator crates, so changes inside a simulator
//! do not break a [`Saved`] state.

mod batch;
pub mod build_code;
pub mod dispatch;
pub mod encounters;
mod error;
pub mod fight;
pub mod health;
pub mod loot;
mod mirror;
pub mod placement;
pub mod player;
mod pools;
mod product;
pub mod progression;
mod random;
mod request;
mod rules;
mod run_day;
mod saved;
pub mod shop;
pub mod static_rules;
mod tower;

pub use batch::{BatchBlock, MAX_BATCH};
pub use error::{ApiError, ErrorCode};
pub use oakentower_catalog::{Catalog, game_version};
pub use pools::ItemCopies;
pub use product::{Product, ProductKind};
pub use random::{RandomInput, RandomState};
pub use request::{Request, call, parse};
pub use rules::{Evidence, RuleInfo};
pub use saved::{ModuleState, Saved};
pub use tower::{Rotation, StatOverrides, Tower, TowerEncounter, TowerItem, TowerSlot};

/// Compiles and runs the examples of the guide.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/internals/12_api.md")]
struct Guide;
