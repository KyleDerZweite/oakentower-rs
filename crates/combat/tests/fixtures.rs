use std::fs;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::accuracy::{
    REPLAY_LIMIT, Reproduction, STOCHASTIC_SEEDS, reproduce, seeded_outcome,
};
use oakentower_combat::{
    Accuracy, CombatEngine, SimConfig, observation_to_fight_record, verify_observation,
};
use oakentower_records::{
    FightObservation, ObservationWinner, Observed, OutcomeWinner, diff_outcome,
};
use serde_json::json;

/// Seeds for a fight with a `known_difference` marker. It never reproduces, so it would always use
/// up [`REPLAY_LIMIT`]. The accuracy totals still try every seed.
const KNOWN_DIFFERENCE_LIMIT: u32 = 500;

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

fn overkill() -> FightObservation {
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

    FightObservation::from_json_str(json).expect("synthetic observation parses")
}

#[test]
fn accuracy_counts_winners_and_exact_hp_independently() {
    let catalog = load_catalog();
    let mut totals = Accuracy::new(std::num::NonZeroU32::new(2).unwrap());
    let mut fight = overkill();
    let config = SimConfig::default();
    totals.observe(&fight, &catalog, config).unwrap();
    assert_eq!(
        (totals.duels.count, totals.right_winner, totals.duels.exact),
        (1, 1, 1)
    );
    fight.opponent.end_hp = 0.0;
    totals.observe(&fight, &catalog, config).unwrap();
    assert_eq!(
        (totals.duels.count, totals.right_winner, totals.duels.exact),
        (2, 2, 1)
    );
    fight.winner = None;
    let before = totals;
    assert!(totals.observe(&fight, &catalog, config).is_err());
    assert_eq!(totals, before);
    fight.meta.encounter = Some("the_oak".into());
    fight.opponent.start_hp = 0.0;
    totals.observe(&fight, &catalog, config).unwrap();
    assert_eq!(totals.oak.count, 1);
    assert_eq!(totals.duels, before.duels);
    assert_eq!(totals.right_winner, before.right_winner);
}

#[test]
fn synthetic_fixture_verifies_exact_overkill_outcome() {
    let catalog = load_catalog();
    let parsed = overkill();
    let summary = verify_observation(&parsed, Some(&catalog), SimConfig::default(), 1e-6)
        .expect("synthetic overkill observation matches exact outcome");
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

    let parsed = FightObservation::from_json_str(json).expect("observation JSON parses");
    let err = observation_to_fight_record(&parsed, Some(&catalog))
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
    let parsed_current =
        FightObservation::from_json_str(&current_json).expect("current version parses");
    assert!(parsed_current.matches_game_version(current));

    let older_json = r#"{
      "schema_version": 1,
      "meta": { "game_version": "v0.0.1.0", "source": "manual" },
      "player": { "start_hp": 100, "end_hp": 100, "slots": [] },
      "opponent": { "start_hp": 100, "end_hp": 0, "slots": [] }
    }"#;
    let parsed_older = FightObservation::from_json_str(older_json).expect("older version parses");
    assert!(!parsed_older.matches_game_version(current));
}

/// Final HP values of one side across the simulated seeds.
struct HpRange {
    min: f64,
    max: f64,
}

impl HpRange {
    const EMPTY: Self = Self {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
    };

    fn add(&mut self, hp: &Observed<f64>) {
        if let Observed::Observed(hp) = *hp {
            self.min = self.min.min(hp);
            self.max = self.max.max(hp);
        }
    }

    /// Whether the recorded HP is inside the range. HP that was not recorded always is.
    fn covers(&self, recorded: &Observed<f64>) -> bool {
        match *recorded {
            Observed::Observed(hp) => hp >= self.min - 1e-6 && hp <= self.max + 1e-6,
            Observed::Unavailable => true,
        }
    }
}

/// Gate result for one fixture.
struct FixtureOutcome {
    /// Set when the fixture must fail the test.
    failure: Option<String>,
    /// Set when a marked known difference still differs, for the CI summary.
    known_difference: Option<String>,
}

impl FixtureOutcome {
    fn failure(message: String) -> Self {
        Self {
            failure: Some(message),
            known_difference: None,
        }
    }
}

