use std::fs;
use std::path::PathBuf;

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{CombatReplaySimulator, Fixture, SimConfig, verify_fixture};
use oakentower_otfr::{Observed, OutcomeWinner, diff_outcome};

const CURRENT_GAME_VERSION: &str = include_str!("../../../GAME_VERSION");

fn current_game_version() -> &'static str {
    CURRENT_GAME_VERSION.trim()
}

fn load_catalog() -> TypedItemCatalog {
    let data_dir = resolve_data_dir()
        .expect("failed to resolve catalog directory")
        .expect("catalog data directory not found");
    Catalog::load(&data_dir)
        .and_then(|c| TypedItemCatalog::from_catalog(&c))
        .expect("failed to load typed item catalog")
}

#[test]
fn synthetic_fixture_verifies_exact_overkill_outcome() {
    let catalog = load_catalog();
    let json = r#"{
      "schema_version": 1,
      "meta": {
        "game_version": "v0.6.5.6",
        "speedup": 1,
        "source": "manual",
        "notes": "synthetic overkill verification"
      },
      "winner": "player",
      "duration_sec": 1.0,
      "player": {
        "start_hp": 100,
        "end_hp": 100,
        "end_shield": 0,
        "slots": [
          {
            "slot_index": 0,
            "slot_kind": null,
            "item": {
              "slug": "novice_blade",
              "tier": 1,
              "cooldown": 1.0,
              "damage": 75.0,
              "crit_percent": 0.0
            }
          }
        ]
      },
      "opponent": {
        "start_hp": 50,
        "end_hp": -25,
        "end_shield": 0,
        "slots": []
      }
    }"#;

    let parsed = Fixture::from_json_str(json).expect("synthetic fixture parses");
    let summary = verify_fixture(&parsed, Some(&catalog), SimConfig::default(), 1e-6)
        .expect("synthetic overkill fixture matches exact outcome");
    assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));
    // novice_blade acts after #result_check in turn order, so the tick-60 lethal hit is detected on tick 61.
    assert_eq!(summary.final_tick, Observed::Observed(61));
}

#[test]
fn fixture_rejects_duplicate_slot_indices() {
    let catalog = load_catalog();
    let json = r#"{
      "schema_version": 1,
      "meta": {
        "game_version": "v0.6.5.6",
        "source": "manual"
      },
      "player": {
        "start_hp": 100,
        "end_hp": 100,
        "slots": [
          { "slot_index": 1, "slot_kind": null },
          { "slot_index": 1, "slot_kind": null }
        ]
      },
      "opponent": {
        "start_hp": 100,
        "end_hp": 0,
        "slots": []
      }
    }"#;

    let parsed = Fixture::from_json_str(json).expect("fixture JSON parses");
    let err = parsed
        .to_otfr_fixture_with_catalog(&catalog)
        .expect_err("duplicate slot indices must be rejected");
    assert!(
        err.contains("duplicate slot index 1"),
        "unexpected error: {err}"
    );
}

#[test]
fn fixture_version_matching_distinguishes_current_and_older_versions() {
    let current = current_game_version();
    let current_json = format!(
        r#"{{
          "schema_version": 1,
          "meta": {{ "game_version": "{current}", "source": "manual" }},
          "player": {{ "start_hp": 100, "end_hp": 100, "slots": [] }},
          "opponent": {{ "start_hp": 100, "end_hp": 0, "slots": [] }}
        }}"#
    );
    let parsed_current = Fixture::from_json_str(&current_json).expect("current version parses");
    assert!(parsed_current.matches_game_version(current));

    let older_json = r#"{
      "schema_version": 1,
      "meta": { "game_version": "v0.0.1.0", "source": "manual" },
      "player": { "start_hp": 100, "end_hp": 100, "slots": [] },
      "opponent": { "start_hp": 100, "end_hp": 0, "slots": [] }
    }"#;
    let parsed_older = Fixture::from_json_str(older_json).expect("older version parses");
    assert!(!parsed_older.matches_game_version(current));
}

#[test]
fn public_fixtures_match_recorded_outcomes() {
    let catalog = load_catalog();
    let current_version = current_game_version();

    let fixtures_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/fixtures");
    let mut paths: Vec<PathBuf> = fs::read_dir(&fixtures_dir)
        .expect("failed to read data/fixtures directory")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    paths.sort();

    let mut failures = Vec::new();
    for path in &paths {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("<unknown>");
        let parsed = Fixture::from_path(path)
            .unwrap_or_else(|e| panic!("{name}: failed to parse Fixture: {e}"));
        if !parsed.matches_game_version(current_version) {
            failures.push(format!(
                "  {name}: meta.game_version {:?} does not match GAME_VERSION {:?} (remove or re-record outdated fixtures for the new patch)",
                parsed.meta.game_version, current_version
            ));
            continue;
        }
        let mut fixture = parsed
            .to_otfr_fixture_with_catalog(&catalog)
            .unwrap_or_else(|e| panic!("{name}: failed to convert/validate CombatFixture: {e}"));
        if let Some(duration) = parsed.duration_sec {
            let tick = (duration * f64::from(fixture.initial.room_speed)).round() as u32;
            fixture.outcome.final_tick = Observed::Observed(tick);
        }

        let output = CombatReplaySimulator::with_catalog(&catalog, SimConfig::default())
            .try_simulate(&fixture.initial)
            .unwrap_or_else(|e| panic!("{name}: simulation setup failed: {e}"));

        if let Some(div) = diff_outcome(&fixture.outcome, &output.outcome, 1e-6) {
            failures.push(format!("  {name}: {div}"));
        }
    }

    if !failures.is_empty() {
        panic!(
            "{} of {} fixture(s) failed for {current_version}:\n{}",
            failures.len(),
            paths.len(),
            failures.join("\n")
        );
    }
}
