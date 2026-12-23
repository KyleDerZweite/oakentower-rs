use std::fs;
use std::path::PathBuf;

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{CombatReplaySimulator, Fixture, SimConfig};

#[test]
fn fixture_regressions() {
    let Some(data_dir) = resolve_data_dir() else {
        eprintln!("fixture_regressions: skipped (oakentower-data directory not found)");
        return;
    };
    let catalog = Catalog::load(&data_dir)
        .and_then(|c| TypedItemCatalog::from_catalog(&c))
        .expect("failed to load typed item catalog");

    let fixtures_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/fixtures");
    let mut paths: Vec<PathBuf> = fs::read_dir(&fixtures_dir)
        .expect("failed to read fixtures directory")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no fixture JSON files found");

    let mut passed = 0usize;
    let mut failures = Vec::new();

    for path in &paths {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("<unknown>");
        let raw = fs::read_to_string(path).expect("failed to read fixture");
        let parsed = Fixture::from_json_str(&raw)
            .unwrap_or_else(|e| panic!("{name}: failed to parse Fixture: {e}"));
        let fixture = parsed
            .to_otfr_fixture_with_catalog(&catalog)
            .unwrap_or_else(|e| panic!("{name}: failed to convert to CombatFixture: {e}"));

        let mut sim = CombatReplaySimulator {
            catalog: Some(&catalog),
            config: SimConfig::default(),
        };
        let output = sim
            .try_simulate(&fixture.initial)
            .unwrap_or_else(|e| panic!("{name}: simulation setup failed: {e}"));

        if output.outcome.winner == fixture.outcome.winner {
            passed += 1;
        } else {
            failures.push(format!(
                "  {name}: expected winner={:?} (p_hp={:?}, o_hp={:?}), actual winner={:?} (p_hp={:?}, o_hp={:?})",
                fixture.outcome.winner,
                fixture.outcome.player_hp,
                fixture.outcome.opponent_hp,
                output.outcome.winner,
                output.outcome.player_hp,
                output.outcome.opponent_hp,
            ));
        }
    }

    println!(
        "fixture_regressions: {passed}/{} passed, {} failed",
        paths.len(),
        failures.len()
    );

    if !failures.is_empty() {
        panic!(
            "{} of {} fixture(s) mismatched winner:\n{}",
            failures.len(),
            paths.len(),
            failures.join("\n")
        );
    }
}