/// Checks the recorded fight in `path`, honoring its `known_difference` marker.
///
/// An unmarked fixture must reproduce. A marked fixture is allowed to differ, but
/// must still differ: if the simulator starts reproducing it, the marker is stale
/// and the fixture has to be reclassified.
fn check_fixture(path: &Path, catalog: &TypedItemCatalog, current_version: &str) -> FixtureOutcome {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("<unknown>");
    let parsed = FightObservation::from_path(path)
        .unwrap_or_else(|e| panic!("{name}: failed to parse FightObservation: {e}"));
    if !parsed.matches_game_version(current_version) {
        return FixtureOutcome::failure(format!(
            "  {name}: meta.game_version {:?} does not match GAME_VERSION {:?} (remove or re-record outdated fixtures for the new patch)",
            parsed.meta.game_version, current_version
        ));
    }
    let limit = match parsed.known_difference {
        Some(_) => KNOWN_DIFFERENCE_LIMIT,
        None => REPLAY_LIMIT,
    };
    let mismatch = check_observation(name, &parsed, catalog, limit);
    match (parsed.known_difference, mismatch) {
        (None, None) => FixtureOutcome {
            failure: None,
            known_difference: None,
        },
        (None, Some(mismatch)) => FixtureOutcome::failure(mismatch.message),
        (Some(marker), Some(mismatch)) => {
            // A marker covers known stat/HP/tick drift, not a wrong winner. A swapped
            // or un-reproduced winner means the recording or simulation is broken in a
            // way the marker must not hide, so fail loudly with the real divergence.
            if !mismatch.winner_reproduced {
                return FixtureOutcome::failure(format!(
                    "  {name}: recorded winner is not reproduced by the simulator; a wrong winner is not covered by the known_difference marker.\n{}",
                    mismatch.message
                ));
            }
            let issue = marker
                .issue
                .map(|number| format!(" (issue #{number})"))
                .unwrap_or_default();
            FixtureOutcome {
                failure: None,
                // Keep the actual divergence next to the marker reason so a marked
                // fight that drifts further stays visible in the test output.
                known_difference: Some(format!(
                    "  {name}: {}{issue}\n{}",
                    marker.reason,
                    mismatch.message.trim_end()
                )),
            }
        }
        (Some(marker), None) => FixtureOutcome::failure(format!(
            "  {name}: known_difference marker is stale, the fixture now reproduces; remove the marker ({})",
            marker.reason
        )),
    }
}

/// A mismatch between a recording and the simulator, plus whether the winner agrees.
struct ObservationMismatch {
    /// Human-readable divergence. Also printed for fixtures carrying a marker.
    message: String,
    /// False when the recorded winner is not reproduced. A wrong winner is a hard
    /// failure even for fixtures carrying a `known_difference` marker.
    winner_reproduced: bool,
}

impl ObservationMismatch {
    fn new(message: String, winner_reproduced: bool) -> Self {
        Self {
            message,
            winner_reproduced,
        }
    }
}

/// Whether the recorded winner agrees with a simulated winner. A missing recorded
/// winner imposes no constraint.
fn winner_matches(recorded: Observed<OutcomeWinner>, actual: Observed<OutcomeWinner>) -> bool {
    match recorded {
        Observed::Unavailable => true,
        Observed::Observed(wanted) => actual == Observed::Observed(wanted),
    }
}

/// A deterministic fight must match its recording. A random one must reach the recorded winner,
/// with final HP values on both sides of the recorded ones. If only the final Shield is random,
/// the recorded Shield must be in range too.
fn check_observation(
    name: &str,
    observation: &FightObservation,
    catalog: &TypedItemCatalog,
    limit: u32,
) -> Option<ObservationMismatch> {
    let mut record = observation_to_fight_record(observation, Some(catalog))
        .unwrap_or_else(|e| panic!("{name}: failed to convert/validate FightRecord: {e}"));
    if let Some(duration) = observation.duration_sec {
        let tick = (duration * f64::from(record.initial.room_speed)).round() as u32;
        record.outcome.final_tick = Observed::Observed(tick);
    }

    let sim_config = SimConfig {
        record_events: false,
        ..SimConfig::default()
    };
    let output = CombatEngine::from_recorded(&record.initial, Some(catalog), sim_config)
        .map(CombatEngine::run)
        .unwrap_or_else(|e| panic!("{name}: simulation setup failed: {e}"));

    let div = diff_outcome(&record.outcome, &output.outcome, 1e-6)?;

    if output.first_decision.is_none() {
        return Some(ObservationMismatch::new(
            format!("  {name}: {div}"),
            winner_matches(record.outcome.winner, output.outcome.winner),
        ));
    }
    let recorded = &record.outcome;
    let mut varies = false;
    let mut shield_varies = false;
    let mut matching = 0;
    let (mut player, mut opponent) = (HpRange::EMPTY, HpRange::EMPTY);
    let (mut player_shield, mut opponent_shield) = (HpRange::EMPTY, HpRange::EMPTY);
    for seed in 0..limit {
        let outcome = seeded_outcome(&mut record.initial, catalog, sim_config, seed)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        varies |= outcome.winner != output.outcome.winner
            || outcome.final_tick != output.outcome.final_tick
            || outcome.player_hp != output.outcome.player_hp
            || outcome.opponent_hp != output.outcome.opponent_hp;
        shield_varies |= outcome.player_shield != output.outcome.player_shield
            || outcome.opponent_shield != output.outcome.opponent_shield;
        if recorded.winner == Observed::Unavailable || outcome.winner == recorded.winner {
            matching += 1;
            player.add(&outcome.player_hp);
            opponent.add(&outcome.opponent_hp);
            player_shield.add(&outcome.player_shield);
            opponent_shield.add(&outcome.opponent_shield);
        }
        let random = varies
            || (shield_varies
                && player_shield.covers(&recorded.player_shield)
                && opponent_shield.covers(&recorded.opponent_shield));
        if random
            && matching > 0
            && player.covers(&recorded.player_hp)
            && opponent.covers(&recorded.opponent_hp)
        {
            return None;
        }
    }

    if !varies {
        return Some(ObservationMismatch::new(
            format!("  {name}: {div}"),
            winner_matches(record.outcome.winner, output.outcome.winner),
        ));
    }
    if matching == 0 {
        return Some(ObservationMismatch::new(
            format!(
                "  {name}: recorded winner {:?} never seen in {limit} seeds",
                recorded.winner
            ),
            false,
        ));
    }
    Some(ObservationMismatch::new(
        format!(
            "  {name}: recorded HP ({:?}, {:?}) outside the simulated range ([{}..={}], [{}..={}]) of {matching} matching winners in {limit} seeds",
            recorded.player_hp,
            recorded.opponent_hp,
            player.min,
            player.max,
            opponent.min,
            opponent.max,
        ),
        true,
    ))
}

