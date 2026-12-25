use std::fs;
use std::path::PathBuf;

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{CombatReplaySimulator, Fixture, SimConfig};
use oakentower_model::Rotation;
use oakentower_otfr::{CombatFixture, Observed, ReplayOutput};

/// Facing inferred from the outcome, because fixtures do not record rotations.
///
/// In fight 10 the player ends with 6 Shield on tick 414. Only Venom Ring grants Shield, and its
/// third volley is that early only if Dream Catcher faces it, which is a turn to the right.
const INFERRED_ROTATIONS: [(&str, u16, Rotation); 1] = [("fight_10.json", 2, Rotation::Right)];

fn apply_inferred_rotations(name: &str, fixture: &mut CombatFixture) {
    for (_, slot, rotation) in INFERRED_ROTATIONS.iter().filter(|(file, ..)| *file == name) {
        let item = fixture
            .initial
            .player
            .items
            .iter_mut()
            .find(|item| item.slot_index == *slot)
            .expect("rotated item exists");
        item.rotation = Observed::Observed(*rotation);
    }
}

fn simulate_fight(name: &str, catalog: &TypedItemCatalog) -> (Fixture, ReplayOutput) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/fixtures")
        .join(name);
    let parsed = Fixture::from_path(&path).expect("fixture parses");
    let mut fixture = parsed.to_otfr_fixture_with_catalog(catalog).unwrap();
    apply_inferred_rotations(name, &mut fixture);
    let output = CombatReplaySimulator::with_catalog(catalog, SimConfig::default())
        .try_simulate(&fixture.initial)
        .unwrap();
    (parsed, output)
}

/// These fights contain no unmodelled ability that affects the result.
#[test]
fn deterministic_fights_match_the_observed_tick_and_hp() {
    let Some(data_dir) = resolve_data_dir() else {
        eprintln!("skipped (oakentower-data directory not found)");
        return;
    };
    let catalog = Catalog::load(&data_dir)
        .and_then(|c| TypedItemCatalog::from_catalog(&c))
        .expect("failed to load typed item catalog");
    // 18 and 19: only Sudden Death. 18 also kills both towers on the same tick.
    // 11, 12 and 14: Dread flight time and damage growth against Shield and Sudden Death.
    for number in [11, 12, 14, 18, 19, 21, 22] {
        let name = format!("fight_{number}.json");
        let (expected, actual) = simulate_fight(&name, &catalog);
        let tick = (expected.duration_sec.unwrap() * 60.0).round() as u32;
        assert_eq!(
            actual.outcome.final_tick,
            Observed::Observed(tick),
            "{name}: tick"
        );
        // Fixtures show a defeated tower with 0 HP.
        let shown = |hp: Observed<f64>| match hp {
            Observed::Observed(hp) => hp.max(0.0),
            Observed::Unavailable => f64::NAN,
        };
        assert_eq!(
            shown(actual.outcome.player_hp),
            expected.player.end_hp,
            "{name}: player HP"
        );
        assert_eq!(
            shown(actual.outcome.opponent_hp),
            expected.opponent.end_hp,
            "{name}: opponent HP"
        );
        assert_eq!(
            actual.outcome.winner,
            Observed::from_option(expected.winner.map(Into::into)),
            "{name}: winner"
        );
    }

    let (expected, actual) = simulate_fight("fight_10.json", &catalog);
    assert_eq!(actual.outcome.final_tick, Observed::Observed(414));
    assert_eq!(
        actual.outcome.player_shield,
        Observed::from_option(expected.player.end_shield)
    );
}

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
        let mut fixture = parsed
            .to_otfr_fixture_with_catalog(&catalog)
            .unwrap_or_else(|e| panic!("{name}: failed to convert to CombatFixture: {e}"));

        apply_inferred_rotations(name, &mut fixture);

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
