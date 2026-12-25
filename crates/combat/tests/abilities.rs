//! Item ability tests on synthetic boards. Expected values follow the ability texts.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::effects::{AbilitySupport, ability_support};
use oakentower_combat::mechanics::projectile::ProjectileMotion;
use oakentower_combat::{CombatEngine, CombatItem, SimConfig};
use oakentower_otfr::{
    BoardSnapshot, EventKind, InitialState, ItemSnapshot, NumericTag, Observed, PrngSnapshot,
    SlotSnapshot,
};

/// `(slug, types, pack, rarity)` of the items on the test boards.
const ITEMS: &[(&str, &[&str], &str, &str)] = &[
    ("amber", &["Amulet"], "Crystal", "Epic"),
    ("arcane_orb", &["Orb"], "Arcane", "Epic"),
    ("bone_club", &["Mace"], "Neutral", "Common"),
    ("brass_shield", &["Shield"], "Neutral", "Rare"),
    ("coldshot", &["Bow"], "Frosty", "Rare"),
    (
        "crimson_amulet",
        &["Amulet", "Vampire"],
        "Vampire",
        "Legendary",
    ),
    ("cutlass", &["Sword"], "Neutral", "Epic"),
    ("diamond_axe", &["Axe"], "Crystal", "Rare"),
    ("divine_axe", &["Axe"], "Neutral", "Common"),
    ("draconic_spear", &["Spear"], "Dragon", "Common"),
    ("dragon_orb", &["Orb"], "Dragon", "Epic"),
    ("dragonbone", &["Dagger"], "Dragon", "Rare"),
    ("dread", &["Bow", "Vampire"], "Vampire", "Common"),
    ("executioner", &["Axe"], "Dark", "Legendary"),
    ("fairy_orb", &["Orb", "Fairy"], "Fairy", "Epic"),
    ("fairytale", &["Spell", "Fairy"], "Fairy", "Common"),
    ("fiery_war_axe", &["Axe"], "Flame", "Legendary"),
    ("flare", &["Artifact"], "Flame", "Common"),
    ("frostbound", &["Spell"], "Frosty", "Epic"),
    ("frozen_orb", &["Orb"], "Frosty", "Epic"),
    ("glacier", &["Sword"], "Frosty", "Epic"),
    ("hand_of_blood", &["Dagger", "Vampire"], "Vampire", "Epic"),
    ("harp", &["Artifact", "Fairy"], "Fairy", "Rare"),
    ("healers_oath", &["Mace"], "Holy", "Rare"),
    ("holy_sigil", &["Artifact"], "Holy", "Epic"),
    ("icicle", &["Magic"], "Frosty", "Epic"),
    ("ice_spear", &["Spear"], "Frosty", "Rare"),
    ("kingslayer", &["Sword"], "Dragon", "Legendary"),
    ("lifeguard", &["Shield"], "Neutral", "Rare"),
    ("lightning_to_go", &["Spell"], "Storm", "Common"),
    ("lily_pad_charm", &["Amulet", "Fairy"], "Fairy", "Epic"),
    ("mace_study", &["Spell"], "Neutral", "Rare"),
    ("morning_star", &["Mace"], "Storm", "Rare"),
    ("mug_of_bock", &["Artifact"], "Neutral", "Legendary"),
    ("novice_blade", &["Sword"], "Neutral", "Common"),
    ("paladins_hammer", &["Mace"], "Holy", "Common"),
    ("pan", &["Warfare"], "Neutral", "Epic"),
    ("petal_staff", &["Magic"], "Elven", "Common"),
    ("protector", &["Shield"], "Holy", "Epic"),
    ("razorleaf", &["Spell"], "Elven", "Epic"),
    ("recharge_rod", &["Magic"], "Neutral", "Epic"),
    ("shardfang", &["Dagger"], "Crystal", "Legendary"),
    ("sharpsteel", &["Dagger"], "Neutral", "Common"),
    ("skybolt", &["Spear"], "Storm", "Legendary"),
    ("spyglass", &["Artifact"], "Neutral", "Common"),
    ("sword_techniques", &["Spell"], "Neutral", "Rare"),
    ("tempest", &["Bow"], "Storm", "Epic"),
    ("toxins", &["Spell"], "Neutral", "Epic"),
    ("trigem", &["Relic"], "Neutral", "Legendary"),
    ("turnbound_ring", &["Ring"], "Neutral", "Epic"),
    ("venom_ring", &["Ring"], "Elven", "Epic"),
    ("vlado_s_mirror", &["Shield", "Vampire"], "Vampire", "Epic"),
    ("void_stinger", &["Sword"], "Arcane", "Legendary"),
    ("voidspike", &["Spear"], "Arcane", "Common"),
    ("wardbinder", &["Artifact"], "Neutral", "Epic"),
    ("warrior_shield", &["Shield"], "Neutral", "Legendary"),
];