#[test]
fn fixture_check_rejects_unreachable_results() {
    let catalog = load_catalog();
    let check = |crit_percent: f64, end_hp: f64, winner: ObservationWinner| {
        let mut fight = overkill();
        fight.duration_sec = None;
        fight.winner = Some(winner);
        fight.opponent.end_hp = end_hp;
        let item = fight.player.slots[0].item.as_mut().unwrap();
        item.crit_percent = Some(crit_percent);
        check_observation("fight", &fight, &catalog, REPLAY_LIMIT).map(|mismatch| mismatch.message)
    };
    let player = ObservationWinner::Player;

    // 75 damage against 50 HP always leaves -25 without a Crit.
    assert_eq!(check(0.0, -25.0, player), None);
    assert!(check(0.0, -24.0, player).is_some());

    // A Crit goes below -25, and nothing ends above it.
    assert_eq!(check(50.0, -26.0, player), None);
    let error = check(50.0, -24.0, player).unwrap();
    assert!(error.contains("outside the simulated range"), "{error}");
    let error = check(50.0, -25.0, ObservationWinner::Opponent).unwrap();
    assert!(error.contains("never seen"), "{error}");
}

#[test]
fn public_fixtures_match_recorded_outcomes() {
    let catalog = load_catalog();
    let current_version = current_game_version();

    let fixtures_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/fixtures");
    let mut paths: Vec<PathBuf> = ["combat", "oak"]
        .into_iter()
        .flat_map(|kind| fs::read_dir(fixtures_dir.join(kind)).expect("fixture directory"))
        .map(|e| e.expect("fixture entry").path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    // High numbers first: one of them takes 15 s, and no core should wait for it at the end.
    paths.sort_by(|a, b| b.cmp(a));

    // Recorded fights are independent, so every core takes the next unchecked one.
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(1, |n| n.get());
    let known_log = std::sync::Mutex::new(Vec::<String>::new());
    let mut failures: Vec<(usize, String)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut failures = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(index) else {
                            return failures;
                        };
                        let outcome = check_fixture(path, &catalog, current_version);
                        if let Some(failure) = outcome.failure {
                            failures.push((index, failure));
                        }
                        if let Some(known) = outcome.known_difference {
                            known_log.lock().expect("known log lock").push(known);
                        }
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_else(|e| resume_unwind(e)))
            .collect()
    });
    failures.sort();
    let failures: Vec<String> = failures.into_iter().map(|(_, failure)| failure).collect();

    let mut known_differences = known_log.into_inner().expect("known log lock");
    known_differences.sort();
    if !known_differences.is_empty() {
        eprintln!(
            "{} fixture(s) carry known_difference markers and still differ:\n{}",
            known_differences.len(),
            known_differences.join("\n")
        );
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

#[test]
fn oak_survives_zero_hp_until_sudden_death() {
    let mut fixture = FightObservation::from_json_str(
        r#"{
        "schema_version": 1,
        "meta": {"game_version": "v0.6.5.6", "source": "manual", "encounter": "the_oak"},
        "player": {"start_hp": 1, "end_hp": -1, "slots": []},
        "opponent": {"start_hp": 0, "end_hp": -2, "slots": []},
        "winner": "player"
    }"#,
    )
    .unwrap();
    let summary = verify_observation(&fixture, None, SimConfig::default(), 1e-6).unwrap();
    assert!(matches!(summary.final_tick, Observed::Observed(t) if t > 0));

    let mut record = fixture.to_fight_record().unwrap();
    record.initial.encounter_kind = Observed::Unavailable;
    let issues = oakentower_records::validate_fight(&record).unwrap_err();
    for field in ["initial.opponent.hp", "initial.opponent.max_hp"] {
        assert!(issues.iter().any(|issue| issue.to_string().contains(field)));
    }
    fixture.meta.encounter = None;
    assert!(fixture.validate().is_err());
    fixture.meta.encounter = Some("the_oak".into());
    fixture.opponent.start_hp = -1.0;
    assert!(fixture.validate().is_err());
    fixture.opponent.start_hp = 0.0;
    fixture.player.start_hp = 0.0;
    assert!(fixture.validate().is_err());
}

