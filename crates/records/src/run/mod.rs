//! Run-specific record format (`.otrr`): the decisions of a whole run, day by day.

mod codec;
pub mod diff;
pub mod record;
pub mod report;
pub mod validate;

#[cfg(test)]
mod tests;

pub use diff::{RunDivergence, RunLocation, diff_runs};
pub use record::{
    ChoiceKind, ChoiceOption, ChoiceValue, CostKind, DecisionCandidate, DecisionTrace,
    FightReference, FreezeTarget, InventoryItem, ItemChange, ItemLocation, OTRR_FORMAT_VERSION,
    OTRR_MAGIC, ProgressSnapshot, RunAction, RunDay, RunEffect, RunItem, RunItemKind, RunObjective,
    RunOutcome, RunRecord, RunResult, RunSection, RunStart, RunState, RunStep, ShopOffer,
    ShopSnapshot, UseTarget,
};
pub use report::{
    DayCoverage, FightLink, FightLinkReport, FightLinkStatus, RunCompletenessReport, RunCoverage,
    TransitionNote, analyze_run_completeness, verify_fight_links,
};
pub use validate::validate_run;
