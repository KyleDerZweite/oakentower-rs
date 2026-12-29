//! Averages over many seeds. Expected values are calculated by hand.

use oakentower_combat::{CombatEngine, Estimate, SeedSummary, SimConfig, simulate_seeds};
use oakentower_records::{
    BoardSnapshot, InitialState, ItemSnapshot, Observed, OutcomeWinner, PrngSnapshot, SlotSnapshot,
};

fn tower(hp: f64, cooldown: f64, damage: f64, crit_percent: f64) -> BoardSnapshot {
    BoardSnapshot {
        hp,
        max_hp: hp,
        slots: vec![SlotSnapshot {
            index: 0,
            ..SlotSnapshot::default()
        }],
        items: vec![ItemSnapshot {
            instance_id: 0,
            slug: "test_blade".to_owned(),
            slot_index: 0,
            tier: 1,
            cooldown,
            base_cooldown: cooldown,
            damage,
            crit_percent,
            ..ItemSnapshot::default()
        }],
        ..BoardSnapshot::default()
    }
}

/// The player needs one critical hit or two hits, and the opponent wins in between.
fn coin_flip() -> InitialState {
    InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Observed(1),
        encounter_kind: Observed::Unavailable,
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: PrngSnapshot::default(),
        player: tower(40.0, 2.0, 10.0, 50.0),
        opponent: tower(15.0, 3.0, 50.0, 0.0),
        particle_carry: Observed::Unavailable,
    }
}

fn simulate(start_seed: u32, fights: u32) -> SeedSummary {
    simulate_seeds(&coin_flip(), None, SimConfig::default(), start_seed, fights).unwrap()
}

fn assert_near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

#[test]
fn estimate_reports_mean_deviation_and_error() {
    // The squared distances from the mean of 5 add up to 32.
    let estimate = Estimate::of(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]);
    assert_eq!(estimate.mean, 5.0);
    assert_near(estimate.std_dev, (32.0_f64 / 7.0).sqrt(), 1e-12);
    assert_near(estimate.std_error, (4.0_f64 / 7.0).sqrt(), 1e-12);

    let single = Estimate::of(&[3.0]);
    assert_eq!(
        (single.mean, single.std_dev, single.std_error),
        (3.0, 0.0, 0.0)
    );
    assert_eq!(Estimate::of(&[]), Estimate::default());
}

#[test]
fn averages_follow_the_critical_chance() {
    let summary = simulate(0, 2000);
    // Four standard errors of a 50% chance over 2000 fights.
    let tolerance = 0.045;
    assert_near(summary.player_win_rate.mean, 0.5, tolerance);
    assert_near(summary.player_win_rate.std_dev, 0.5, 0.01);
    assert_near(
        summary.player_win_rate.mean + summary.opponent_win_rate.mean,
        1.0,
        1e-9,
    );
    // A win leaves 40 HP. A loss leaves the opponent at 15 - 10 = 5 HP.
    assert_near(
        summary.player_hp.mean,
        40.0 * summary.player_win_rate.mean,
        1e-9,
    );
    assert_near(
        summary.opponent_hp.mean,
        5.0 * summary.opponent_win_rate.mean,
        1e-9,
    );
}

#[test]
fn one_seed_equals_a_normal_run() {
    for seed in 0..20 {
        let mut initial = coin_flip();
        initial.prng.saved_seed = Observed::Observed(seed);
        let outcome = CombatEngine::from_initial(&initial, None, SimConfig::default())
            .unwrap()
            .run_with_summary()
            .0
            .outcome;
        let summary = simulate(seed, 1);
        let won = outcome.winner == Observed::Observed(OutcomeWinner::Player);
        assert_eq!(summary.player_win_rate.mean, f64::from(u8::from(won)));
        let ticks = outcome.final_tick.into_option().unwrap();
        assert_near(summary.seconds.mean, f64::from(ticks) / 60.0, 1e-9);
        assert_eq!(summary.seconds.std_error, 0.0);
    }
}

#[test]
fn a_batch_is_reproducible_and_covers_consecutive_seeds() {
    let batch = simulate(7, 10);
    assert_eq!(batch, simulate(7, 10));
    let wins: f64 = (7..17)
        .map(|seed| simulate(seed, 1).player_win_rate.mean)
        .sum();
    assert_near(batch.player_win_rate.mean, wins / 10.0, 1e-9);
}

#[test]
fn forced_crits_keep_the_same_outcome_but_each_stream_advances() {
    let mut initial = coin_flip();
    for chance in [0., 100.] {
        initial.player.items[0].crit_percent = chance;
        let mut baseline = None;
        for seed in 0..100 {
            initial.prng.saved_seed = Observed::Observed(seed);
            let result = CombatEngine::from_initial(
                &initial,
                None,
                SimConfig {
                    record_events: false,
                    ..Default::default()
                },
            )
            .unwrap()
            .run();
            assert_eq!(result.first_decision, None);
            assert_ne!(result.random, oakentower_rng::Well512::seeded(seed));
            assert_eq!(
                baseline.get_or_insert_with(|| result.outcome.clone()),
                &result.outcome
            );
        }
        let summary = simulate_seeds(&initial, None, SimConfig::default(), 0, 100).unwrap();
        assert_eq!(summary.fights, 100);
        assert_eq!(
            summary.player_win_rate.mean,
            if chance == 0. { 0. } else { 1. }
        );
    }
}