fn catalog() -> TypedItemCatalog {
    let records: Vec<String> = ITEMS
        .iter()
        .map(|(slug, types, pack, rarity)| {
            format!(
                r#"{{"id":"{slug}","damage_type":"Melee","rarity":"{rarity}","tags":{types:?},
                "packs":["{pack}"],"star_stats":{{"0":{{}},"1":{{}},"2":{{}},"3":{{}}}}}}"#
            )
        })
        .collect();
    TypedItemCatalog::from_records(records.iter().map(String::as_str)).unwrap()
}

/// An item with a cooldown in seconds and extra stats such as `heal`.
/// `damage` and `crit` set the main stats. The slot index is the instance ID.
fn item(slug: &str, slot: u16, star: u8, cooldown: f64, stats: &[(&str, f64)]) -> ItemSnapshot {
    let stat = |key: &str| stats.iter().find(|(k, _)| *k == key).map_or(0.0, |s| s.1);
    ItemSnapshot {
        instance_id: u64::from(slot),
        slug: slug.to_owned(),
        slot_index: slot,
        tier: star + 1,
        cooldown,
        base_cooldown: cooldown,
        damage: stat("damage"),
        crit_percent: stat("crit"),
        position: Observed::Unavailable,
        extra_tags: stats
            .iter()
            .filter(|(key, _)| !matches!(*key, "damage" | "crit"))
            .map(|(key, value)| NumericTag {
                key: (*key).to_owned(),
                value: *value,
            })
            .collect(),
    }
}

/// Slots: `0 1`, `2 3`, `4 5`. Items without a cooldown only act when triggered.
fn fight_against(items: Vec<ItemSnapshot>, enemies: Vec<ItemSnapshot>) -> CombatEngine {
    fight_with(items, enemies, &[])
}

fn fight_with(
    items: Vec<ItemSnapshot>,
    enemies: Vec<ItemSnapshot>,
    perks: &[&str],
) -> CombatEngine {
    let tower = |items| BoardSnapshot {
        hp: 10_000.0,
        max_hp: 10_000.0,
        shield: 0.0,
        slots: (0..6)
            .map(|index| SlotSnapshot {
                index,
                slot_kind: "normal".to_owned(),
                position: Observed::Unavailable,
            })
            .collect(),
        items,
        perks: vec![],
        potions: vec![],
    };
    let initial = InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Observed(1),
        encounter_kind: Observed::Unavailable,
        prng: PrngSnapshot {
            saved_seed: Observed::Observed(3),
            ..PrngSnapshot::default()
        },
        player: BoardSnapshot {
            perks: perks.iter().map(|&perk| perk.to_owned()).collect(),
            ..tower(items)
        },
        opponent: tower(enemies),
    };
    CombatEngine::from_initial(&initial, Some(&catalog()), SimConfig::default()).unwrap()
}

fn fight(items: Vec<ItemSnapshot>) -> CombatEngine {
    fight_against(items, vec![])
}

fn run(mut engine: CombatEngine, ticks: u32) -> CombatEngine {
    for tick in 1..=ticks {
        engine.step_tick(tick);
    }
    engine
}

fn at(engine: &CombatEngine, slot: u16) -> &CombatItem {
    let items = &engine.state.player.items;
    items.iter().find(|it| it.slot_index == slot).unwrap()
}

/// Casts of the player item in `slot`.
fn casts(engine: CombatEngine, slot: u64, ticks: u32) -> usize {
    let mut engine = engine;
    engine.config.max_ticks = ticks;
    engine
        .run()
        .events
        .iter()
        .filter(|e| {
            e.side == oakentower_otfr::Side::Player
                && matches!(&e.kind, EventKind::Trigger { source_instance_id, .. }
                    if *source_instance_id == Observed::Observed(slot))
        })
        .count()
}

#[test]
fn spyglass_gives_adjacent_items_permanent_crit() {
    for (star, crit, damage) in [
        (0, 5.0, 0.0),
        (1, 10.0, 0.0),
        (2, 20.0, 0.0),
        (3, 40.0, 10.0),
    ] {
        // Slot 0 touches 1 and 2, but not 3.
        let board = vec![
            item("spyglass", 0, star, 1.0, &[]),
            item("bone_club", 1, 0, 0.0, &[]),
            item("bone_club", 2, 0, 0.0, &[]),
            item("bone_club", 3, 0, 0.0, &[]),
        ];
        let end = run(fight(board), 60);
        for slot in [1, 2] {
            assert_eq!(at(&end, slot).base_crit, crit, "star {star}");
            assert_eq!(at(&end, slot).base_damage, damage, "star {star}");
        }
        assert_eq!(at(&end, 3).base_crit, 0.0);
        assert_eq!(at(&end, 0).base_crit, 0.0);
    }
}

