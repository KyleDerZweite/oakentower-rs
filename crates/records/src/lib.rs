//! Binary and JSON record formats for Oaken Tower captures.
//!
//! Generic wire framing, provenance, board snapshots, and validation/diff primitives live at
//! the crate root and are shared by [`fight`] (`.otfr` fight records and JSON fight
//! observations) and [`run`] (`.otrr` run records).

pub mod board;
pub mod check;
pub mod fight;
pub mod observed;
pub mod provenance;
pub mod run;
pub mod wire;

pub use board::{
    BoardSnapshot, EncounterChoice, ItemSnapshot, NumericTag, PrngSnapshot, RecordedStats,
    SlotSnapshot, validate_board,
};
pub use check::{Divergence, Issue};
pub use fight::{
    CombatEvent, EventKind, EventPhase, FightDivergence, FightLocation, FightObservation,
    FightRecord, FightSection, FinalState, FrameTime, InitialState, ItemResult, ItemSample,
    KnownDifference, OBSERVATION_SCHEMA_VERSION, OTFR_FORMAT_VERSION, OTFR_MAGIC, ObservationMeta,
    ObservationSource, ObservationWinner, ObservedItem, ObservedItemStats, ObservedSide,
    ObservedSlot, OutcomeWinner, ReplayError, ReplayOutput, ReplaySimulator, ReplaySummary,
    ResolvedItemDefaults, Side, TickSample, TowerSample, VitalSnapshot, diff_events, diff_fights,
    diff_outcome, diff_ticks, normalize_game_version, validate_fight, verify_replay,
};
pub use observed::Observed;
pub use provenance::{BuildHeader, CaptureSource};
pub use run::{
    ChoiceKind, ChoiceOption, ChoiceValue, CostKind, DayCoverage, DecisionCandidate, DecisionTrace,
    FightLink, FightLinkReport, FightLinkStatus, FightReference, FreezeTarget, InventoryItem,
    ItemChange, ItemLocation, OTRR_FORMAT_VERSION, OTRR_MAGIC, ProgressSnapshot, RunAction,
    RunCompletenessReport, RunCoverage, RunDay, RunDivergence, RunEffect, RunItem, RunItemKind,
    RunLocation, RunObjective, RunOutcome, RunRecord, RunResult, RunSection, RunStart, RunState,
    RunStep, ShopOffer, ShopSnapshot, TransitionNote, UseTarget, analyze_run_completeness,
    diff_runs, validate_run, verify_fight_links,
};
pub use wire::{
    BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, CHECKSUM_LEN, ENVELOPE_HEADER_LEN,
    EOF_SECTION_TAG, FormatVersion, LEGACY_ENVELOPE_VERSION, MAX_COLLECTION_LEN, MAX_SECTION_LEN,
    MAX_STRING_LEN, Record, SectionReader, SectionWriter, WireError, crc32, decode, encode,
    read_from, read_from_path, write_to, write_to_path,
};

#[cfg(test)]
pub(crate) mod tests;
