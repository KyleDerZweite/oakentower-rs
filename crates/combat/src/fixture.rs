//! Catalog-assisted conversion and simulator verification for [`FightObservation`] JSON files.
//!
//! Parsing, version normalization, and structural validation live in
//! [`oakentower_records::fight::json`]. This module adds catalog stat resolution and
//! [`CombatReplaySimulator`] verification.

use std::path::Path;

use oakentower_catalog::TypedItemCatalog;
use oakentower_records::{
    FightObservation, FightRecord, ReplaySimulator, ReplaySummary, ResolvedItemDefaults,
    diff_outcome,
};

use crate::config::SimConfig;
use crate::replay::CombatReplaySimulator;

/// Converts a [`FightObservation`] into a [`FightRecord`], optionally resolving omitted
/// item `cooldown`, `damage`, and `crit_percent` values from `catalog` star stats.
pub fn observation_to_fight_record(
    observation: &FightObservation,
    catalog: Option<&TypedItemCatalog>,
) -> Result<FightRecord, String> {
    observation.to_fight_record_with(|slug, tier| {
        let def = catalog?.get(slug)?;
        let star = &def.star_stats[usize::from(tier.saturating_sub(1)).min(3)];
        Some(ResolvedItemDefaults {
            cooldown: star.cooldown,
            damage: star.damage,
            crit_percent: star.crit,
        })
    })
}

/// Simulates a parsed [`FightObservation`] and diffs its observed outcome (`end_hp`, optional
/// `end_shield` and `winner`) against [`CombatReplaySimulator`].
///
/// When `catalog` is supplied, omitted item `cooldown` / `damage` / `crit_percent` values are
/// resolved from catalog star stats. `config` is used as passed (including `strict_unavailable`).
pub fn verify_observation(
    observation: &FightObservation,
    catalog: Option<&TypedItemCatalog>,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    let record = observation_to_fight_record(observation, catalog)?;
    let mut sim = CombatReplaySimulator { catalog, config };
    let actual = sim
        .simulate(&record.initial)
        .map_err(|e| format!("simulation setup failed: {e}"))?;
    if let Some(divergence) = diff_outcome(&record.outcome, &actual.outcome, float_tol) {
        return Err(format!("outcome diverged: {divergence}"));
    }
    Ok(ReplaySummary {
        events_compared: 0,
        ticks_compared: 0,
        final_tick: actual.outcome.final_tick,
        winner: actual.outcome.winner,
    })
}

/// Loads a JSON fight observation from `path`, simulates it, and diffs the observed outcome.
pub fn verify_observation_file(
    path: &Path,
    catalog: Option<&TypedItemCatalog>,
    config: SimConfig,
    float_tol: f64,
) -> Result<ReplaySummary, String> {
    let observation = FightObservation::from_path(path)?;
    verify_observation(&observation, catalog, config, float_tol)
}

#[cfg(test)]
mod tests {
    use oakentower_records::{Observed, OutcomeWinner};

    use super::*;

    #[test]
    fn minimal_observation_runs_through_simulator() {
        let minimal = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "manual"
          },
          "player": {
            "start_hp": 50,
            "end_hp": 50,
            "slots": [
              {
                "slot_index": 0,
                "item": {
                  "slug": "test_blade",
                  "tier": 1,
                  "cooldown": 1.0,
                  "damage": 50.0
                }
              }
            ]
          },
          "opponent": {
            "start_hp": 50,
            "end_hp": 0,
            "slots": []
          }
        }"#;

        let parsed = FightObservation::from_json_str(minimal).expect("parse minimal");
        let summary =
            verify_observation(&parsed, None, SimConfig::default(), 1e-6).expect("simulate");
        assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));
    }

    #[test]
    fn strict_unavailable_rejects_observation_without_prng() {
        let minimal = r#"{
          "schema_version": 1,
          "meta": { "game_version": "v0.6.5.6", "source": "manual" },
          "player": { "start_hp": 50, "end_hp": 50, "slots": [] },
          "opponent": { "start_hp": 50, "end_hp": 0, "slots": [] }
        }"#;
        let parsed = FightObservation::from_json_str(minimal).expect("parse minimal");
        let strict = SimConfig {
            strict_unavailable: true,
            ..SimConfig::default()
        };
        assert!(verify_observation(&parsed, None, strict, 1e-6).is_err());
    }

    #[test]
    fn catalog_fills_omitted_item_stats() {
        let data_dir = oakentower_catalog::resolve_data_dir()
            .expect("failed to resolve catalog directory")
            .expect("catalog data directory not found");
        let catalog = oakentower_catalog::Catalog::load(&data_dir).expect("load catalog");
        let typed = TypedItemCatalog::from_catalog(&catalog).expect("typed catalog");
        let json = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "ocr"
          },
          "player": {
            "start_hp": 100,
            "end_hp": 50,
            "slots": [
              { "slot_index": 0, "item": { "slug": "amethyst_bow", "tier": 2 } }
            ]
          },
          "opponent": {
            "start_hp": 100,
            "end_hp": 0,
            "slots": []
          }
        }"#;
        let parsed = FightObservation::from_json_str(json).expect("parse observation");
        let record =
            observation_to_fight_record(&parsed, Some(&typed)).expect("convert with catalog");
        let expected = &typed.get("amethyst_bow").expect("amethyst_bow").star_stats[1];
        let item = &record.initial.player.items[0];
        assert_eq!(item.cooldown, expected.cooldown);
        assert_eq!(item.base_cooldown, expected.cooldown);
        assert_eq!(item.damage, expected.damage);
        assert_eq!(item.crit_percent, expected.crit);
        assert!(item.damage > 0.0);
    }

    #[test]
    fn negative_overkill_end_hp_is_accepted_and_verified() {
        let overkill = r#"{
          "schema_version": 1,
          "meta": {
            "game_version": "v0.6.5.6",
            "source": "manual"
          },
          "winner": "player",
          "player": {
            "start_hp": 50,
            "end_hp": 50,
            "slots": [
              {
                "slot_index": 0,
                "item": {
                  "slug": "test_blade",
                  "tier": 1,
                  "cooldown": 1.0,
                  "damage": 75.0
                }
              }
            ]
          },
          "opponent": {
            "start_hp": 50,
            "end_hp": -25,
            "slots": []
          }
        }"#;
        let parsed =
            FightObservation::from_json_str(overkill).expect("negative end_hp should parse");
        let summary = verify_observation(&parsed, None, SimConfig::default(), 1e-6)
            .expect("overkill matches");
        assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));
    }
}
