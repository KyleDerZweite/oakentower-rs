//! Steps a complete run through encounters, shops, rewards and fights.
//!
//! [`Run`] is plain data. [`Run::new`] starts a run, [`Run::apply`] carries out one [`RunAction`]
//! and [`Run::legal_actions`] lists what the player can do. Everything random comes from the one
//! stream that the caller passes in. A clone of the run continues exactly like the original if it
//! gets a clone of the stream.
//!
//! In [`Phase::Fight`](oakentower_environment::Phase::Fight), [`Run::simulate_fight`] runs the
//! fight against a given board. [`RunAction::SettleFight`] then takes its result, or one that the
//! caller made up.

mod error;
mod fight;
mod legal;
mod run;

pub use error::{FightError, StepError};
pub use fight::{FightEnd, FightReport, FightResult, Unsupported};
pub use run::{GameRules, Run, RunAction};
