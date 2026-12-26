//! Stable JSON contract of the simulators, for a website, a bot or any other consumer.
//!
//! Every module stands alone. It takes all it needs as input:
//!
//! - [`shop`]: open, reroll, buy, freeze and go to the next day, with prices and chances.
//! - [`loot`]: open chests and presents, once or many times, with the chance of every reward.
//! - [`health`]: XP, income and max HP per level.
//! - [`encounters`]: what a day offers and what an option changes.
//!
//! [`run`] is the only module that plays a whole run. It uses the same [`player`] values as
//! encounters and the same shop state as [`shop`].
//!
//! Each entry point takes one request and returns one result. [`call`] runs it on JSON text.
//! The types here are separate from those of the simulator crates, so changes inside a simulator
//! do not break a [`Saved`] state.

mod batch;
pub mod encounters;
mod error;
pub mod health;
pub mod loot;
mod mirror;
pub mod player;
mod pools;
mod product;
mod random;
mod request;
mod rules;
pub mod run;
mod saved;
pub mod shop;

pub use batch::{BatchBlock, MAX_BATCH};
pub use error::{ApiError, ErrorCode};
pub use oakentower_catalog::{Catalog, game_version};
pub use pools::ItemCopies;
pub use product::{Product, ProductKind};
pub use random::{RandomInput, RandomState};
pub use request::{Request, call, parse};
pub use rules::{Evidence, RuleInfo};
pub use saved::{ModuleState, Saved};

/// Compiles and runs the examples of the guide.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/internals/12_api.md")]
struct Guide;
