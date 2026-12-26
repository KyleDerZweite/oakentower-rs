//! State and rules of a run outside of shop offers, reward rolls and fights.
//!
//! [`RunState`] is plain data. [`RunState::new`] starts a run and [`RunState::apply`] carries out
//! one [`Action`]. An action that is not allowed returns a [`RunError`] and changes neither the
//! state nor the random stream. A clone of the state continues exactly like the original if it
//! gets a clone of the random stream.
//!
//! What needs a choice or the shop ends up in [`RunState::pending`] and has to be resolved before
//! the player can leave the shop.
//!
//! Only draws that decide something are made. The game also draws for effects on screen from the
//! same stream, so a seed does not reproduce a whole recorded run.

mod day;
mod draws;
pub mod economy;
mod effects;
mod encounters;
mod items;
mod one_trick;
mod perks;
pub mod potions;
mod purchase;
mod rules;
pub mod shards;
mod side_events;
mod state;

pub use effects::{Pending, Reward};
pub use encounters::EncounterDay;
pub use items::OwnedItem;
pub use perks::draw_perk;
pub use purchase::Purchase;
pub use rules::Rules;
pub use side_events::WheelPrize;
pub use state::{Action, OwnedProduct, Phase, RunError, RunOutcome, RunSetup, RunState, Target};
