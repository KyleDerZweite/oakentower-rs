//! `oakentower_otfr::ReplaySimulator` adapter and `.otfr` file verification helpers.

use std::path::Path;

use oakentower_catalog::TypedItemCatalog;
use oakentower_otfr::{
    CombatEvent, EventKind, EventPhase, FinalState, InitialState, Observed, ReplayOutput,
    ReplaySimulator, ReplaySummary, Side, VitalSnapshot, read_fixture_from_path, validate_fixture,
    verify_replay,
};

use crate::config::SimConfig;
use crate::resolver::CombatEngine;
use crate::setup::SetupError;

/// Adapter wrapping [`CombatEngine`] to implement [`oakentower_otfr::ReplaySimulator`].
#[derive(Debug, Clone)]
pub struct CombatReplaySimulator<'a> {
    pub catalog: Option<&'a TypedItemCatalog>,
    pub config: SimConfig,
}

impl<'a> CombatReplaySimulator<'a> {
    /// Creates a replay simulator without an external item catalog.
    pub fn new(config: SimConfig) -> Self {
        Self {
            catalog: None,
            config,
        }
    }

    /// Creates a replay simulator backed by a loaded [`TypedItemCatalog`].
    pub fn with_catalog(catalog: &'a TypedItemCatalog, config: SimConfig) -> Self {
        Self {
            catalog: Some(catalog),
            config,
        }
    }

    /// Fallible replay entrypoint returning [`SetupError`] if `initial` cannot be initialized.
    pub fn try_simulate(&mut self, initial: &InitialState) -> Result<ReplayOutput, SetupError> {
        let engine = CombatEngine::from_initial(initial, self.catalog, self.config)?;
        let result = engine.run();
        Ok(ReplayOutput {
            events: result.events,
            outcome: result.outcome,
        })
    }
}

impl ReplaySimulator for CombatReplaySimulator<'_> {
    fn simulate(&mut self, initial: &InitialState) -> ReplayOutput {
        match self.try_simulate(initial) {
            Ok(output) => output,
            Err(err) => ReplayOutput {
                events: vec![CombatEvent {
                    tick: 0,
                    order: 0,
                    phase: EventPhase::StartOfCombat,
                    side: Side::Environment,
                    kind: EventKind::Custom {
                        name: "setup_error".to_owned(),
                        value: Observed::Unavailable,
                        note: err.to_string(),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                }],
                outcome: FinalState {
                    winner: Observed::Unavailable,
                    final_tick: Observed::Unavailable,
                    tie_breaker_used: Observed::Unavailable,
                    player_hp: Observed::Unavailable,
                    player_shield: Observed::Unavailable,
                    opponent_hp: Observed::Unavailable,
                    opponent_shield: Observed::Unavailable,
                },
            },
        }
    }
}

/// Loads, validates, and replays a binary `.otfr` fixture file without an external catalog.
pub fn verify_otfr_file(
    path: &Path,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    verify_otfr_file_inner(path, None, config, float_tol)
}

/// Loads, validates, and replays a binary `.otfr` fixture file with a [`TypedItemCatalog`].
pub fn verify_otfr_file_with_catalog(
    path: &Path,
    catalog: &TypedItemCatalog,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    verify_otfr_file_inner(path, Some(catalog), config, float_tol)
}

fn verify_otfr_file_inner(
    path: &Path,
    catalog: Option<&TypedItemCatalog>,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    let fixture =
        read_fixture_from_path(path).map_err(|e| format!("{}: decode failed: {e}", path.display()))?;
    validate_fixture(&fixture).map_err(|issues| {
        let joined = issues
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        format!("{}: validation failed: {joined}", path.display())
    })?;
    let mut sim = CombatReplaySimulator { catalog, config };
    verify_replay(&fixture, &mut sim, float_tol)
        .map_err(|div| format!("{}: {div}", path.display()))
}
