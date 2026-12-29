//! Replays with [`SimConfig::exact_visuals`]: every effect on the screen draws from the random
//! stream of the fight, so a recorded random state repeats the whole fight.
//!
//! All fights here are made up. None of them is a recording.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatReplaySimulator, SimConfig, particle_carry};
use oakentower_records::{
    BoardSnapshot, BuildHeader, CaptureSource, FightRecord, FrameTime, InitialState, ItemSnapshot,
    Observed, PrngSnapshot, ReplayOutput, ReplaySimulator, SlotSnapshot, TickSample,
    validate_fight, verify_replay,
};
use oakentower_rng::{Random, Well512};

fn exact() -> SimConfig {
    SimConfig {
        exact_visuals: true,
        ..SimConfig::default()
    }
}

fn synthetic_header(match_id: &str) -> BuildHeader {
    BuildHeader {
        game_version: "v0.6.5.6".to_owned(),
        build_digest: [0x16; 32],
        capture_source: CaptureSource::Synthetic,
        captured_at_unix_ms: 1_760_000_000_000,
        match_id: match_id.to_owned(),
        notes: "synthetic in-memory replay harness verification (not an observed game capture)"
            .to_owned(),
    }
}

fn catalog() -> TypedItemCatalog {
    TypedItemCatalog::load_default().expect("load catalog")
}

/// A tower with `items`, given as ID and star level, from the top left slot on.
fn tower(catalog: &TypedItemCatalog, first_id: u64, items: &[(&str, u8)]) -> BoardSnapshot {
    let items = (0..).zip(items).map(|(slot_index, &(slug, star))| {
        let stats = catalog.get(slug).expect("item in catalog").star_stats[usize::from(star)];
        ItemSnapshot {
            instance_id: first_id + u64::from(slot_index),
            slug: slug.to_owned(),
            slot_index,
            tier: star + 1,
            cooldown: stats.cooldown,
            base_cooldown: stats.cooldown,
            damage: stats.damage,
            ..ItemSnapshot::default()
        }
    });
    let slots = (0..6).map(|index| SlotSnapshot {
        index,
        ..SlotSnapshot::default()
    });
    BoardSnapshot {
        hp: 5000.0,
        max_hp: 5000.0,
        slots: slots.collect(),
        items: items.collect(),
        ..BoardSnapshot::default()
    }
}

/// A fight whose frames take between 16,600 and 16,732 microseconds.
fn fight(player: BoardSnapshot, opponent: BoardSnapshot) -> InitialState {
    let (words, cursor) = Well512::seeded(57).snapshot();
    let frame_times = (1..=2000).map(|tick| FrameTime {
        tick,
        fps: 60.0,
        delta_time_us: f64::from(16_600 + tick * 37 % 133),
    });
    InitialState {
        room_speed: 60,
        speedup: 2,
        day: Observed::Observed(4),
        encounter_kind: Observed::Unavailable,
        packs: Observed::Unavailable,
        frame_times: frame_times.collect(),
        prng: PrngSnapshot {
            words: Observed::Observed(words),
            cursor: Observed::Observed(cursor as u8),
            saved_seed: Observed::Unavailable,
        },
        player,
        opponent,
        particle_carry: Observed::Observed(0.31272),
    }
}

fn simulate(catalog: &TypedItemCatalog, initial: &InitialState, config: SimConfig) -> ReplayOutput {
    CombatReplaySimulator::with_catalog(catalog, config)
        .simulate(initial)
        .expect("set up fight")
}

fn random_state(tick: &TickSample) -> Well512 {
    let words = tick.prng_words.into_option().expect("random state");
    let cursor = tick.prng_cursor.into_option().expect("random state");
    Well512::restore(words, usize::from(cursor)).expect("valid state")
}

/// Draws of every tick, without those of the dust.
fn draws(initial: &InitialState, output: &ReplayOutput) -> Vec<u32> {
    let mut carry = initial.particle_carry.into_option().unwrap();
    let ticks = output.ticks.windows(2).map(|pair| {
        let (mut rng, after) = (random_state(&pair[0]), random_state(&pair[1]));
        let words = (0..5000).find(|_| {
            let reached = rng == after;
            if !reached {
                rng.next_u32();
            }
            reached
        });
        let time = &initial.frame_times[pair[1].tick as usize - 1];
        carry += 80.0 * (time.delta_time_us / 1_000_000.0);
        let dust = carry.floor();
        carry -= dust;
        words.expect("the later state follows the earlier one") - 7 * dust as u32
    });
    ticks.collect()
}

