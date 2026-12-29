//! Start-of-Combat, rotation and accounting tests on synthetic boards.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, CombatItem, SimConfig};
use oakentower_model::Rotation;
use oakentower_records::{
    BoardSnapshot, EventKind, FightRecord, InitialState, ItemSnapshot, Observed, PrngSnapshot,
    SlotSnapshot, decode, encode,
};

fn catalog() -> TypedItemCatalog {
    let record = |slug: &str, tag: &str, pack: &str| {
        format!(
            r#"{{"id":"{slug}","damage_type":"Melee","tags":["{tag}"],"packs":["{pack}"],
            "star_stats":{{"0":{{"cost":1}},"1":{{"cost":1}},"2":{{"cost":1}},"3":{{"cost":1}}}}}}"#
        )
    };
    let records = [
        record("twilights_edge", "Sword", "Dark"),
        record("black_rose", "Sword", "Dark"),
        record("bat_wing", "Bow", "Dark"),
        record("decay", "Spell", "Dark"),
        record("dark_orb", "Orb", "Dark"),
        record("dark_necklace", "Amulet", "Dark"),
        record("nightquill", "Amulet", "Neutral"),
        record("spikey_mace", "Mace", "Neutral"),
        record("astral_hammer", "Mace", "Neutral"),
        record("high_blade", "Sword", "Moon"),
        record("moonveil", "Magic", "Moon"),
        record("bone_club", "Mace", "Neutral"),
        record("log", "Mace", "Neutral"),
        record("stormguard", "Shield", "Storm"),
        record("trident", "Spear", "Dark"),
    ];
    TypedItemCatalog::from_records(records.iter().map(String::as_str)).unwrap()
}

/// `(slug, slot, star, cooldown, damage)` with the slot index as instance ID.
fn item(slug: &str, slot: u16, star: u8, cooldown: f64, damage: f64) -> ItemSnapshot {
    ItemSnapshot {
        instance_id: u64::from(slot),
        slug: slug.to_owned(),
        slot_index: slot,
        tier: star + 1,
        cooldown,
        base_cooldown: cooldown,
        damage,
        ..ItemSnapshot::default()
    }
}

fn initial(items: Vec<ItemSnapshot>, night_slot: Option<u16>) -> InitialState {
    let tower = |slots, items| BoardSnapshot {
        hp: 100_000.0,
        max_hp: 100_000.0,
        slots,
        items,
        ..BoardSnapshot::default()
    };
    let slots = (0..6)
        .map(|index| SlotSnapshot {
            index,
            slot_kind: Observed::from_option(
                (Some(index) == night_slot).then(|| "night".to_owned()),
            ),
            ..SlotSnapshot::default()
        })
        .collect();
    InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Observed(1),
        encounter_kind: Observed::Unavailable,
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: PrngSnapshot {
            saved_seed: Observed::Observed(3),
            ..PrngSnapshot::default()
        },
        player: tower(slots, items),
        opponent: tower(vec![], vec![]),
        particle_carry: Observed::Unavailable,
    }
}

fn engine(items: Vec<ItemSnapshot>, night_slot: Option<u16>) -> CombatEngine {
    CombatEngine::from_initial(
        &initial(items, night_slot),
        Some(&catalog()),
        SimConfig::default(),
    )
    .unwrap()
}

fn run(engine: &mut CombatEngine, ticks: u32) {
    for tick in 1..=ticks {
        engine.step_tick(tick);
    }
}

fn at(engine: &CombatEngine, slot: u16) -> &CombatItem {
    let items = &engine.state.player.items;
    items.iter().find(|it| it.slot_index == slot).unwrap()
}

#[test]
fn start_of_combat_runs_once_and_twice_on_a_night_slot() {
    for (night_slot, damage) in [(None, 17.0), (Some(1), 17.0), (Some(0), 24.0)] {
        let mut fight = engine(vec![item("twilights_edge", 0, 0, 3.0, 10.0)], night_slot);
        assert_eq!(at(&fight, 0).base_damage, 10.0);
        run(&mut fight, 5);
        assert_eq!(
            at(&fight, 0).base_damage,
            damage,
            "night slot {night_slot:?}"
        );
    }
}