#[test]
fn cleansing_items_remove_their_stacks_from_every_debuff() {
    // (slug, star, stacks after the third trigger) from 100 stacks of each debuff.
    let cases = [
        ("divine_axe", 0, 95.0),
        ("divine_axe", 1, 90.0),
        ("divine_axe", 2, 80.0),
        ("divine_axe", 3, 40.0),
        ("lifeguard", 0, 94.0),
        ("lifeguard", 1, 85.0),
        ("lifeguard", 2, 70.0),
        ("lifeguard", 3, 10.0),
        ("paladins_hammer", 0, 85.0),
        ("paladins_hammer", 1, 70.0),
        ("paladins_hammer", 2, 55.0),
        ("paladins_hammer", 3, 40.0),
    ];
    for (slug, star, left) in cases {
        let mut engine = fight(vec![item(slug, 0, star, 1.0, &[])]);
        let pools = &mut engine.state.player.statuses;
        (pools.bleed, pools.shock) = (100.0, 100.0);
        let end = run(engine, 180);
        let pools = end.state.player.statuses;
        assert_eq!((pools.bleed, pools.shock), (left, left), "{slug} {star}");
    }
    // Paladin's Hammer ignores debuffs below 25 stacks at star 0 and 1.
    let mut engine = fight(vec![item("paladins_hammer", 0, 1, 1.0, &[])]);
    engine.state.player.statuses.bleed = 24.0;
    engine.state.player.statuses.shock = 25.0;
    let pools = run(engine, 60).state.player.statuses;
    assert_eq!((pools.bleed, pools.shock), (24.0, 15.0));
}

#[test]
fn recharge_rod_adds_charges_and_removes_the_limit_at_star_three() {
    // The rod faces right. Its single Charge fires on tick 60.
    for (star, expected) in [(0, 2), (1, 3), (2, 2), (3, 5)] {
        let board = vec![
            item("recharge_rod", 0, star, 1.0, &[("charges", 1.0)]),
            item("bone_club", 1, 0, 1.0, &[("charges", 1.0)]),
        ];
        assert_eq!(casts(fight(board), 1, 300), expected, "star {star}");
    }
}

#[test]
fn trigger_items_cast_their_targets() {
    // (source, star, target, target slot, casts per trigger, slot that stays quiet)
    let cases = [
        ("holy_sigil", 3, 0, "paladins_hammer", 2, 1, 1),
        ("holy_sigil", 3, 1, "paladins_hammer", 2, 2, 1),
        ("holy_sigil", 3, 2, "paladins_hammer", 2, 3, 1),
        ("holy_sigil", 3, 3, "paladins_hammer", 2, 4, 1),
        ("amber", 3, 3, "shardfang", 2, 3, 1),
        ("lily_pad_charm", 2, 0, "fairytale", 0, 1, 4),
        ("lily_pad_charm", 2, 3, "fairytale", 0, 4, 4),
        ("vlado_s_mirror", 0, 0, "dread", 5, 1, 1),
        ("vlado_s_mirror", 0, 3, "dread", 5, 4, 1),
        ("wardbinder", 0, 2, "lifeguard", 1, 4, 5),
        ("wardbinder", 0, 3, "lifeguard", 5, 6, 1),
        ("frozen_orb", 0, 1, "icicle", 5, 2, 1),
    ];
    for (source, slot, star, target, target_slot, expected, quiet) in cases {
        let board = || {
            fight(vec![
                item(source, slot, star, 2.0, &[]),
                item(target, target_slot, 0, 0.0, &[]),
                item("bone_club", quiet, 0, 0.0, &[]),
            ])
        };
        let label = format!("{source} star {star}");
        assert_eq!(
            casts(board(), u64::from(target_slot), 200),
            expected,
            "{label}"
        );
        assert_eq!(casts(board(), u64::from(quiet), 200), 0, "{label}");
    }
}

