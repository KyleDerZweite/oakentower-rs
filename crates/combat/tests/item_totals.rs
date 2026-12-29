//! Totals of the result screen: triggers, damage, Shield and Heal of every item.

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{CombatEngine, SimConfig, verify_observation};
use oakentower_records::{
    BoardSnapshot, EventKind, FightObservation, InitialState, ItemResult, ItemSnapshot, Observed,
    OutcomeWinner, PrngSnapshot, Side, SlotSnapshot,
};

fn catalog() -> TypedItemCatalog {
    let data_dir = resolve_data_dir().unwrap().unwrap();
    TypedItemCatalog::from_catalog(&Catalog::load(&data_dir).unwrap()).unwrap()
}

/// An item with a cooldown in seconds. The slot is its ID.
fn item(slug: &str, slot: u16, star: u8, cooldown: f64, stats: &[(&str, f64)]) -> ItemSnapshot {
    let stat = |key: &str| stats.iter().find(|(k, _)| *k == key).map_or(0.0, |s| s.1);
    let others = stats
        .iter()
        .filter(|(k, _)| !["damage", "crit"].contains(k));
    ItemSnapshot {
        instance_id: u64::from(slot),
        slug: slug.to_owned(),
        slot_index: slot,
        tier: star + 1,
        cooldown,
        base_cooldown: cooldown,
        damage: stat("damage"),
        crit_percent: stat("crit"),
        ..ItemSnapshot::default()
    }
    .with_stats(others.copied())
}

/// An item that casts once, on tick 60.
fn once(slug: &str, star: u8, stats: &[(&str, f64)]) -> ItemSnapshot {
    item(slug, 0, star, 1.0, &[stats, &[("charges", 1.0)]].concat())
}

fn board(items: Vec<ItemSnapshot>) -> BoardSnapshot {
    let slots = (0..6).map(|index| SlotSnapshot {
        index,
        ..SlotSnapshot::default()
    });
    BoardSnapshot {
        hp: 10_000.0,
        max_hp: 10_000.0,
        slots: slots.collect(),
        items,
        ..BoardSnapshot::default()
    }
}

/// A fight without recorded events.
fn fight_with(items: Vec<ItemSnapshot>, enemies: Vec<ItemSnapshot>, seed: u32) -> CombatEngine {
    build(items, enemies, seed, false)
}

fn build(
    items: Vec<ItemSnapshot>,
    enemies: Vec<ItemSnapshot>,
    seed: u32,
    record_events: bool,
) -> CombatEngine {
    let initial = InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Observed(1),
        encounter_kind: Observed::Unavailable,
        packs: Observed::Unavailable,
        frame_times: Vec::new(),
        prng: PrngSnapshot {
            saved_seed: Observed::Observed(seed),
            ..PrngSnapshot::default()
        },
        player: board(items),
        opponent: board(enemies),
        particle_carry: Observed::Unavailable,
    };
    let config = SimConfig {
        record_events,
        max_ticks: 300,
        ..SimConfig::default()
    };
    CombatEngine::from_initial(&initial, Some(&catalog()), config).unwrap()
}

fn fight(items: Vec<ItemSnapshot>) -> CombatEngine {
    fight_with(items, vec![], 3)
}

fn result(side: Side, id: u64, triggers: u32, [damage, shield, heal]: [f64; 3]) -> ItemResult {
    ItemResult {
        side,
        instance_id: id,
        triggers: Observed::Observed(triggers),
        damage: Observed::Observed(damage),
        shield: Observed::Observed(shield),
        heal: Observed::Observed(heal),
    }
}

/// Checks the triggers and the `[damage, shield, heal]` of the player's item in slot 0.
#[track_caller]
fn assert_totals(engine: CombatEngine, triggers: u32, values: [f64; 3]) {
    let items = engine.run().outcome.items;
    assert_eq!(items[0], result(Side::Player, 0, triggers, values));
}

#[test]
fn both_towers_report_every_item_and_a_new_fight_starts_at_zero() {
    let cast = || once("bone_club", 0, &[("damage", 5.0), ("shield", 7.0)]);
    // Two copies with the same ID on both towers stay apart.
    let start = || {
        let idle = item("bone_club", 1, 0, 99.0, &[("damage", 9.0)]);
        fight_with(vec![cast(), idle], vec![cast()], 3)
    };
    let expected = [
        result(Side::Player, 0, 1, [5.0, 7.0, 0.0]),
        result(Side::Player, 1, 0, [0.0; 3]),
        result(Side::Opponent, 0, 1, [5.0, 7.0, 0.0]),
    ];
    for _ in 0..2 {
        let result = start().run();
        assert!(result.events.is_empty());
        assert_eq!(result.outcome.items, expected);
    }
}