/// Time Pendant in slot 2 shortens the cooldown of the item it faces.
#[test]
fn fixture_rotation_picks_the_faced_item() {
    let catalog = load_catalog();
    let club = json!({"slug": "bone_club", "tier": 1, "cooldown": 10.0});
    for (rotation, target) in [(None, 4), (Some("down"), 4), (Some("right"), 3)] {
        let mut pendant = json!({"slug": "time_pendant", "tier": 1, "cooldown": 2.0});
        if let Some(rotation) = rotation {
            pendant["rotation"] = json!(rotation);
        }
        let fixture = json!({
            "schema_version": 1,
            "meta": {"game_version": current_game_version(), "source": "manual"},
            "player": {"start_hp": 1000, "end_hp": 1000, "slots": [
                {"slot_index": 2, "item": pendant},
                {"slot_index": 3, "item": club},
                {"slot_index": 4, "item": club},
            ]},
            "opponent": {"start_hp": 1000, "end_hp": 0, "slots": []},
        });
        let fixture = FightObservation::from_json_str(&fixture.to_string()).unwrap();
        let record = observation_to_fight_record(&fixture, Some(&catalog)).unwrap();
        let config = SimConfig::default();
        let mut engine =
            CombatEngine::from_initial(&record.initial, Some(&catalog), config).unwrap();
        for tick in 1..=120 {
            engine.step_tick(tick);
        }
        let timer = |slot| {
            let mut items = engine.state.player.items.iter();
            let item = items.find(|item| item.slot_index == slot).unwrap();
            item.cooldown_timer.unwrap()
        };
        let other = 7 - target;
        assert!(timer(target) < timer(other), "{rotation:?}");
    }
}

#[test]
fn winner_miss_can_reproduce_the_recorded_outcome_on_one_seed() {
    let catalog = load_catalog();
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/fixtures/combat/fight_118.json");
    let fight = FightObservation::from_path(&path).unwrap();
    let mut totals = Accuracy::new(std::num::NonZeroU32::new(40).unwrap());
    let mut baseline = totals;
    baseline
        .observe(&fight, &catalog, SimConfig::default())
        .unwrap();
    let miss = totals
        .observe_with_check(&fight, &catalog, SimConfig::default(), STOCHASTIC_SEEDS)
        .unwrap()
        .unwrap();
    assert_eq!(totals, baseline);
    assert_eq!(totals.right_winner, 0);
    assert_eq!(miss.baseline_matches, 11);
    assert_eq!(miss.first_outcome_seed, Some(65));
    assert_eq!(miss.outcome_matches, 1);
    assert_eq!(
        reproduce(&fight, &catalog, SimConfig::default())
            .unwrap()
            .outcome,
        Reproduction::Exact { seed: 65 }
    );
}

#[test]
fn rare_variation_is_detected_before_the_first_different_seed() {
    let catalog = load_catalog();
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/fixtures/combat/fight_674.json");
    let observation = FightObservation::from_path(&path).unwrap();
    let evaluation = reproduce(&observation, &catalog, SimConfig::default()).unwrap();
    assert!(evaluation.first_decision.is_some());
    let mut initial = observation_to_fight_record(&observation, Some(&catalog))
        .unwrap()
        .initial;
    let mut outcome =
        |seed| seeded_outcome(&mut initial, &catalog, SimConfig::default(), seed).unwrap();
    assert_ne!(outcome(0), outcome(423));
}
