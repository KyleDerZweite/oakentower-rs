use crate::diff::{Divergence, diff_events, diff_outcome};
use crate::metadata::Observed;
use crate::record::{CombatEvent, CombatFixture, FinalState, InitialState, OutcomeWinner};

/// Output produced by a [`ReplaySimulator`] from a fixture's [`InitialState`].
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayOutput {
    pub events: Vec<CombatEvent>,
    pub outcome: FinalState,
}

/// Summary returned when a [`ReplaySimulator`] matches an observed [`CombatFixture`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaySummary {
    pub events_compared: usize,
    pub final_tick: Observed<u32>,
    pub winner: Observed<OutcomeWinner>,
}

/// Trait implemented by combat simulators verified against `.otfr` fixtures.
///
/// Implementations receive only [`InitialState`] and must never inspect expected events or
/// expected outcomes.
pub trait ReplaySimulator {
    fn simulate(&mut self, initial: &InitialState) -> ReplayOutput;
}

/// Runs `sim` against `fixture.initial` and verifies its output against the observed events
/// and final outcome in `fixture`.
pub fn verify_replay(
    fixture: &CombatFixture,
    sim: &mut impl ReplaySimulator,
    float_tol: f64,
) -> Result<ReplaySummary, Divergence> {
    let output = sim.simulate(&fixture.initial);

    if let Some(div) = diff_events(&fixture.events, &output.events, float_tol) {
        return Err(div);
    }
    if let Some(div) = diff_outcome(&fixture.outcome, &output.outcome, float_tol) {
        return Err(div);
    }

    Ok(ReplaySummary {
        events_compared: fixture.events.len(),
        final_tick: output.outcome.final_tick,
        winner: output.outcome.winner,
    })
}