#[test]
fn nightquill_repeats_the_tower_in_full_passes() {
    let mut fight = engine(
        vec![
            item("twilights_edge", 0, 0, 3.0, 0.0),
            item("nightquill", 1, 1, 0.0, 0.0),
        ],
        Some(0),
    );
    run(&mut fight, 1);
    assert_eq!(at(&fight, 0).base_damage, 2.0 * 7.0);
    // Star 1 adds two passes on tick 7, and the Night Slot doubles each of them.
    run(&mut fight, 6);
    assert_eq!(at(&fight, 0).base_damage, 6.0 * 7.0);

    // Two copies add their passes, and neither repeats the other. The Night Slot does not
    // double the pass of the one on it.
    let mut fight = engine(
        vec![
            item("twilights_edge", 0, 0, 3.0, 0.0),
            item("nightquill", 1, 0, 0.0, 0.0),
            item("nightquill", 2, 0, 0.0, 0.0),
        ],
        Some(1),
    );
    run(&mut fight, 7);
    assert_eq!(at(&fight, 0).base_damage, 3.0 * 7.0);
}

#[test]
fn a_night_slot_does_not_double_nightquill() {
    for star in 0..=3 {
        let damage = |night_slot| {
            let items = vec![
                item("twilights_edge", 0, 0, 3.0, 0.0),
                item("nightquill", 1, star, 0.0, 0.0),
            ];
            let mut fight = engine(items, night_slot);
            run(&mut fight, 20);
            at(&fight, 0).base_damage
        };
        assert!(damage(None) > 7.0);
        assert_eq!(damage(Some(1)), damage(None), "star {star}");
    }
}

#[test]
fn dark_necklace_repeats_start_of_combat_effects_on_trigger() {
    let mut fight = engine(
        vec![
            item("twilights_edge", 0, 0, 0.0, 0.0),
            item("dark_necklace", 1, 1, 1.0, 0.0),
        ],
        Some(0),
    );
    run(&mut fight, 59);
    assert_eq!(at(&fight, 0).base_damage, 14.0);
    // Two passes at star 1, each doubled by the Night Slot.
    fight.step_tick(60);
    assert_eq!(at(&fight, 0).base_damage, 14.0 + 28.0);
}

#[test]
fn bonus_stats_are_temporary_and_permanent_stats_are_reported() {
    let mut fight = engine(
        vec![
            item("black_rose", 0, 0, 0.0, 5.0),
            item("bat_wing", 1, 0, 0.0, 5.0),
        ],
        None,
    );
    run(&mut fight, 1);
    let rose = at(&fight, 0);
    assert_eq!((rose.damage_bonus, rose.crit_bonus), (20.0, 100.0));
    let gains = fight.summary().player.permanent_gains;
    assert!(
        gains
            .iter()
            .find(|g| g.slug == "black_rose")
            .unwrap()
            .is_zero()
    );
    let wing = gains.iter().find(|g| g.slug == "bat_wing").unwrap();
    assert_eq!(wing.delta.multicast, 3.0);
}

#[test]
fn tag_and_pack_counts_drive_start_of_combat_effects() {
    let mut fight = engine(
        vec![
            item("spikey_mace", 0, 0, 0.0, 0.0),
            item("bone_club", 1, 0, 0.0, 0.0),
            item("high_blade", 2, 1, 4.0, 0.0),
            item("moonveil", 3, 0, 0.0, 0.0),
        ],
        None,
    );
    run(&mut fight, 1);
    assert_eq!(at(&fight, 0).base_damage, 10.0);
    assert!((at(&fight, 2).base_cooldown - 3.2).abs() < 1e-9);
    assert_eq!(at(&fight, 2).multicast_bonus, 1);
    assert_eq!(at(&fight, 0).multicast_bonus, 0);
}

#[test]
fn astral_hammer_needs_four_maces_below_star_two() {
    let board = |maces: u16| {
        let mut items = vec![item("astral_hammer", 0, 0, 5.0, 10.0)];
        items.extend((1..maces).map(|slot| item("log", slot, 0, 0.0, 0.0)));
        items
    };
    for (maces, cooldown) in [(3, 5.0), (4, 1.0)] {
        let mut fight = engine(board(maces), None);
        run(&mut fight, 1);
        assert_eq!(at(&fight, 0).active_cooldown, cooldown);
        assert_eq!(at(&fight, 0).base_cooldown, 5.0);
    }
}

