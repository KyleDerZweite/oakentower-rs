//! Fight-specific record format (`.otfr`) and JSON fight observations.

pub mod diff;
pub mod json;
pub mod record;
pub mod replay;
pub mod ticks;
pub mod validate;

pub use diff::{
    FightDivergence, FightLocation, diff_events, diff_fights, diff_outcome, diff_ticks,
};
pub use json::{
    FightObservation, KnownDifference, OBSERVATION_SCHEMA_VERSION, ObservationMeta,
    ObservationSource, ObservationWinner, ObservedItem, ObservedItemStats, ObservedSide,
    ObservedSlot, ResolvedItemDefaults, normalize_game_version,
};
pub use record::{
    CombatEvent, EventKind, EventPhase, FightRecord, FightSection, FinalState, InitialState,
    ItemResult, OTFR_FORMAT_VERSION, OTFR_MAGIC, OutcomeWinner, Side, VitalSnapshot,
};
pub use replay::{ReplayError, ReplayOutput, ReplaySimulator, ReplaySummary, verify_replay};
pub use ticks::{FrameTime, ItemSample, TickSample, TowerSample};
pub use validate::validate_fight;
