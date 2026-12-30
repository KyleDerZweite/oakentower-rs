//! Synthetic in-memory `.otfr` replay harness verification tests.
//!
//! IMPORTANT: Every fixture constructed in this file is a **synthetic in-memory
//! test harness fixture** used to verify `CombatEngine`, `CombatReplaySimulator`,
//! binary `.otfr` round-tripping, and `oakentower_records::verify_replay` divergence
//! reporting. None of these fixtures are observed live game captures.

use oakentower_combat::{CombatReplaySimulator, SimConfig, verify_otfr_file};
use oakentower_records::{
    BoardSnapshot, BuildHeader, CaptureSource, CombatEvent, EventKind, EventPhase, FightRecord,
    FrameTime, InitialState, ItemSnapshot, Observed, OutcomeWinner, PrngSnapshot, ReplayError,
    ReplaySimulator, SlotSnapshot, decode, encode, validate_fight, verify_replay, write_to_path,
};
use oakentower_rng::Well512;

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

fn prng_from_seed(seed: u32) -> PrngSnapshot {
    let rng = Well512::seeded(seed);
    let (words, cursor) = rng.snapshot();
    PrngSnapshot {
        words: Observed::Observed(words),
        cursor: Observed::Observed(cursor as u8),
        saved_seed: Observed::Observed(seed),
    }
}

fn events_mut(record: &mut FightRecord) -> &mut Vec<CombatEvent> {
    record.events.as_mut().into_option().expect("events")
}

fn build_synthetic_fixture(
    match_id: &str,
    initial: InitialState,
    config: SimConfig,
) -> FightRecord {
    let mut sim = CombatReplaySimulator::new(config);
    let out = sim
        .simulate(&initial)
        .expect("synthetic setup must succeed");
    let record = FightRecord {
        header: synthetic_header(match_id),
        initial,
        events: Observed::Observed(out.events),
        outcome: out.outcome,
        ticks: out.ticks,
    };
    validate_fight(&record).expect("synthetic record must pass OTFR structural validation");
    record
}

#[test]
fn synthetic_melee_combat_roundtrips_otfr_and_verifies_zero_divergence() {
    let initial = InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Observed(4),
        encounter_kind: Observed::Observed("synthetic_melee".to_owned()),
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: prng_from_seed(42),
        player: BoardSnapshot {
            hp: 120.0,
            max_hp: 120.0,
            shield: 10.0,
            slots: vec![SlotSnapshot {
                index: 0,
                slot_kind: Observed::Observed("normal".to_owned()),
                stat: Observed::Unavailable,
                position: Observed::Observed((165.0, 237.0)),
            }],
            items: vec![
                ItemSnapshot {
                    instance_id: 1001,
                    slug: "synthetic_blade".to_owned(),
                    slot_index: 0,
                    tier: 1,
                    cooldown: 1.5,
                    base_cooldown: 1.5,
                    damage: 18.0,
                    crit_percent: 35.0,
                    position: Observed::Observed((165.0, 237.0)),
                    ..ItemSnapshot::default()
                }
                .with_stats([
                    ("bleed", 3.0),
                    ("poison", 4.0),
                    ("burn", 5.0),
                    ("shield", 6.0),
                ]),
            ],
            ..BoardSnapshot::default()
        },
        opponent: BoardSnapshot {
            hp: 110.0,
            max_hp: 110.0,
            shield: 15.0,
            slots: vec![SlotSnapshot {
                index: 0,
                slot_kind: Observed::Observed("normal".to_owned()),
                stat: Observed::Unavailable,
                position: Observed::Observed((1060.0, 237.0)),
            }],
            items: vec![
                ItemSnapshot {
                    instance_id: 2001,
                    slug: "synthetic_club".to_owned(),
                    slot_index: 0,
                    tier: 1,
                    cooldown: 2.0,
                    base_cooldown: 2.0,
                    damage: 14.0,
                    crit_percent: 15.0,
                    position: Observed::Observed((1060.0, 237.0)),
                    ..ItemSnapshot::default()
                }
                .with_stats([("shield", 4.0)]),
            ],
            ..BoardSnapshot::default()
        },
        particle_carry: Observed::Unavailable,
    };

    let config = SimConfig::default();
    let fixture = build_synthetic_fixture("synthetic-melee-01", initial, config);

    // Must contain StartOfCombat, DirectDamage, StatusApply, StatusTick (burn/poison), ShieldGain, and CombatEnd.
    assert!(
        fixture
            .events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::PrngCheckpoint { .. }))
    );
    assert!(
        fixture
            .events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::DirectDamage { .. }))
    );
    assert!(
        fixture
            .events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::ShieldGain { .. }))
    );
    assert!(fixture.events().iter().any(|e| matches!(
        &e.kind,
        EventKind::StatusTick { status, .. } if status == "burn"
    )));
    assert!(fixture.events().iter().any(|e| matches!(
        &e.kind,
        EventKind::StatusTick { status, .. } if status == "poison"
    )));
    assert!(
        fixture
            .events()
            .iter()
            .any(|e| e.phase == EventPhase::CombatEnd && matches!(e.kind, EventKind::Death { .. }))
    );
    assert_eq!(
        fixture.outcome.winner,
        Observed::Observed(OutcomeWinner::Player)
    );

    // Binary .otfr round-trip + validate + verify_replay
    let encoded = encode(&fixture).expect("encode .otfr");
    let decoded: FightRecord = decode(&encoded).expect("decode .otfr");
    assert_eq!(validate_fight(&decoded), Ok(()));
    assert_eq!(decoded, fixture);

    let mut replay_sim = CombatReplaySimulator::new(config);
    let summary = verify_replay(&decoded, &mut replay_sim, 1e-6).expect("replay must match");
    assert_eq!(summary.events_compared, decoded.events().len());
    assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));

    // File helper round-trip
    let mut tmp = std::env::temp_dir();
    tmp.push(format!(
        "oakentower_combat_synthetic_melee_{}.otfr",
        std::process::id()
    ));
    write_to_path(&decoded, &tmp).expect("write temp .otfr");
    let file_summary = verify_otfr_file(&tmp, config, 1e-6).expect("verify_otfr_file must pass");
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(file_summary, summary);
}