#[test]
fn trigger_items_strengthen_their_targets_at_high_stars() {
    let sigil = run(
        fight(vec![
            item("holy_sigil", 1, 3, 1.0, &[]),
            item("paladins_hammer", 0, 0, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!(at(&sigil, 0).base_heal, 50.0);
    for (star, damage) in [(1, 0.0), (2, 2.0), (3, 10.0)] {
        let mirror = run(
            fight(vec![
                item("vlado_s_mirror", 0, star, 1.0, &[]),
                item("dread", 1, 0, 0.0, &[]),
            ]),
            60,
        );
        assert_eq!(at(&mirror, 1).base_damage, damage);
    }
    let orb = run(
        fight(vec![
            item("frozen_orb", 0, 3, 1.0, &[]),
            item("coldshot", 1, 0, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!(
        (at(&orb, 1).crit_bonus, at(&orb, 0).crit_bonus),
        (50.0, 0.0)
    );
}

#[test]
fn arcane_orb_gives_the_item_below_random_debuffs() {
    for (star, stacks) in [(0, 1.0), (1, 2.0), (2, 4.0), (3, 6.0)] {
        let end = run(
            fight(vec![
                item("arcane_orb", 0, star, 1.0, &[]),
                item("voidspike", 2, 0, 0.0, &[]),
                item("voidspike", 1, 0, 0.0, &[]),
            ]),
            60,
        );
        let sum = |it: &CombatItem| it.base_bleed + it.base_burn + it.base_poison + it.base_shock;
        assert_eq!((sum(at(&end, 2)), sum(at(&end, 1))), (stacks, 0.0));
    }
}

#[test]
fn draconic_spear_moves_its_crit_to_the_right() {
    for (star, own, given) in [
        (0, 0.0, 110.0),
        (1, 0.0, 210.0),
        (2, 0.0, 310.0),
        (3, 100.0, 310.0),
    ] {
        let end = run(
            fight(vec![
                item("draconic_spear", 0, star, 1.0, &[("crit", 100.0)]),
                item("bone_club", 1, 0, 0.0, &[("crit", 10.0)]),
            ]),
            60,
        );
        assert_eq!(at(&end, 0).base_crit, own, "star {star}");
        assert_eq!(at(&end, 1).base_crit, given, "star {star}");
    }
}

#[test]
fn dragon_orb_raises_max_hp_and_can_crit() {
    for (star, crit, gain) in [(0, 0.0, 50.0), (0, 100.0, 100.0), (3, 100.0, 800.0)] {
        let orb = item("dragon_orb", 0, star, 1.0, &[("crit", crit)]);
        let cutlass = item("cutlass", 1, 0, 0.0, &[]);
        let end = run(fight(vec![orb, cutlass]), 60);
        assert_eq!(end.state.player.max_hp, 10_000.0 + gain);
        // Cutlass gains 2 damage per Gold: 8 Gold, doubled by the Crit.
        assert_eq!(at(&end, 1).base_damage, if star == 3 { 32.0 } else { 0.0 });
    }
}

#[test]
fn counted_triggers_pay_out_on_every_nth_cast() {
    let shield = |star| {
        fight(vec![
            item("brass_shield", 0, star, 1.0, &[]),
            item("cutlass", 1, 0, 0.0, &[]),
        ])
    };
    // Cutlass gains 2 damage per Gold.
    for (star, ticks, damage) in [(0, 120, 0.0), (0, 180, 4.0), (1, 180, 8.0), (3, 180, 24.0)] {
        let end = run(shield(star), ticks);
        assert_eq!(at(&end, 1).base_damage, damage, "star {star}");
    }
    for (star, ticks, gain) in [
        (0, 60, 0.0),
        (0, 120, 2.0),
        (1, 120, 4.0),
        (2, 60, 4.0),
        (3, 60, 10.0),
    ] {
        let end = run(fight(vec![item("morning_star", 0, star, 1.0, &[])]), ticks);
        assert_eq!(end.summary().player.shock_damage_gain, gain, "star {star}");
    }
    // Diamond Axe counts the triggers of the item below it.
    for (star, ticks, bonus, base) in [(0, 360, 0.0, 0.0), (0, 420, 2.0, 0.0), (3, 120, 0.0, 2.0)] {
        let end = run(
            fight(vec![
                item("diamond_axe", 0, star, 0.0, &[]),
                item("bone_club", 2, 0, 1.0, &[]),
                item("bone_club", 1, 0, 0.5, &[]),
            ]),
            ticks,
        );
        let axe = at(&end, 0);
        assert_eq!((axe.bleed_bonus, axe.shock_bonus), (bonus, bonus));
        assert_eq!((axe.base_bleed, axe.base_shock), (base, base));
    }
}

#[test]
fn items_strengthen_the_matching_items_of_their_tower() {
    let end = run(
        fight(vec![
            item("harp", 0, 2, 1.0, &[]),
            item("fairytale", 1, 0, 0.0, &[]),
            item("bone_club", 2, 0, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!(
        (at(&end, 0).damage_bonus, at(&end, 1).damage_bonus),
        (3.0, 3.0)
    );
    assert_eq!(at(&end, 2).damage_bonus, 0.0);

    let end = run(
        fight(vec![
            item("flare", 0, 1, 1.0, &[]),
            item("voidspike", 1, 0, 0.0, &[("burn", 1.0)]),
            item("bone_club", 2, 0, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!((at(&end, 1).burn_bonus, at(&end, 2).burn_bonus), (2.0, 0.0));

    // Sword Techniques faces down. Star 3 reaches every Sword.
    for (star, below, other) in [
        (2, (10.0, 15.0), (0.0, 0.0)),
        (3, (20.0, 20.0), (20.0, 20.0)),
    ] {
        let end = run(
            fight(vec![
                item("sword_techniques", 0, star, 1.0, &[]),
                item("cutlass", 1, 0, 0.0, &[]),
                item("cutlass", 2, 0, 0.0, &[]),
            ]),
            60,
        );
        let gained = |slot| (at(&end, slot).base_damage, at(&end, slot).base_crit);
        assert_eq!((gained(2), gained(1)), (below, other));
    }
    let end = run(
        fight(vec![
            item("mace_study", 0, 2, 1.0, &[]),
            item("bone_club", 2, 0, 0.0, &[]),
        ]),
        60,
    );
    let club = at(&end, 2);
    assert_eq!(
        (club.base_damage, club.multicast_bonus, club.base_multicast),
        (3.0, 4, 0)
    );
}

#[test]
fn crits_strengthen_the_items_that_wait_for_them() {
    for (star, own, other) in [(0, 1.0, 0.0), (2, 4.0, 0.0), (3, 5.0, 5.0)] {
        let end = run(
            fight(vec![
                item("sharpsteel", 0, star, 1.0, &[("crit", 100.0)]),
                item("bone_club", 1, 0, 0.0, &[]),
            ]),
            60,
        );
        assert_eq!(
            (at(&end, 0).base_damage, at(&end, 1).base_damage),
            (own, other)
        );
    }
    // Frostbound counts every friendly Crit.
    let end = run(
        fight(vec![
            item("frostbound", 0, 1, 0.0, &[]),
            item("bone_club", 1, 0, 1.0, &[("crit", 100.0)]),
        ]),
        120,
    );
    assert_eq!(at(&end, 0).base_damage, 8.0);
}

#[test]
fn items_trigger_when_another_item_acts() {
    let count = |watcher: &str, star, source: &str, stats: &[(&str, f64)]| {
        let board = vec![
            item(watcher, 0, star, 0.0, &[]),
            item(source, 1, 0, 2.0, stats),
        ];
        casts(fight(board), 0, 200)
    };
    assert_eq!(count("coldshot", 0, "ice_spear", &[]), 1);
    assert_eq!(count("coldshot", 3, "ice_spear", &[]), 5);
    assert_eq!(count("coldshot", 3, "bone_club", &[]), 0);
    assert_eq!(count("healers_oath", 1, "bone_club", &[("heal", 5.0)]), 2);
    assert_eq!(count("healers_oath", 1, "bone_club", &[]), 0);
    assert_eq!(count("shardfang", 2, "bone_club", &[("bleed", 1.0)]), 3);
    assert_eq!(count("shardfang", 2, "bone_club", &[("burn", 1.0)]), 0);
    assert_eq!(count("fairytale", 0, "toxins", &[]), 1);
}

#[test]
fn shardfang_and_skybolt_ignore_their_blocked_debuff_below_star_two() {
    for (star, stacks) in [(0, 0.0), (1, 0.0), (2, 5.0)] {
        let end = run(
            fight(vec![
                item("shardfang", 0, star, 1.0, &[("bleed", 5.0)]),
                item("skybolt", 1, star, 1.0, &[("shock", 5.0)]),
            ]),
            60,
        );
        let pools = end.state.opponent.statuses;
        assert_eq!((pools.bleed, pools.shock), (stacks, stacks), "star {star}");
    }
}

#[test]
fn applied_debuffs_raise_damage() {
    let source = || item("bone_club", 1, 0, 1.0, &[("burn", 7.0), ("poison", 3.0)]);
    for (star, bonus, base) in [(0, 7.0, 0.0), (1, 14.0, 0.0), (2, 0.0, 7.0), (3, 0.0, 14.0)] {
        let end = run(
            fight(vec![item("fiery_war_axe", 0, star, 0.0, &[]), source()]),
            60,
        );
        assert_eq!(
            (at(&end, 0).damage_bonus, at(&end, 0).base_damage),
            (bonus, base)
        );
    }
    // Burn and Poison count as one application each.
    let end = run(
        fight(vec![
            item("voidspike", 0, 0, 0.0, &[]),
            source(),
            item("void_stinger", 2, 1, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!(at(&end, 0).damage_bonus, 4.0);
    assert_eq!(at(&end, 2).base_damage, 4.0);
}

#[test]
fn shield_and_lifesteal_reactions() {
    // (star, Shield after a gain of 10, damage)
    for (star, shield, damage) in [(0, 10.0, 50.0), (2, 60.0, 200.0), (3, 210.0, 400.0)] {
        let end = run(
            fight(vec![
                item("warrior_shield", 0, star, 0.0, &[]),
                item("bone_club", 1, 0, 1.0, &[("shield", 10.0)]),
            ]),
            60,
        );
        assert_eq!(end.state.player.health.shield, shield);
        assert_eq!(end.state.opponent.health.hp, 10_000.0 - damage);
    }
    let end = run(
        fight(vec![item(
            "hand_of_blood",
            0,
            3,
            1.0,
            &[("damage", 10.0), ("lifesteal", 1.0)],
        )]),
        60,
    );
    assert_eq!(at(&end, 0).base_damage, 22.0);
    assert_eq!(end.state.player.max_hp, 10_050.0);
}

#[test]
fn shock_and_poison_can_be_triggered_early() {
    let mut engine = fight(vec![
        item("tempest", 0, 2, 1.0, &[]),
        item("skybolt", 1, 0, 0.0, &[]),
    ]);
    engine.state.opponent.statuses.shock = 2.0;
    let end = run(engine, 60);
    // Three triggers, but only two stacks of 20 damage each.
    assert_eq!(end.state.opponent.health.hp, 10_000.0 - 40.0);
    assert_eq!(end.state.opponent.statuses.shock, 0.0);
    assert!(at(&end, 1).cast_queue.is_armed());

    // Petal Staff star 3 applies its Poison, then triggers all of it.
    let staff = item("petal_staff", 0, 3, 1.0, &[("poison", 8.0)]);
    let end = run(fight(vec![staff]), 60);
    assert_eq!(end.state.opponent.health.hp, 10_000.0 - 8.0);
    assert_eq!(at(&end, 0).base_poison, 13.0);

    let mut engine = fight(vec![item("toxins", 0, 2, 1.0, &[])]);
    engine.state.opponent.statuses.poison = 11.0;
    engine.state.opponent.health.shield = 5.0;
    let end = run(engine, 60);
    assert_eq!(end.state.opponent.health.hp, 10_000.0 - 33.0);
    assert_eq!(end.state.opponent.statuses.poison, 11.0);
}

#[test]
fn special_hits_change_the_damage_of_a_cast() {
    let hp = |engine: CombatEngine| run(engine, 60).state.opponent.health.hp;
    // 15 damage plus 3x 10% Crit chance.
    let bone = item("dragonbone", 0, 2, 1.0, &[("damage", 15.0), ("crit", 10.0)]);
    assert!([10_000.0 - 45.0, 10_000.0 - 90.0].contains(&hp(fight(vec![bone]))));

    let mut engine = fight(vec![item("novice_blade", 0, 2, 1.0, &[])]);
    engine.state.opponent.health.shield = 100.0;
    assert_eq!(run(engine, 60).state.opponent.health.shield, 60.0);

    let lightning = item("lightning_to_go", 0, 3, 1.0, &[("shock", 16.0)]);
    let end = run(fight(vec![lightning]), 60);
    assert_eq!(end.state.opponent.statuses.shock, 64.0);
}

#[test]
fn executioner_kills_at_its_threshold() {
    for (hp, dead) in [(1501.0, false), (1500.0, true)] {
        let mut engine = fight(vec![item("executioner", 0, 0, 0.0, &[])]);
        engine.state.opponent.health.hp = hp;
        assert_eq!(run(engine, 30).state.winner.is_some(), dead);
    }
}

#[test]
fn unique_types_and_neighbors_scale_gains() {
    let trigem = |other: &str| {
        run(
            fight(vec![
                item("trigem", 0, 1, 1.0, &[]),
                item("bone_club", 1, 0, 0.0, &[]),
                item(other, 2, 0, 0.0, &[]),
            ]),
            60,
        )
    };
    assert_eq!(at(&trigem("cutlass"), 1).base_damage, 10.0);
    assert_eq!(at(&trigem("morning_star"), 1).base_damage, 0.0);

    // Bone Club and Spyglass are Common, Cutlass is not a neighbor.
    let end = run(
        fight(vec![
            item("pan", 0, 0, 1.0, &[]),
            item("bone_club", 1, 0, 0.0, &[]),
            item("spyglass", 2, 0, 0.0, &[]),
            item("cutlass", 3, 0, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!(at(&end, 0).base_damage, 8.0);

    let end = run(
        fight(vec![
            item("kingslayer", 0, 1, 1.0, &[]),
            item("dragonbone", 1, 0, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!(at(&end, 0).base_damage, 4.0);
    // Star 3 also gains at the start of combat.
    let end = run(fight(vec![item("kingslayer", 0, 3, 1.0, &[])]), 60);
    assert_eq!(at(&end, 0).base_damage, 8.0);
}

#[test]
fn razorleaf_shortens_only_its_running_cooldown() {
    let end = run(
        fight(vec![
            item("razorleaf", 0, 1, 10.0, &[]),
            item("venom_ring", 1, 0, 1.0, &[]),
        ]),
        60,
    );
    // Ten seconds minus one second played and two seconds removed.
    assert_eq!(at(&end, 0).cooldown_timer, Some(420.0));
    assert_eq!(at(&end, 0).base_cooldown, 10.0);
}

#[test]
fn fairy_orb_shortens_the_cooldown_and_adds_types() {
    for (star, cooldown, types) in [(0, 3.8, 3), (1, 3.6, 3), (2, 3.2, 3), (3, 3.0, 19)] {
        let end = run(
            fight(vec![
                item("fairytale", 0, 0, 4.0, &[]),
                item("fairy_orb", 2, star, 1.0, &[]),
            ]),
            60,
        );
        let tale = at(&end, 0);
        assert!((tale.base_cooldown - cooldown).abs() < 1e-9, "star {star}");
        assert_eq!(tale.tags.len(), types, "star {star}");
    }
}

#[test]
fn turnbound_ring_shares_the_types_of_its_tower() {
    let end = run(
        fight(vec![
            item("turnbound_ring", 0, 0, 0.0, &[]),
            item("cutlass", 1, 0, 0.0, &[]),
            item("coldshot", 2, 0, 0.0, &[]),
        ]),
        1,
    );
    let ring = at(&end, 0);
    assert!(ring.has_tag("Ring") && ring.has_tag("Sword") && ring.has_bow_tag);
}

#[test]
fn icicle_pauses_enemy_cooldowns_for_two_seconds() {
    for (star, frozen) in [(0, 1), (1, 2), (3, 3)] {
        let enemies = (0..3)
            .map(|slot| item("bone_club", slot, 0, 10.0, &[]))
            .collect();
        let end = run(
            fight_against(
                vec![item("icicle", 0, star, 2.0, &[("charges", 1.0)])],
                enemies,
            ),
            300,
        );
        let delayed = end
            .state
            .opponent
            .items
            .iter()
            .filter(|it| it.cooldown_timer.unwrap() >= 300.0 + 119.0)
            .count();
        assert_eq!(delayed, frozen, "star {star}");
    }
}

#[test]
fn mug_of_bock_poisons_its_own_tower() {
    let board = || {
        fight(vec![
            item("mug_of_bock", 0, 1, 1.0, &[("charges", 1.0)]),
            item("bone_club", 1, 0, 0.0, &[]),
        ])
    };
    let end = run(board(), 120);
    assert_eq!(end.state.player.statuses.poison, 175.0);
    assert_eq!(end.state.player.health.hp, 10_000.0 - 175.0);
    assert_eq!(end.summary().opponent.total_damage(), 0.0);
    assert_eq!(casts(board(), 1, 120), 2);
}

#[test]
fn support_reports_only_abilities_with_missing_rules_as_unmodelled() {
    for star in 0..4 {
        for slug in ["frog_idol", "midas_goblet", "wild_magic"] {
            assert_eq!(ability_support(slug, star), AbilitySupport::Unmodelled);
        }
        for (slug, ..) in ITEMS {
            // Without an ability text at that star level there is nothing to simulate.
            let silent = matches!((*slug, star), ("bone_club", 0 | 1));
            if !silent {
                let support = ability_support(slug, star);
                assert_eq!(support, AbilitySupport::Modelled, "{slug} star {star}");
            }
        }
    }
    assert_eq!(ability_support("moon_knife", 3), AbilitySupport::Unmodelled);
    assert_eq!(
        ability_support("rainbow_rod", 1),
        AbilitySupport::Unmodelled
    );
}

/// A stat line with every debuff, Shield and Heal, and a guaranteed Crit.
const FULL_CRIT: &[(&str, f64)] = &[
    ("damage", 10.0),
    ("crit", 100.0),
    ("bleed", 1.0),
    ("burn", 3.0),
    ("poison", 5.0),
    ("shock", 7.0),
    ("shield", 11.0),
    ("heal", 13.0),
];

#[test]
fn a_crit_multiplies_only_damage() {
    // (perks, Shield, HP after a heal from 5000)
    let cases: [(&[&str], f64, f64); 3] = [
        (&[], 11.0, 5013.0),
        (&["perk4"], 11.0, 5026.0),
        (&["perk6"], 22.0, 5013.0),
    ];
    for (perks, shield, hp) in cases {
        let mut engine = fight_with(vec![item("bone_club", 0, 0, 1.0, FULL_CRIT)], vec![], perks);
        engine.state.player.health.hp = 5000.0;
        let end = run(engine, 60);
        let enemy = &end.state.opponent;
        let pools = enemy.statuses;
        assert_eq!(
            (pools.bleed, pools.burn, pools.poison, pools.shock),
            (1.0, 3.0, 5.0, 7.0)
        );
        // Twice 10 damage plus 1 Bleed.
        assert_eq!(enemy.health.hp, 10_000.0 - 21.0);
        assert_eq!(end.state.player.health.shield, shield, "{perks:?}");
        assert_eq!(end.state.player.health.hp, hp, "{perks:?}");
    }
}

/// Names of the player's effects in execution order.
fn effect_order(engine: CombatEngine) -> Vec<String> {
    let mut engine = engine;
    engine.config.max_ticks = 200;
    let mut order = Vec::new();
    for event in engine.run().events {
        let name = match event.kind {
            EventKind::StatusApply { status, .. } => status,
            EventKind::ShieldGain { .. } => "shield".to_owned(),
            EventKind::Heal { .. } => "heal".to_owned(),
            EventKind::DirectDamage { .. } | EventKind::ProjectileImpact { .. } => {
                "damage".to_owned()
            }
            EventKind::ProjectileSpawn { .. } => "launch".to_owned(),
            _ => continue,
        };
        order.push(name);
    }
    order
}

#[test]
fn effects_of_a_hit_run_in_a_fixed_order() {
    let mut stats = FULL_CRIT.to_vec();
    stats.extend([("lifesteal", 1.0), ("charges", 1.0)]);
    let melee = effect_order(fight(vec![item("bone_club", 0, 0, 1.0, &stats)]));
    // The second heal is the Lifesteal.
    let expected = [
        "bleed", "shock", "damage", "shield", "heal", "heal", "burn", "poison",
    ];
    assert_eq!(melee, expected);

    // A ranged item heals when it fires.
    stats.push(("ranged", 1.0));
    let ranged = effect_order(fight(vec![item("bone_club", 0, 0, 1.0, &stats)]));
    let expected = [
        "launch", "heal", "bleed", "damage", "heal", "shield", "burn", "poison", "shock",
    ];
    assert_eq!(ranged, expected);
}

#[test]
fn abilities_that_respond_to_a_cast_run_before_its_hit() {
    // Glacier counts its own cast: +10 damage and +16% Crit chance at star 3.
    let end = run(
        fight(vec![item("glacier", 0, 3, 1.0, &[("crit", -16.0)])]),
        60,
    );
    assert_eq!(end.state.opponent.health.hp, 10_000.0 - 10.0);
}

#[test]
fn lifesteal_heals_half_of_the_damage_with_bleed_rounded_up() {
    let stats = [("damage", 10.0), ("bleed", 3.0), ("lifesteal", 1.0)];
    let mut engine = fight(vec![item("bone_club", 0, 0, 1.0, &stats)]);
    engine.state.player.health.hp = 5000.0;
    assert_eq!(run(engine, 60).state.player.health.hp, 5007.0);
}

#[test]
fn crimson_amulet_answers_lifesteal_with_queued_casts() {
    let steal = [("damage", 10.0), ("lifesteal", 1.0), ("charges", 1.0)];
    for (star, expected, max_hp) in [
        (0, 1, 10_000.0),
        (1, 2, 10_000.0),
        (2, 3, 10_000.0),
        (3, 4, 10_100.0),
    ] {
        let board = || {
            fight(vec![
                item("bone_club", 0, 0, 1.0, &steal),
                item("crimson_amulet", 1, star, 0.0, &steal[..2]),
            ])
        };
        // The first cast follows one Multicast beat after the Lifesteal. Its own Lifesteal
        // causes no further casts.
        assert_eq!(casts(board(), 1, 65), 0, "star {star}");
        assert_eq!(casts(board(), 1, 66), 1, "star {star}");
        assert_eq!(casts(board(), 1, 300), expected, "star {star}");
        assert_eq!(run(board(), 300).state.player.max_hp, max_hp);
    }
}

#[test]
fn overheal_stays_until_the_tower_takes_its_turn() {
    // Bone Club acts before the player's tower, Protector after it.
    for (slug, same_tick) in [("bone_club", 10_000.0), ("protector", 10_030.0)] {
        let board = || fight(vec![item(slug, 0, 0, 1.0, &[("heal", 30.0)])]);
        assert_eq!(run(board(), 60).state.player.health.hp, same_tick, "{slug}");
        assert_eq!(run(board(), 61).state.player.health.hp, 10_000.0, "{slug}");
    }
}

#[test]
fn a_kill_counts_on_the_same_tick_only_before_the_result_check() {
    for (slug, final_tick) in [("bone_club", 60), ("cutlass", 61)] {
        let board = vec![item(slug, 0, 0, 1.0, &[("damage", 10_000.0)])];
        let outcome = fight(board).run().outcome;
        assert_eq!(outcome.final_tick, Observed::Observed(final_tick), "{slug}");
    }
}

#[test]
fn a_projectile_only_drifts_if_its_kind_already_had_its_turn() {
    let launched = |slug: &str| {
        let stats = [("damage", 1.0), ("ranged", 1.0)];
        let end = run(fight(vec![item(slug, 0, 0, 1.0, &stats)]), 60);
        let projectile = end.state.projectiles[0].active.clone();
        let ProjectileMotion::Curve(curve) = projectile.motion else {
            panic!("{slug} does not launch a curve");
        };
        (curve.t(), projectile.position)
    };
    // Razorleaf acts before its projectile, which already follows its curve.
    assert!(launched("razorleaf").0 > 0.0);
    // Launcher acts after its projectile: it moves by the launch speed alone.
    let (progress, position) = launched("launcher");
    let moved = (position.x - 165.0).hypot(position.y - 237.0);
    assert_eq!(progress, 0.0);
    assert!((moved - 0.03).abs() < 1e-9, "moved {moved}");
}
