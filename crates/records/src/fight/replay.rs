//! Fallible replay verification harness for [`FightRecord`].

use std::error::Error;
use std::fmt;

use crate::fight::diff::{FightDivergence, diff_outcome, diff_timeline};
use crate::fight::record::{CombatEvent, FightRecord, FinalState, InitialState, OutcomeWinner};
use crate::fight::ticks::TickSample;
use crate::observed::Observed;

/// Output produced by a [`ReplaySimulator`] from a record's [`InitialState`].
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayOutput {
    pub events: Vec<CombatEvent>,
    /// State at the end of every tick, starting with tick 0.
    pub ticks: Vec<TickSample>,
    pub outcome: FinalState,
}

/// Summary returned when a [`ReplaySimulator`] matches an observed [`FightRecord`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaySummary {
    /// 0 when the record holds no observed event stream.
    pub events_compared: usize,
    pub ticks_compared: usize,
    pub final_tick: Observed<u32>,
    pub winner: Observed<OutcomeWinner>,
}

/// Error returned by [`verify_replay`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError<E> {
    /// The simulator failed before or during execution (e.g. invalid setup).
    Simulator(E),
    /// The simulator ran to completion but diverged from the recorded fight.
    Divergence(FightDivergence),
}

impl<E: fmt::Display> fmt::Display for ReplayError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Simulator(err) => write!(f, "simulation failed: {err}"),
            Self::Divergence(div) => write!(f, "{div}"),
        }
    }
}

impl<E: Error + 'static> Error for ReplayError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Simulator(err) => Some(err),
            Self::Divergence(_) => None,
        }
    }
}

/// Trait implemented by combat simulators verified against `.otfr` fight records.
///
/// Implementations receive only [`InitialState`] and must never inspect expected events or
/// expected outcomes.
pub trait ReplaySimulator {
    type Error;

    fn simulate(&mut self, initial: &InitialState) -> Result<ReplayOutput, Self::Error>;
}

/// Runs `sim` against `record.initial` and verifies its output against the observed events, ticks
/// and final outcome in `record`.
pub fn verify_replay<S: ReplaySimulator>(
    record: &FightRecord,
    sim: &mut S,
    float_tol: f64,
) -> Result<ReplaySummary, ReplayError<S::Error>> {
    let output = sim
        .simulate(&record.initial)
        .map_err(ReplayError::Simulator)?;

    if let Some(div) = diff_timeline(record, &output.events, &output.ticks, float_tol) {
        return Err(ReplayError::Divergence(div));
    }
    if let Some(div) = diff_outcome(&record.outcome, &output.outcome, float_tol) {
        return Err(ReplayError::Divergence(div));
    }

    Ok(ReplaySummary {
        events_compared: record.events().len(),
        ticks_compared: record.ticks.len(),
        final_tick: output.outcome.final_tick,
        winner: output.outcome.winner,
    })
}