#[test]
fn synthetic_ranged_projectile_flight_is_speedup_invariant_and_reorders_vs_dots() {
    let make_initial = |slot_index: u16, x: f64, speedup: u8| InitialState {
        room_speed: 60,
        speedup,
        day: Observed::Observed(1),
        encounter_kind: Observed::Observed("synthetic_ranged".to_owned()),
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: prng_from_seed(1337),
        player: BoardSnapshot {
            hp: 200.0,
            max_hp: 200.0,
            shield: 0.0,
            slots: vec![SlotSnapshot {
                index: slot_index,
                slot_kind: Observed::Observed("normal".to_owned()),
                stat: Observed::Unavailable,
                position: Observed::Observed((x, 237.0)),
            }],
            items: vec![
                // Fast melee igniter applies Burn on tick 60 (1x) / tick 30 (2x)
                ItemSnapshot {
                    instance_id: 10,
                    slug: "synthetic_igniter".to_owned(),
                    slot_index,
                    tier: 1,
                    cooldown: 1.0,
                    base_cooldown: 1.0,
                    damage: 1.0,
                    crit_percent: 0.0,
                    position: Observed::Observed((x, 237.0)),
                    ..ItemSnapshot::default()
                }
                .with_stats([("burn", 5.0)]),
                // Ranged bow fires at tick 60 (1x) / tick 30 (2x) with slow arrow speed
                // so flight takes ~21-25 frames regardless of 1x vs 2x!
                ItemSnapshot {
                    instance_id: 11,
                    slug: "synthetic_bow".to_owned(),
                    slot_index,
                    tier: 1,
                    cooldown: 1.0,
                    base_cooldown: 1.0,
                    damage: 25.0,
                    crit_percent: 0.0,
                    position: Observed::Observed((x, 237.0)),
                    ..ItemSnapshot::default()
                }
                .with_stats([("ranged", 1.0), ("projectile_speed", 18.0)]),
            ],
            ..BoardSnapshot::default()
        },
        opponent: BoardSnapshot {
            hp: 150.0,
            max_hp: 150.0,
            shield: 0.0,
            slots: vec![],
            items: vec![],
            ..BoardSnapshot::default()
        },
        particle_carry: Observed::Unavailable,
    };

    let config = SimConfig::default();

    let run = |slot_index: u16, x: f64, speedup: u8| {
        let mut sim = CombatReplaySimulator::new(config);
        let out = sim
            .simulate(&make_initial(slot_index, x, speedup))
            .expect("setup must succeed");
        let first_spawn = out
            .events
            .iter()
            .find(|e| matches!(e.kind, EventKind::ProjectileSpawn { .. }))
            .expect("must spawn projectile")
            .tick;
        let first_impact = out
            .events
            .iter()
            .find(|e| matches!(e.kind, EventKind::ProjectileImpact { .. }))
            .expect("must impact target")
            .tick;
        let first_burn = out
            .events
            .iter()
            .find(|e| matches!(&e.kind, EventKind::StatusTick { status, .. } if status == "burn"))
            .expect("must tick burn")
            .tick;
        (first_spawn, first_impact, first_burn)
    };

    // Front column (slot 1, x=305) vs Back column (slot 0, x=165)
    let (front_spawn_1x, front_impact_1x, front_burn_1x) = run(1, 305.0, 1);
    let (front_spawn_2x, front_impact_2x, front_burn_2x) = run(1, 305.0, 2);
    let (back_spawn_1x, back_impact_1x, back_burn_1x) = run(0, 165.0, 1);
    let (back_spawn_2x, back_impact_2x, back_burn_2x) = run(0, 165.0, 2);

    let front_flight_1x = front_impact_1x - front_spawn_1x;
    let front_flight_2x = front_impact_2x - front_spawn_2x;
    let back_flight_1x = back_impact_1x - back_spawn_1x;
    let back_flight_2x = back_impact_2x - back_spawn_2x;

    // 1. Flight time is strictly invariant between 1x and 2x speedup.
    assert_eq!(front_flight_1x, front_flight_2x);
    assert_eq!(back_flight_1x, back_flight_2x);

    // 2. Front slot (x=305) arrives strictly earlier than back slot (x=165).
    assert!(
        front_flight_1x < back_flight_1x,
        "front ({front_flight_1x}f) should arrive faster than back ({back_flight_1x}f)"
    );

    // 3. Relative ordering vs Burn flips between 1x and 2x!
    // At 1x: Burn interval is 30f -> arrow arrives BEFORE first Burn tick (flight < 30).
    assert!(
        front_impact_1x < front_burn_1x && back_impact_1x < back_burn_1x,
        "at 1x, arrow impact ({front_impact_1x}/{back_impact_1x}) should precede Burn ({front_burn_1x}/{back_burn_1x})"
    );
    // At 2x: Burn interval halves to 15f, while arrow flight is STILL ~20+ frames ->
    // Burn ticks BEFORE the arrow impacts!
    assert!(
        front_burn_2x < front_impact_2x && back_burn_2x < back_impact_2x,
        "at 2x, Burn ({front_burn_2x}/{back_burn_2x}) should precede arrow impact ({front_impact_2x}/{back_impact_2x})"
    );
}