#[test]
fn a_fight_without_items_draws_only_its_dust() {
    let catalog = catalog();
    let initial = fight(tower(&catalog, 1, &[]), tower(&catalog, 11, &[]));
    let words = draws(&initial, &simulate(&catalog, &initial, exact()));
    // The countdown to Sudden Death lights its first flame later.
    assert!(words[..400].iter().all(|&words| words == 0));
    let flames = words.iter().skip(400).filter(|&&words| words == 5).count();
    assert!(flames > 10, "{flames} flames");
}

#[test]
fn a_melee_cast_draws_height_sound_crit_number_and_picture() {
    let catalog = catalog();
    let player = tower(&catalog, 1, &[("novice_blade", 0)]);
    let initial = fight(player, tower(&catalog, 11, &[]));
    let words = draws(&initial, &simulate(&catalog, &initial, exact()));
    let casts: Vec<u32> = words[..400].iter().copied().filter(|&w| w != 0).collect();
    assert!(casts.len() > 2);
    assert!(casts.iter().all(|&cast| cast == 2 + 1 + 2 + 4 + 1));
}

#[test]
fn only_the_texts_of_the_opponent_settle() {
    let catalog = catalog();
    let brass = || tower(&catalog, 1, &[("air_blast", 0)]);
    let empty = || tower(&catalog, 11, &[]);
    let after_first_cast = |initial: &InitialState| {
        let words = draws(initial, &simulate(&catalog, initial, exact()));
        let cast = words.iter().position(|&words| words != 0).unwrap();
        words[cast + 1]
    };
    assert_eq!(after_first_cast(&fight(brass(), empty())), 0);
    assert_eq!(after_first_cast(&fight(empty(), brass())), 2);
}

#[test]
fn the_estimated_particle_carry_repeats_the_fight() {
    let catalog = catalog();
    let player = [("novice_blade", 0), ("regular_bow", 1), ("snowflakes", 0)];
    let opponent = [("launcher", 2), ("regular_bow", 0), ("tempest", 1)];
    let initial = fight(tower(&catalog, 1, &player), tower(&catalog, 11, &opponent));
    let output = simulate(&catalog, &initial, exact());
    let mut record = FightRecord {
        header: synthetic_header("carry"),
        initial,
        events: Observed::Observed(output.events),
        outcome: output.outcome,
        ticks: output.ticks,
    };
    assert_eq!(particle_carry(&record), record.initial.particle_carry);

    record.initial.particle_carry = Observed::Unavailable;
    record.initial.particle_carry = particle_carry(&record);
    assert_eq!(validate_fight(&record), Ok(()));
    let mut sim = CombatReplaySimulator::with_catalog(&catalog, exact());
    verify_replay(&record, &mut sim, 0.0).expect("the same fight");

    // A damaged random state must not stall the search. No carry explains it.
    record.initial.particle_carry = Observed::Unavailable;
    let last = record.ticks.len() - 1;
    let intact = record.ticks[last].clone();
    record.ticks[last] = TickSample {
        prng_words: record.ticks[last - 1].prng_words,
        prng_cursor: record.ticks[last - 1].prng_cursor,
        ..intact.clone()
    };
    assert!(particle_carry(&record).is_unavailable());
    record.ticks[last] = intact;

    // The carry before a later tick is not the one before tick 1.
    let start = record.ticks.remove(0);
    assert!(particle_carry(&record).is_unavailable());
    record.ticks.insert(0, start);

    // The estimate needs the random state of every tick.
    record.ticks[5].prng_words = Observed::Unavailable;
    assert!(particle_carry(&record).is_unavailable());
}

#[test]
fn a_fight_without_events_draws_the_same() {
    let catalog = catalog();
    let items = [("regular_bow", 0), ("fire_mace", 2)];
    let initial = fight(tower(&catalog, 1, &items), tower(&catalog, 11, &items));
    let quiet = SimConfig {
        record_events: false,
        ..exact()
    };
    let (full, quiet) = (
        simulate(&catalog, &initial, exact()),
        simulate(&catalog, &initial, quiet),
    );
    assert_eq!(full.outcome, quiet.outcome);
}

#[test]
fn the_particle_carry_only_matters_with_exact_visuals() {
    let catalog = catalog();
    let items = [("regular_bow", 0), ("fire_mace", 2)];
    let with = fight(tower(&catalog, 1, &items), tower(&catalog, 11, &items));
    let mut without = with.clone();
    without.particle_carry = Observed::Unavailable;
    let run = |initial, config| simulate(&catalog, initial, config).ticks;
    let default = SimConfig::default();
    assert_eq!(run(&with, default), run(&without, default));
    assert_ne!(run(&with, exact()), run(&without, exact()));
}