/// Recorded at 2x: 30 ticks left at the end of tick 1, first cast on tick 31.
#[test]
fn a_cooldown_restarted_at_the_start_of_combat_loses_no_tick() {
    let mut items = vec![item("astral_hammer", 0, 0, 3.5, 50.0)];
    items.extend((1..4).map(|slot| item("log", slot, 0, 0.0, 0.0)));
    let mut start = initial(items, None);
    start.speedup = 2;
    let mut fight =
        CombatEngine::from_initial(&start, Some(&catalog()), SimConfig::default()).unwrap();
    run(&mut fight, 1);
    assert_eq!(at(&fight, 0).cooldown_timer, Some(30.0));
    let full = fight.state.opponent.health.hp;
    for tick in 2..=30 {
        fight.step_tick(tick);
    }
    assert_eq!(fight.state.opponent.health.hp, full);
    fight.step_tick(31);
    assert_eq!(fight.state.opponent.health.hp, full - 50.0);
}

#[test]
fn a_repeat_restarts_the_short_cooldown_of_astral_hammer() {
    let mut fight = engine(
        vec![
            item("astral_hammer", 0, 2, 5.0, 10.0),
            item("nightquill", 1, 0, 0.0, 0.0),
        ],
        None,
    );
    run(&mut fight, 6);
    // 0.5 s are 30 frames. The hammer is the only Mace.
    let hammer = at(&fight, 0);
    assert_eq!(
        (hammer.cooldown_timer, hammer.base_damage),
        (Some(25.0), 13.0)
    );
    fight.step_tick(7);
    let hammer = at(&fight, 0);
    assert_eq!(
        (hammer.cooldown_timer, hammer.base_damage),
        (Some(30.0), 16.0)
    );
}

#[test]
fn a_repeat_restarts_the_cooldown_of_astral_hammer_without_stars() {
    let mut items = vec![item("astral_hammer", 0, 0, 5.0, 10.0)];
    items.extend((1..4).map(|slot| item("log", slot, 0, 0.0, 0.0)));
    items.push(item("nightquill", 4, 0, 0.0, 0.0));
    let mut fight = engine(items, None);
    run(&mut fight, 6);
    assert_eq!(at(&fight, 0).cooldown_timer, Some(55.0));
    fight.step_tick(7);
    assert_eq!(at(&fight, 0).cooldown_timer, Some(60.0));
}

#[test]
fn astral_hammer_keeps_the_short_cooldown_only_at_one_and_two_stars() {
    for (speedup, star, first, later) in [
        (1, 0, 60.0, 60.0),
        (1, 1, 30.0, 30.0),
        (1, 2, 30.0, 30.0),
        (1, 3, 30.0, 60.0),
        (2, 1, 15.0, 15.0),
        (2, 3, 15.0, 30.0),
    ] {
        let mut items = vec![item("astral_hammer", 0, star, 5.0, 10.0)];
        items.extend((1..4).map(|slot| item("log", slot, 0, 0.0, 0.0)));
        let mut state = initial(items, None);
        state.speedup = speedup;
        let mut fight =
            CombatEngine::from_initial(&state, Some(&catalog()), SimConfig::default()).unwrap();
        // The timer jumps up whenever a cooldown starts.
        let mut starts = Vec::new();
        let mut last = 0.0;
        for tick in 1..=200 {
            fight.step_tick(tick);
            let timer = at(&fight, 0).cooldown_timer.unwrap();
            if timer > last {
                starts.push(f64::from(tick));
            }
            last = timer;
        }
        let waits: Vec<f64> = starts.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert_eq!(waits[1], later, "star {star} at {speedup}x: {waits:?}");
        assert!((waits[0] - first).abs() <= 1.0, "star {star}: {waits:?}");
    }
}

#[test]
fn astral_hammer_without_the_short_cooldown_has_the_normal_minimum() {
    let mut fight = engine(vec![item("astral_hammer", 0, 0, 1.0, 10.0)], None);
    fight.state.player.items[0].active_cooldown = 0.3;
    run(&mut fight, 1);
    assert_eq!(at(&fight, 0).active_cooldown, 1.0);
}