#[test]
fn synthetic_sudden_death_timing_and_player_tie_breaker() {
    let make_empty_stalemate = |speedup: u8, hp: f64| InitialState {
        room_speed: 60,
        speedup,
        day: Observed::Observed(1),
        encounter_kind: Observed::Observed("synthetic_sudden_death".to_owned()),
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: prng_from_seed(7),
        player: BoardSnapshot {
            hp,
            max_hp: hp,
            shield: 0.0,
            slots: vec![],
            items: vec![],
            ..BoardSnapshot::default()
        },
        opponent: BoardSnapshot {
            hp,
            max_hp: hp,
            shield: 0.0,
            slots: vec![],
            items: vec![],
            ..BoardSnapshot::default()
        },
        particle_carry: Observed::Unavailable,
    };

    let config = SimConfig::default();

    // 1x stalemate with equal HP = 2.0: first Sudden Death tick at exact tick 1698,
    // killing both towers simultaneously -> Player wins via tie_breaker_used = true.
    let mut sim1 = CombatReplaySimulator::new(config);
    let out1 = sim1
        .simulate(&make_empty_stalemate(1, 2.0))
        .expect("setup must succeed");
    let first_sd_1x = out1
        .events
        .iter()
        .find(|e| e.phase == EventPhase::SuddenDeath)
        .expect("1x stalemate must reach Sudden Death");
    assert_eq!(first_sd_1x.tick, 1698);
    assert_eq!(
        out1.outcome.winner,
        Observed::Observed(OutcomeWinner::Player)
    );
    assert_eq!(out1.outcome.tie_breaker_used, Observed::Observed(true));

    // 2x stalemate with equal HP = 2.0: first Sudden Death tick at exact tick 879,
    // killing both towers simultaneously -> Player wins via tie_breaker_used = true.
    let mut sim2 = CombatReplaySimulator::new(config);
    let out2 = sim2
        .simulate(&make_empty_stalemate(2, 2.0))
        .expect("setup must succeed");
    let first_sd_2x = out2
        .events
        .iter()
        .find(|e| e.phase == EventPhase::SuddenDeath)
        .expect("2x stalemate must reach Sudden Death");
    assert_eq!(first_sd_2x.tick, 879);
    assert_eq!(
        out2.outcome.winner,
        Observed::Observed(OutcomeWinner::Player)
    );
    assert_eq!(out2.outcome.tie_breaker_used, Observed::Observed(true));
}