#[test]
fn melee_damage_counts_before_shield_and_with_the_crit() {
    let stats = [("damage", 10.0), ("crit", 100.0)];
    let mut engine = fight(vec![once("bone_club", 0, &stats)]);
    engine.state.opponent.health.shield = 15.0;
    assert_totals(engine, 1, [20.0, 0.0, 0.0]);
}

#[test]
fn overkill_counts_in_full() {
    let mut engine = fight(vec![once("bone_club", 0, &[("damage", 75.0)])]);
    engine.state.opponent.health.hp = 10.0;
    assert_totals(engine, 1, [75.0, 0.0, 0.0]);
}

#[test]
fn every_multicast_repeat_counts() {
    let stats = [
        ("damage", 5.0),
        ("shield", 3.0),
        ("heal", 2.0),
        ("multicast", 2.0),
    ];
    let engine = fight(vec![item("bone_club", 0, 0, 4.0, &stats)]);
    assert_totals(engine, 3, [15.0, 9.0, 6.0]);
}

#[test]
fn ranged_damage_counts_once_when_the_item_fires() {
    let bow = || once("bone_club", 0, &[("ranged", 1.0), ("damage", 10.0)]);
    let mut engine = fight(vec![bow()]);
    for tick in 1..=60 {
        engine.step_tick(tick);
    }
    assert_eq!(engine.state.projectiles.len(), 1);
    assert_eq!(engine.state.player.items[0].totals.damage, 10.0);
    assert_eq!(engine.state.opponent.health.hp, 10_000.0);

    let end = fight(vec![bow()]).run().outcome;
    assert_eq!(end.opponent_hp, Observed::Observed(9_990.0));
    assert_eq!(end.items[0], result(Side::Player, 0, 1, [10.0, 0.0, 0.0]));
}

#[test]
fn ranged_damage_uses_the_crit_of_the_cast() {
    let mut rolls_differ = false;
    for seed in 0..40 {
        let stats = [("ranged", 1.0), ("damage", 10.0), ("crit", 50.0)];
        let mut engine = fight_with(vec![once("bone_club", 0, &stats)], vec![], seed);
        for tick in 1..=60 {
            engine.step_tick(tick);
        }
        let cast_is_crit = engine.state.projectiles[0].cast_is_crit;
        let expected = if cast_is_crit { 20.0 } else { 10.0 };
        for tick in 61..=300 {
            engine.step_tick(tick);
        }
        assert_eq!(engine.state.player.items[0].totals.damage, expected);
        rolls_differ |= 10_000.0 - engine.state.opponent.health.hp != expected;
    }
    assert!(rolls_differ);
}

#[test]
fn overheal_counts_in_full() {
    for ranged in [0.0, 1.0] {
        let stats = [("heal", 30.0), ("ranged", ranged)];
        let engine = fight(vec![once("bone_club", 0, &stats)]);
        assert_totals(engine, 1, [0.0, 0.0, 30.0]);
    }
}

#[test]
fn lifesteal_counts_for_its_weapon_with_bleed_and_rounds_up() {
    let stats = [("damage", 10.0), ("lifesteal", 1.0)];
    let mut engine = fight(vec![once("bone_club", 0, &stats)]);
    engine.state.opponent.statuses.bleed = 5.0;
    // 15 damage landed, but only 10 of it are the item's own.
    assert_totals(engine, 1, [10.0, 0.0, 8.0]);
}

#[test]
fn lifesteal_and_shield_of_a_projectile_count_when_it_hits() {
    let stats = [
        ("ranged", 1.0),
        ("damage", 11.0),
        ("lifesteal", 1.0),
        ("shield", 4.0),
    ];
    let mut engine = fight(vec![once("bone_club", 0, &stats)]);
    for tick in 1..=60 {
        engine.step_tick(tick);
    }
    let totals = engine.state.player.items[0].totals;
    assert_eq!(
        (totals.damage, totals.shield, totals.heal),
        (11.0, 0.0, 0.0)
    );
    for tick in 61..=300 {
        engine.step_tick(tick);
    }
    let totals = engine.state.player.items[0].totals;
    assert_eq!(
        (totals.damage, totals.shield, totals.heal),
        (11.0, 4.0, 6.0)
    );
}

#[test]
fn debuff_damage_does_not_count() {
    let debuffs = [
        ("bleed", 5.0),
        ("burn", 20.0),
        ("poison", 20.0),
        ("shock", 20.0),
    ];
    for damage in [0.0, 10.0] {
        let stats = [&debuffs[..], &[("damage", damage)]].concat();
        let (end, summary) = fight(vec![once("bone_club", 0, &stats)]).run_with_summary();
        let landed = &summary.player.damage_by_source[0];
        assert!(landed.burn > 0.0 && landed.poison > 0.0 && landed.shock > 0.0);
        let expected = result(Side::Player, 0, 1, [damage, 0.0, 0.0]);
        assert_eq!(end.outcome.items[0], expected);
    }
    // The extra Bleed hits of Trident are Bleed damage too.
    let engine = fight(vec![once("trident", 3, &[("damage", 10.0)])]);
    assert_totals(engine, 1, [10.0, 0.0, 0.0]);
}