#[test]
fn midas_goblet_gains_half_of_a_known_price() {
    let goblet = item("midas_goblet", 0, 0, 0.0, 1.0);
    let priced = goblet.clone().with_stats([("price", 61.0)]);
    for (goblet, damage) in [(goblet, 1.0), (priced, 32.0)] {
        let mut fight = engine(vec![goblet], None);
        run(&mut fight, 1);
        assert_eq!(at(&fight, 0).base_damage, damage);
    }
}

#[test]
fn start_of_combat_damage_is_recorded_and_credited() {
    let mut fight = engine(vec![item("decay", 0, 2, 0.0, 0.0)], None);
    run(&mut fight, 1);
    assert_eq!(fight.state.opponent.health.hp, 99_000.0);
    assert_eq!(fight.state.opponent.statuses.poison, 100.0);
    run(&mut fight, 61);
    let damage = &fight.summary().player.damage_by_source[0];
    assert_eq!((damage.direct, damage.poison), (1000.0, 100.0));
}

#[test]
fn dark_orb_triggers_dark_items_except_the_necklace() {
    let mut fight = engine(
        vec![
            item("dark_orb", 0, 0, 0.0, 0.0),
            item("trident", 1, 0, 0.0, 10.0),
            item("dark_necklace", 2, 0, 0.0, 0.0),
            item("bone_club", 3, 0, 0.0, 10.0),
        ],
        None,
    );
    run(&mut fight, 20);
    let summary = fight.summary().player;
    // One hit for 10 plus the 5 Bleed that Trident applied at the start.
    assert_eq!(summary.total_damage(), 15.0);
    let trident = &summary.damage_by_source[1];
    assert_eq!((trident.direct, trident.bleed), (10.0, 5.0));
}

#[test]
fn time_pendant_follows_its_rotation() {
    // Pendant in slot 2. Neighbors: up 0, right 3, down 4. Left is outside the tower.
    let cases = [
        (None, Some(4)),
        (Some(Rotation::Down), Some(4)),
        (Some(Rotation::Up), Some(0)),
        (Some(Rotation::Right), Some(3)),
        (Some(Rotation::Left), None),
    ];
    for (rotation, target) in cases {
        let mut pendant = item("time_pendant", 2, 0, 2.0, 0.0);
        pendant.rotation = rotation.into();
        let mut items = vec![pendant];
        items.extend([0, 1, 3, 4, 5].map(|slot| item("bone_club", slot, 0, 10.0, 1.0)));
        let mut fight = engine(items, None);
        run(&mut fight, 120);
        for slot in [0, 1, 3, 4, 5] {
            let expected = if Some(slot) == target { 420.0 } else { 480.0 };
            assert_eq!(
                at(&fight, slot).cooldown_timer,
                Some(expected),
                "{rotation:?} slot {slot}"
            );
        }
    }
}

#[test]
fn dream_catcher_shortens_the_running_cooldown_by_game_time_at_both_speeds() {
    for (speedup, first_cast) in [(1, 570), (2, 285)] {
        let mut state = initial(
            vec![
                item("bone_club", 0, 0, 10.0, 1.0),
                item("dream_catcher", 2, 0, 6.0, 0.0),
            ],
            None,
        );
        state.speedup = speedup;
        let result =
            CombatEngine::from_initial(&state, Some(&catalog()), SimConfig::default()).unwrap();
        let cast = result
            .run()
            .events
            .into_iter()
            .find(|e| matches!(e.kind, EventKind::DirectDamage { .. }))
            .unwrap();
        assert_eq!(cast.tick, first_cast);
    }
}

#[test]
fn rotation_survives_the_binary_format() {
    let mut pendant = item("time_pendant", 2, 0, 2.0, 0.0);
    pendant.rotation = Observed::Observed(Rotation::Right);

    let state = initial(vec![pendant], None);
    let (result, _) = CombatEngine::from_initial(&state, None, SimConfig::default())
        .unwrap()
        .run_with_summary();
    let record = FightRecord {
        header: oakentower_records::BuildHeader {
            game_version: "v0.6.5.6".to_owned(),
            build_digest: [0; 32],
            capture_source: oakentower_records::CaptureSource::Synthetic,
            captured_at_unix_ms: 0,
            match_id: String::new(),
            notes: String::new(),
        },
        initial: state,
        events: Observed::Observed(result.events),
        outcome: result.outcome,
        ticks: result.ticks,
    };
    let decoded: FightRecord = decode(&encode(&record).unwrap()).unwrap();
    assert_eq!(
        decoded.initial.player.items[0].rotation,
        Observed::Observed(Rotation::Right)
    );
}