#[test]
fn synthetic_first_divergence_pinpoints_exact_phase_tick_order_and_field() {
    let initial = InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Observed(1),
        encounter_kind: Observed::Observed("synthetic_divergence".to_owned()),
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: prng_from_seed(99),
        player: BoardSnapshot {
            hp: 80.0,
            max_hp: 80.0,
            shield: 0.0,
            slots: vec![],
            items: vec![ItemSnapshot {
                instance_id: 501,
                slug: "synthetic_axe".to_owned(),
                slot_index: 0,
                tier: 1,
                cooldown: 1.0,
                base_cooldown: 1.0,
                damage: 20.0,
                crit_percent: 25.0,
                position: Observed::Observed((165.0, 237.0)),
                ..ItemSnapshot::default()
            }],
            ..BoardSnapshot::default()
        },
        opponent: BoardSnapshot {
            hp: 80.0,
            max_hp: 80.0,
            shield: 0.0,
            slots: vec![],
            items: vec![],
            ..BoardSnapshot::default()
        },
        particle_carry: Observed::Unavailable,
    };

    let config = SimConfig::default();
    let fixture = build_synthetic_fixture("synthetic-div-01", initial, config);
    let bytes = encode(&fixture).expect("encode");

    // 1. Mutate a single DirectDamage event's `after.opponent_hp`
    let mut mutated_hp: FightRecord = decode(&bytes).expect("decode");
    let dmg_idx = mutated_hp
        .events()
        .iter()
        .position(|e| matches!(e.kind, EventKind::DirectDamage { .. }))
        .expect("must have DirectDamage event");
    let expected_tick = mutated_hp.events()[dmg_idx].tick;
    let expected_order = mutated_hp.events()[dmg_idx].order;
    let expected_phase = mutated_hp.events()[dmg_idx].phase;
    if let Observed::Observed(ref mut hp) = events_mut(&mut mutated_hp)[dmg_idx].after.opponent_hp {
        *hp += 1.0;
    }

    let mut sim = CombatReplaySimulator::new(config);
    let ReplayError::Divergence(div_hp) =
        verify_replay(&mutated_hp, &mut sim, 1e-6).expect_err("must catch HP divergence")
    else {
        panic!("expected divergence");
    };
    assert_eq!(div_hp.location.phase, expected_phase);
    assert_eq!(div_hp.location.tick, expected_tick);
    assert_eq!(div_hp.location.order, expected_order);
    assert_eq!(div_hp.field, format!("events[{dmg_idx}].after.opponent_hp"));

    // 2. Mutate a single event's `prng_cursor`
    let mut mutated_cursor: FightRecord = decode(&bytes).expect("decode");
    if let Observed::Observed(ref mut c) = events_mut(&mut mutated_cursor)[dmg_idx].prng_cursor {
        *c = (*c + 1) % 16;
    }
    let ReplayError::Divergence(div_cursor) =
        verify_replay(&mutated_cursor, &mut sim, 1e-6).expect_err("must catch PRNG divergence")
    else {
        panic!("expected divergence");
    };
    assert_eq!(div_cursor.location.phase, expected_phase);
    assert_eq!(div_cursor.location.tick, expected_tick);
    assert_eq!(div_cursor.location.order, expected_order);
    assert_eq!(div_cursor.field, format!("events[{dmg_idx}].prng_cursor"));
}