#[test]
fn separate_ability_damage_counts() {
    for (slug, star, bonus) in [
        ("dragonbone", 2, 300.0),
        ("log", 3, 1000.0),
        ("silver_lance", 3, 30.0),
    ] {
        // Dragonbone deals 3 times its Crit. A Crit doubles the hit, not the bonus.
        let engine = fight(vec![once(slug, star, &[("damage", 15.0), ("crit", 100.0)])]);
        assert_totals(engine, 1, [30.0 + bonus, 0.0, 0.0]);
    }
    // Decay deals its damage at the start of combat, which is not a trigger.
    let engine = fight(vec![item("decay", 0, 2, 99.0, &[])]);
    assert_totals(engine, 0, [1000.0, 0.0, 0.0]);
}

#[test]
fn executioner_counts_the_hp_it_removes() {
    let mut engine = fight(vec![item("executioner", 0, 0, 99.0, &[])]);
    engine.state.opponent.health.hp = 1200.0;
    engine.state.opponent.health.shield = 50.0;
    assert_totals(engine, 0, [1200.0, 0.0, 0.0]);
}

#[test]
fn warrior_shield_counts_its_own_orb_and_extra_shield() {
    let shield = once("bone_club", 0, &[("shield", 10.0)]);
    let engine = fight(vec![shield, item("warrior_shield", 1, 2, 99.0, &[])]);
    let expected = [
        result(Side::Player, 0, 1, [0.0, 10.0, 0.0]),
        result(Side::Player, 1, 0, [200.0, 50.0, 0.0]),
    ];
    let end = engine.run().outcome;
    assert_eq!(end.opponent_hp, Observed::Observed(9_800.0));
    assert_eq!(end.items, expected);
}

#[test]
fn dusk_shield_counts_its_opening_and_its_bonus() {
    // 2100 at the start, then 5 of the cast and 20% of 10,000 max HP.
    let engine = fight(vec![once("dusk_shield", 3, &[("shield", 5.0)])]);
    assert_totals(engine, 1, [0.0, 4105.0, 0.0]);
}

#[test]
fn the_shield_of_all_items_matches_the_shield_events() {
    let items = || {
        vec![
            item("sturdy_shield", 0, 0, 1.0, &[("shield", 10.0)]),
            item("warrior_shield", 1, 3, 1.5, &[("shield", 20.0)]),
        ]
    };
    let silent = fight(items()).run().outcome;
    let recorded = build(items(), vec![], 3, true).run();
    assert_eq!(recorded.outcome, silent);
    let events = recorded.events.iter().filter_map(|event| match event.kind {
        EventKind::ShieldGain { amount, .. } => Some(amount.unwrap_or(0.0)),
        _ => None,
    });
    let totals = silent.items.iter().map(|item| item.shield.unwrap_or(0.0));
    let total: f64 = totals.sum();
    assert!(total > 0.0);
    assert_eq!(events.sum::<f64>(), total);
}

#[test]
fn a_recording_is_compared_with_every_total() {
    let json = |stats: &str| {
        format!(
            r#"{{
              "schema_version": 1,
              "meta": {{ "game_version": "v0.6.5.6", "source": "manual" }},
              "player": {{
                "start_hp": 50, "end_hp": 54,
                "slots": [{{
                  "slot_index": 0,
                  "item": {{
                    "slug": "bone_club", "tier": 1, "cooldown": 1.0, "damage": 75.0,
                    "crit_percent": 0.0, "debuffs": {{ "shield": 6.0, "heal": 4.0 }}
                  }},
                  "stats": {{ {stats} }}
                }}]
              }},
              "opponent": {{ "start_hp": 50, "end_hp": -25, "slots": [] }}
            }}"#
        )
    };
    let catalog = catalog();
    let verify = |stats: &str| {
        let observation = FightObservation::from_json_str(&json(stats)).unwrap();
        verify_observation(&observation, Some(&catalog), SimConfig::default(), 1e-6)
    };
    let right = [
        ("triggers", "triggers", 1),
        ("total_damage", "damage", 75),
        ("total_shield", "shield", 6),
        ("total_heal", "heal", 4),
    ];
    let all = right.map(|(key, _, value)| format!(r#""{key}": {value}"#));
    let summary = verify(&all.join(",")).unwrap();
    assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));
    for (key, field, value) in right {
        // Each total is optional.
        verify(&format!(r#""{key}": {value}"#)).unwrap();
        let error = verify(&format!(r#""{key}": {}"#, value + 1)).unwrap_err();
        assert!(error.contains(&format!("].{field}")), "{error}");
    }
}