#[test]
fn damage_sources_add_up_to_all_damage_without_sudden_death() {
    let items = vec![
        item("bone_club", 0, 0, 1.0, 7.0).with_stats([("bleed", 2.0)]),
        item("log", 1, 0, 1.5, 11.0).with_stats([("burn", 9.0)]),
        item("log", 2, 0, 2.0, 0.0).with_stats([("poison", 3.0)]),
        item("bone_club", 3, 0, 2.5, 5.0).with_stats([("burn", 4.0)]),
        item("stormguard", 4, 3, 3.0, 0.0).with_stats([("shock", 5.0)]),
    ];
    let mut fight = engine(items, None);
    run(&mut fight, 1900);
    let sudden_death: f64 = 2.0 * 4.0 + 4.0 * 3.0;
    let lost = 100_000.0 - fight.state.opponent.health.hp;
    let summary = fight.summary();
    let sudden_death_ticks = f64::from(fight.state.sudden_death_tick_count);
    assert_eq!(sudden_death_ticks, 7.0);
    assert!((summary.player.total_damage() - (lost - sudden_death)).abs() < 1e-6);
    assert_eq!(summary.opponent.total_damage(), 0.0);
    // Start of Combat plus one gain per trigger.
    assert_eq!(summary.player.shock_damage_gain, 20.0 * (1.0 + 10.0));

    let by_slot = |slot: u64| {
        let sources = &summary.player.damage_by_source;
        sources.iter().find(|s| s.instance_id == slot).unwrap()
    };
    assert!(by_slot(0).bleed > 0.0 && by_slot(1).bleed == 0.0);
    assert!(by_slot(1).burn > by_slot(3).burn && by_slot(3).burn > 0.0);
    assert!(by_slot(2).poison > 0.0 && by_slot(4).shock > 0.0);
}

#[test]
fn disabling_events_keeps_the_outcome() {
    let state = initial(vec![item("bone_club", 0, 2, 1.0, 900.0)], None);
    let simulate = |record_events| {
        let config = SimConfig {
            record_events,
            ..SimConfig::default()
        };
        CombatEngine::from_initial(&state, Some(&catalog()), config)
            .unwrap()
            .run_with_summary()
    };
    let (recorded, recorded_summary) = simulate(true);
    let (silent, silent_summary) = simulate(false);
    assert!(silent.events.is_empty() && !recorded.events.is_empty());
    assert_eq!(recorded.outcome, silent.outcome);
    assert_eq!(recorded_summary, silent_summary);
}

#[test]
fn simultaneous_death_goes_to_the_player_and_marks_the_tie() {
    let mut state = initial(vec![], None);
    state.player.hp = 1.0;
    state.opponent.hp = 1.0;
    let result = CombatEngine::from_initial(&state, None, SimConfig::default())
        .unwrap()
        .run();
    let winner = oakentower_records::OutcomeWinner::Player;
    assert_eq!(result.outcome.winner, Observed::Observed(winner));
    assert_eq!(result.outcome.tie_breaker_used, Observed::Observed(true));
    // First Sudden Death tick, detected one tick later. Both towers really are below 1 HP.
    assert_eq!(result.outcome.final_tick, Observed::Observed(1699));
}

#[test]
fn elvish_orb_ignores_multicast_from_its_first_cast_below_star_three() {
    // Each cast gives the bow above permanent Multicast: 1 at star 0, 5 at star 3.
    for (star, casts, per_cast) in [(0, 1, 1), (3, 2, 5)] {
        let orb = item("elvish_orb", 2, star, 3.0, 0.0).with_stats([("multicast", 1.0)]);
        let mut fight = engine(vec![item("refined_bow", 0, 0, 60.0, 1.0), orb], None);
        run(&mut fight, 200);
        assert_eq!(
            at(&fight, 0).base_multicast,
            casts * per_cast,
            "star {star}"
        );
    }
}

#[test]
fn lost_fragment_slows_itself_only_for_the_fight() {
    let mut fight = engine(vec![item("lost_fragment", 2, 0, 4.0, 0.0)], None);
    run(&mut fight, 250);
    let fragment = at(&fight, 2);
    assert_eq!(fragment.active_cooldown, 8.0);
    assert_eq!(fragment.base_cooldown, 4.0);
}