#[test]
fn synthetic_unavailable_fields_are_skipped_without_false_divergence() {
    let initial = InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Unavailable,
        encounter_kind: Observed::Unavailable,
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: prng_from_seed(2026),
        player: BoardSnapshot {
            hp: 60.0,
            max_hp: 60.0,
            shield: 5.0,
            slots: vec![],
            items: vec![ItemSnapshot {
                instance_id: 701,
                slug: "synthetic_spear".to_owned(),
                slot_index: 0,
                tier: 1,
                cooldown: 1.0,
                base_cooldown: 1.0,
                damage: 25.0,
                crit_percent: 0.0,
                position: Observed::Unavailable,
                ..ItemSnapshot::default()
            }],
            ..BoardSnapshot::default()
        },
        opponent: BoardSnapshot {
            hp: 50.0,
            max_hp: 50.0,
            shield: 0.0,
            slots: vec![],
            items: vec![],
            ..BoardSnapshot::default()
        },
        particle_carry: Observed::Unavailable,
    };

    let config = SimConfig::default();
    let mut fixture = build_synthetic_fixture("synthetic-unavail-01", initial, config);

    // Strip `prng_cursor` and optional vitals to `Observed::Unavailable` across events & outcome
    for ev in events_mut(&mut fixture) {
        ev.prng_cursor = Observed::Unavailable;
        ev.before.player_shield = Observed::Unavailable;
        ev.after.player_shield = Observed::Unavailable;
    }
    fixture.outcome.player_shield = Observed::Unavailable;
    fixture.outcome.tie_breaker_used = Observed::Unavailable;

    assert_eq!(validate_fight(&fixture), Ok(()));

    let mut sim = CombatReplaySimulator::new(config);
    let summary = verify_replay(&fixture, &mut sim, 1e-6)
        .expect("Unavailable fields in fixture must be skipped cleanly");
    assert_eq!(summary.events_compared, fixture.events().len());
    assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));

    // Sanity check: even with Unavailable fields elsewhere, an Observed mismatch still fails!
    fixture.outcome.winner = Observed::Observed(OutcomeWinner::Opponent);
    let ReplayError::Divergence(div) = verify_replay(&fixture, &mut sim, 1e-6)
        .expect_err("Observed outcome mismatch must still be caught")
    else {
        panic!("expected divergence");
    };
    assert_eq!(div.location.phase, EventPhase::CombatEnd);
    assert_eq!(div.field, "outcome.winner");
}

/// A record that only holds tower states and frame times, as from a recorder without events.
#[test]
fn recorded_frame_times_and_ticks_replay_without_events() {
    let mut bow = ItemSnapshot {
        instance_id: 1,
        slug: "regular_bow".to_owned(),
        tier: 1,
        cooldown: 1.0,
        base_cooldown: 1.0,
        damage: 20.0,
        ..ItemSnapshot::default()
    }
    .with_stats([("ranged", 1.0), ("poison", 3.0)]);
    bow.slot_index = 0;
    let tower = |items| BoardSnapshot {
        hp: 100.0,
        max_hp: 100.0,
        items,
        ..BoardSnapshot::default()
    };
    let mut initial = InitialState {
        room_speed: 60,
        speedup: 1,
        prng: prng_from_seed(5),
        player: tower(vec![bow]),
        opponent: tower(vec![]),
        ..InitialState::default()
    };
    let config = SimConfig::default();
    let first_impact = |record: &FightRecord| {
        let mut events = record.events().iter();
        events
            .find(|e| matches!(e.kind, EventKind::ProjectileImpact { .. }))
            .expect("impact")
            .tick
    };
    let steady = build_synthetic_fixture("steady", initial.clone(), config);

    initial.frame_times = (1..=600)
        .map(|tick| FrameTime {
            tick,
            fps: 30.0,
            delta_time_us: 1_000_000.0 / 30.0,
        })
        .collect();
    let mut slow = build_synthetic_fixture("slow", initial, config);
    // The measured frame rate only changes the spin, which an arrow does not have.
    assert_eq!(first_impact(&slow), first_impact(&steady));

    slow.events = Observed::Unavailable;
    let item = slow.ticks[10].items[0];
    assert_eq!(item.cooldown_ticks, Observed::Observed(50.0));
    assert_eq!(item.damage, Observed::Observed(20.0));
    slow.ticks.retain(|sample| sample.tick % 7 != 3);
    let decoded: FightRecord = decode(&encode(&slow).unwrap()).unwrap();
    let mut sim = CombatReplaySimulator::new(config);
    let summary = verify_replay(&decoded, &mut sim, 1e-6).expect("replay must match");
    assert_eq!(summary.events_compared, 0);
    assert_eq!(summary.ticks_compared, slow.ticks.len());

    // A changed start shows up in the tick samples.
    slow.initial.player.items[0].damage = 21.0;
    let Err(ReplayError::Divergence(div)) = verify_replay(&slow, &mut sim, 1e-6) else {
        panic!("expected divergence");
    };
    assert!(div.field.starts_with("tick."), "{div}");
}
