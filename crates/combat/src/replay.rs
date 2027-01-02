//! `oakentower_records::ReplaySimulator` adapter and `.otfr` file verification helpers.

use std::path::Path;

use oakentower_catalog::TypedItemCatalog;
use oakentower_records::{
    FightRecord, InitialState, ReplayOutput, ReplaySimulator, ReplaySummary, read_from_path,
    validate_fight, verify_replay,
};

use crate::config::SimConfig;
use crate::resolver::CombatEngine;
use crate::setup::SetupError;
use crate::visuals::particle_carry;

/// Adapter wrapping [`CombatEngine`] to implement [`oakentower_records::ReplaySimulator`].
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
}

impl ReplaySimulator for CombatReplaySimulator<'_> {
    type Error = SetupError;

    fn simulate(&mut self, initial: &InitialState) -> Result<ReplayOutput, Self::Error> {
        let engine = CombatEngine::from_recorded(initial, self.catalog, self.config)?;
        let result = engine.run();
        Ok(ReplayOutput {
            events: result.events,
            ticks: result.ticks,
            outcome: result.outcome,
        })
    }
}

/// Reads, decodes, and validates a binary `.otfr` fight record from `path`.
pub fn load_otfr_file(path: &Path) -> Result<FightRecord, String> {
    let record: FightRecord = read_from_path(path).map_err(|e| {
        let mut message = format!("{}: decode failed: {e}", path.display());
        if let Some(hint) = e.recovery_hint() {
            message.push_str(". hint: ");
            message.push_str(hint);
        }
        message
    })?;
    validate_fight(&record).map_err(|issues| {
        let joined = issues
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        format!("{}: validation failed: {joined}", path.display())
    })?;
    Ok(record)
}

/// Loads, validates, and replays a binary `.otfr` fight record without an external catalog.
pub fn verify_otfr_file(
    path: &Path,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    verify_otfr_file_inner(path, None, config, float_tol)
}

/// Loads, validates, and replays a binary `.otfr` fight record with a [`TypedItemCatalog`].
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
    let mut record = load_otfr_file(path)?;
    if config.exact_visuals {
        record.initial.particle_carry = particle_carry(&record);
    }
    let mut sim = CombatReplaySimulator { catalog, config };
    verify_replay(&record, &mut sim, float_tol).map_err(|err| format!("{}: {err}", path.display()))
}