#[test]
fn a_fractional_cooldown_is_cut_down_to_whole_frames() {
    let staff = item("petal_staff", 0, 2, 4.1, 0.0).with_stats([("poison", 5.0)]);
    let mut state = initial(vec![staff], None);
    state.speedup = 2;
    let events = CombatEngine::from_initial(&state, None, SimConfig::default())
        .unwrap()
        .run()
        .events;
    let ticks = |apply: bool| -> Vec<u32> {
        events
            .iter()
            .filter(|e| match e.kind {
                EventKind::StatusApply { .. } => apply,
                EventKind::StatusTick { .. } => !apply,
                _ => false,
            })
            .map(|e| e.tick)
            .collect()
    };
    // 4.1 s at 2x is 123 frames minus the fraction that is cut off.
    assert_eq!(ticks(true)[..2], [122, 244]);
    assert_eq!(ticks(false)[..2], [152, 182]);
}

#[test]
fn an_observed_slot_bonus_replaces_the_usual_one() {
    // A Damage slot adds 8 on day 1.
    for (stat, damage) in [
        (Observed::Unavailable, 18.0),
        (Observed::Observed(11.0), 21.0),
    ] {
        let mut state = initial(vec![item("bone_club", 0, 0, 1.0, 10.0)], None);
        state.player.slots[0].slot_kind = Observed::Observed("damage".to_owned());
        state.player.slots[0].stat = stat;
        let mut fight =
            CombatEngine::from_initial(&state, Some(&catalog()), SimConfig::default()).unwrap();
        run(&mut fight, 60);
        assert_eq!(100_000.0 - fight.state.opponent.health.hp, damage);
    }
}

#[test]
fn granted_types_join_those_of_the_catalog() {
    let mut club = item("bone_club", 0, 0, 1.0, 10.0);
    let granted = ["fairy", "bow", "mace"].map(str::to_owned).to_vec();
    club.granted_tags = Observed::Observed(granted);
    let fight = engine(vec![club, item("bone_club", 1, 0, 1.0, 10.0)], None);
    let (granted, plain) = (at(&fight, 0), at(&fight, 1));
    assert!(granted.in_pack("Fairy") && !plain.in_pack("Fairy"));
    assert!(granted.has_bow_tag && !plain.has_bow_tag);
    // The club already is a Mace.
    assert_eq!(granted.type_count(), plain.type_count() + 2);
}

#[test]
fn a_partly_used_item_keeps_its_recorded_charge_capacity() {
    let charges = |stats: &[(&'static str, f64)]| {
        let bomb = item("log", 0, 0, 1.0, 0.0).with_stats(stats.iter().copied());
        let fight = engine(vec![bomb], None);
        let bomb = &fight.state.player.items[0];
        (bomb.charges_left, bomb.max_charges)
    };
    assert_eq!(charges(&[]), (None, None));
    assert_eq!(charges(&[("charges", 1.0)]), (Some(1.0), Some(1.0)));
    assert_eq!(charges(&[("max_charges", 3.0)]), (Some(3.0), Some(3.0)));
    assert_eq!(
        charges(&[("charges", 1.0), ("max_charges", 3.0)]),
        (Some(1.0), Some(3.0))
    );

    // Without a recorded capacity, the catalog knows that a used item can hold more.
    let mut state = initial(vec![item("arson_bomb", 0, 0, 1.0, 0.0)], None);
    let stats = r#"{"cost":1,"charges":3}"#;
    let record = format!(
        r#"{{"id":"arson_bomb","damage_type":"Ranged","tags":[],"packs":["Neutral"],
        "star_stats":{{"0":{stats},"1":{stats},"2":{stats},"3":{stats}}}}}"#
    );
    let catalog = TypedItemCatalog::from_records([record.as_str()]).unwrap();
    state.player.items[0].set_stat("charges", 0.0);
    let fight = CombatEngine::from_initial(&state, Some(&catalog), SimConfig::default()).unwrap();
    let bomb = &fight.state.player.items[0];
    assert_eq!(
        (bomb.charges_left, bomb.max_charges),
        (Some(0.0), Some(3.0))
    );
}
