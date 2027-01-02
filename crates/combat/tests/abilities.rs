//! Item ability tests on synthetic boards. Expected values follow observed fights and the ability texts.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::effects::{AbilitySupport, NeededInput, ability_support};
use oakentower_combat::mechanics::projectile::ProjectileMotion;
use oakentower_combat::{CombatEngine, CombatItem, SetupError, SimConfig};
use oakentower_records::{
    BoardSnapshot, EncounterChoice, EventKind, EventPhase, InitialState, ItemSnapshot, Observed,
    PrngSnapshot, Side, SlotSnapshot,
};

/// `(slug, types, pack, rarity)` of the items on the test boards.
const ITEMS: &[(&str, &[&str], &str, &str)] = &[
    ("ace_of_spades", &["Card"], "Neutral", "Rare"),
    ("arcane_cleaver", &["Axe"], "Arcane", "Common"),
    ("arcane_mace", &["Mace"], "Arcane", "Rare"),
    ("dragons_call", &["Bow"], "Dragon", "Legendary"),
    ("dusk_shield", &["Shield"], "Dark", "Rare"),
    ("frozen_jaw", &["Amulet"], "Frosty", "Legendary"),
    ("glass_knife", &["Dagger"], "Neutral", "Common"),
    ("kings_blade", &["Sword"], "Neutral", "Rare"),
    ("lightblade", &["Sword"], "Holy", "Epic"),
    ("log", &["Mace"], "Neutral", "Common"),
    ("red_rose", &["Artifact", "Vampire"], "Vampire", "Epic"),
    ("redemption", &["Mace"], "Holy", "Legendary"),
    ("refined_bow", &["Bow"], "Elven", "Legendary"),
    ("silver_lance", &["Spear"], "Moon", "Common"),
    ("snowflakes", &["Spell"], "Frosty", "Epic"),
    ("staff_of_zeus", &["Magic"], "Flame", "Legendary"),
    ("stake", &["Dagger", "Vampire"], "Vampire", "Common"),
    ("trident", &["Spear"], "Dark", "Epic"),
    ("whetstone", &["Artifact"], "Neutral", "Rare"),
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
    ("frog_idol", &["Artifact", "Fairy"], "Fairy", "Legendary"),
    ("rainbow_rod", &["Magic", "Fairy"], "Fairy", "Legendary"),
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
        ..ItemSnapshot::default()
    }
    .with_stats(
        stats
            .iter()
            .copied()
            .filter(|(key, _)| !matches!(*key, "damage" | "crit")),
    )
}

fn board(items: Vec<ItemSnapshot>) -> BoardSnapshot {
    BoardSnapshot {
        hp: 10_000.0,
        max_hp: 10_000.0,
        slots: (0..6)
            .map(|index| SlotSnapshot {
                index,
                ..SlotSnapshot::default()
            })
            .collect(),
        items,
        ..BoardSnapshot::default()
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
    fight_from(items, enemies, perks, |_| ())
}

/// Like [`fight_with`], with a last change to the starting state.
fn fight_from(
    items: Vec<ItemSnapshot>,
    enemies: Vec<ItemSnapshot>,
    perks: &[&str],
    change: impl Fn(&mut InitialState),
) -> CombatEngine {
    let mut initial = fight_initial(items);
    initial.player.encounters = Observed::Observed(
        perks
            .iter()
            .map(|&perk| EncounterChoice::new(perk))
            .collect(),
    );
    initial.opponent = board(enemies);
    change(&mut initial);
    CombatEngine::from_initial(&initial, Some(&catalog()), SimConfig::default()).unwrap()
}

/// `items` at 1x speed against an empty board.
fn fight_initial(items: Vec<ItemSnapshot>) -> InitialState {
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
        player: board(items),
        opponent: board(vec![]),
        particle_carry: Observed::Unavailable,
    }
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
            e.side == oakentower_records::Side::Player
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
    // Crit that lasts for the fight moves too, and another Draconic Spear gets nothing.
    let transfer = |target: &str| {
        let mut engine = fight(vec![
            item("draconic_spear", 0, 0, 1.0, &[("crit", 60.0)]),
            item(target, 1, 0, 0.0, &[]),
        ]);
        let spear = engine.state.player.items.iter_mut();
        spear
            .filter(|it| it.slot_index == 0)
            .for_each(|it| it.crit_bonus = 40.0);
        let end = run(engine, 60);
        (at(&end, 0).effective_crit(), at(&end, 1).base_crit)
    };
    assert_eq!(transfer("bone_club"), (0.0, 100.0));
    assert_eq!(transfer("draconic_spear"), (100.0, 0.0));
}

#[test]
fn dragon_orb_raises_max_hp_and_can_crit() {
    for (star, crit, gain) in [(0, 0.0, 50.0), (0, 100.0, 100.0), (3, 100.0, 800.0)] {
        let orb = item("dragon_orb", 0, star, 1.0, &[("crit", crit)]);
        let cutlass = item("cutlass", 1, 0, 0.0, &[]);
        let end = run(fight(vec![orb, cutlass]), 60);
        // The current HP do not grow with the maximum.
        assert_eq!(end.state.player.max_hp, 10_000.0 + gain);
        assert_eq!(end.state.player.health.hp, 10_000.0);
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
    // Artifact and Fairy are two Types. Harp helps items with one more than that.
    assert_eq!(
        (at(&end, 0).damage_bonus, at(&end, 1).damage_bonus),
        (0.0, 0.0)
    );
    let end = run(
        fight(vec![
            item("harp", 0, 2, 1.0, &[]),
            item("turnbound_ring", 1, 0, 0.0, &[]),
            item("cutlass", 2, 0, 0.0, &[]),
            item("glacier", 3, 0, 0.0, &[]),
        ]),
        60,
    );
    // The Ring borrows Fairy and Frosty.
    let gains: Vec<f64> = (0..4).map(|slot| at(&end, slot).damage_bonus).collect();
    assert_eq!(gains, [0.0, 3.0, 0.0, 0.0]);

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
    for (star, bonus, base) in [(0, 7.0, 0.0), (1, 14.0, 0.0), (2, 0.0, 7.0), (3, 7.0, 14.0)] {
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
        // The damage travels in an orb.
        assert_eq!(end.state.opponent.health.hp, 10_000.0);
        assert_eq!(end.state.projectiles.len(), 1);
        assert_eq!(end.state.projectiles[0].damage, damage);
        assert_eq!(end.state.projectiles[0].crit_percent, 0.0);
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
    // (stacks, damage, stacks left) after one arrow of a star 3 Tempest, which asks for 4 events.
    // With few stacks the events stop early.
    for (stacks, damage, left) in [(4.0, 40.0, 2.0), (3.0, 40.0, 1.0), (10.0, 80.0, 6.0)] {
        let stats = [("ranged", 1.0), ("charges", 1.0)];
        let mut engine = fight(vec![
            item("tempest", 0, 3, 1.0, &stats),
            item("skybolt", 1, 0, 0.0, &[]),
        ]);
        engine.state.opponent.statuses.shock = stacks;
        engine = run(engine, 60);
        assert_eq!(
            engine.state.opponent.health.hp, 10_000.0,
            "{stacks} on cast"
        );
        let mut tick = 60;
        while !engine.state.projectiles.is_empty() {
            tick += 1;
            engine.step_tick(tick);
        }
        assert_eq!(engine.state.opponent.health.hp, 10_000.0 - damage);
        assert_eq!(engine.state.opponent.statuses.shock, left);
        assert!(at(&engine, 1).cast_queue.is_armed());
        // Only the branch with enough stacks starts the regular timer.
        let timer = engine.state.opponent.status_timers.shock_timer;
        assert_eq!(timer.is_some(), stacks > 4.0);
    }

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
    // A Crit doubles the hit, but not the separate bonus damage.
    for (slug, star, bonus) in [
        ("dragonbone", 2, 300.0),
        ("silver_lance", 2, 15.0),
        ("silver_lance", 3, 30.0),
        ("log", 3, 1000.0),
    ] {
        let source = item(slug, 0, star, 1.0, &[("damage", 15.0), ("crit", 100.0)]);
        assert_eq!(hp(fight(vec![source])), 10_000.0 - 30.0 - bonus, "{slug}");
    }
    // Extra Bleed hits of Trident follow the normal one.
    let mut engine = fight(vec![item("trident", 0, 3, 1.0, &[("damage", 10.0)])]);
    engine.state.opponent.statuses.bleed = 5.0;
    // 40 more Bleed at the start of combat.
    assert_eq!(hp(engine), 10_000.0 - 10.0 - 4.0 * 45.0);

    let mut engine = fight(vec![item("novice_blade", 0, 2, 1.0, &[])]);
    engine.state.opponent.health.shield = 100.0;
    assert_eq!(run(engine, 60).state.opponent.health.shield, 60.0);

    let lightning = item("lightning_to_go", 0, 3, 1.0, &[("shock", 16.0)]);
    let end = run(fight(vec![lightning]), 60);
    assert_eq!(end.state.opponent.statuses.shock, 64.0);
}

#[test]
fn executioner_kills_at_its_threshold() {
    // 15% of 9990 are 1498.5 and round to 1498, the even number.
    for (max_hp, hp, dead) in [
        (10_000.0, 1501.0, false),
        (10_000.0, 1500.0, true),
        (9_990.0, 1498.2, false),
        (9_990.0, 1498.0, true),
    ] {
        let mut engine = fight(vec![item("executioner", 0, 0, 0.0, &[])]);
        engine.state.opponent.max_hp = max_hp;
        engine.state.opponent.health.hp = hp;
        assert_eq!(run(engine, 30).state.winner.is_some(), dead, "{hp}");
    }
    // It works once per fight, so a tower that heals before the result check survives.
    let mut engine = fight(vec![item("executioner", 0, 0, 0.0, &[])]);
    engine.state.opponent.health.hp = 1000.0;
    engine.step_tick(1);
    assert_eq!(engine.state.opponent.health.hp, 0.0);
    engine.state.opponent.health.hp = 1000.0;
    assert_eq!(run(engine, 30).state.opponent.health.hp, 1000.0);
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
    // Two Maces of different packs pass. Only thematic Types have to be unique.
    assert_eq!(at(&trigem("cutlass"), 1).base_damage, 10.0);
    assert_eq!(at(&trigem("morning_star"), 1).base_damage, 10.0);
    let end = run(
        fight(vec![
            item("trigem", 0, 1, 1.0, &[]),
            item("coldshot", 1, 0, 0.0, &[]),
            item("ice_spear", 2, 0, 0.0, &[]),
        ]),
        60,
    );
    assert_eq!(at(&end, 1).base_damage, 0.0);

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
    for (star, cooldown, types) in [(0, 3.9, 3), (1, 3.9, 3), (2, 3.0, 3), (3, 3.0, 15)] {
        let end = run(
            fight(vec![
                item("fairytale", 0, 0, 4.0, &[]),
                item("fairy_orb", 2, star, 1.0, &[]),
            ]),
            60,
        );
        let tale = at(&end, 0);
        assert!((tale.base_cooldown - cooldown).abs() < 1e-9, "star {star}");
        // Its class, Fairy and the new thematic Types, 14 in all.
        assert_eq!(tale.type_count(), types, "star {star}");
    }
}

#[test]
fn turnbound_ring_borrows_thematic_types_but_no_classes() {
    let end = run(
        fight(vec![
            item("turnbound_ring", 0, 0, 0.0, &[]),
            item("cutlass", 1, 0, 0.0, &[]),
            item("coldshot", 2, 0, 0.0, &[]),
        ]),
        1,
    );
    let ring = at(&end, 0);
    assert!(ring.has_tag("Ring") && ring.in_pack("Frosty"));
    assert!(!ring.has_tag("Sword") && !ring.has_bow_tag);
    assert_eq!(ring.type_count(), 2);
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
    let catalog = TypedItemCatalog::load_default().unwrap();
    for (_, def) in catalog.iter() {
        for star in 0..=3 {
            assert_eq!(
                ability_support(def, star, |_| true) == AbilitySupport::NoAbility,
                def.abilities[star as usize].is_none(),
                "{} star {star}",
                def.id
            );
        }
    }
    for star in 0..4 {
        for (slug, ..) in ITEMS {
            let silent = catalog.get(slug).unwrap().abilities[star as usize].is_none();
            let outside = matches!((*slug, star), ("whetstone" | "kings_blade", _))
                || matches!((*slug, star), ("glass_knife", 0..=2));
            if !silent && !outside {
                let support = ability_support(catalog.get(slug).unwrap(), star, |_| false);
                assert_eq!(support, AbilitySupport::Modelled, "{slug} star {star}");
            }
        }
    }
}

#[test]
fn support_depends_on_the_input_an_ability_needs() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    for (slug, star, needed) in [
        ("midas_goblet", 0, NeededInput::Price),
        ("midas_goblet", 3, NeededInput::Price),
        ("moon_knife", 3, NeededInput::Level),
        ("wild_magic", 0, NeededInput::Pools),
        ("wild_magic", 3, NeededInput::Pools),
    ] {
        let with = ability_support(catalog.get(slug).unwrap(), star, |input| input == needed);
        assert_eq!(with, AbilitySupport::Modelled, "{slug} star {star}");
        let without = ability_support(catalog.get(slug).unwrap(), star, |input| input != needed);
        assert_eq!(without, AbilitySupport::Unmodelled, "{slug} star {star}");
    }
    let knife = ability_support(catalog.get("moon_knife").unwrap(), 2, |_| false);
    assert_eq!(knife, AbilitySupport::OutOfCombat);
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
fn glacier_counts_its_own_cast_after_the_hit() {
    // +10 damage and +16% Crit chance at star 3.
    let end = run(
        fight(vec![item("glacier", 0, 3, 1.0, &[("damage", 5.0)])]),
        60,
    );
    assert_eq!(end.state.opponent.health.hp, 10_000.0 - 5.0);
    let glacier = at(&end, 0);
    assert_eq!((glacier.base_damage, glacier.base_crit), (15.0, 16.0));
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
fn a_projectile_launched_by_an_item_only_drifts_on_that_tick() {
    // Both act before their projectile kind, which still does not move a second time or slow down.
    // Speeds are per 1/120 s, so a tick covers twice as much.
    for (slug, distance) in [("dread", 34.0), ("banana", 36.0), ("launcher", 0.2)] {
        let stats = [("damage", 1.0), ("ranged", 1.0)];
        let end = run(fight(vec![item(slug, 0, 0, 1.0, &stats)]), 60);
        let shot = &end.state.projectiles[0].active;
        let moved = (shot.position.x - 165.0).hypot(shot.position.y - 237.0);
        assert!((moved - distance).abs() < 1e-9, "{slug} moved {moved}");
        if let ProjectileMotion::Curve(curve) = &shot.motion {
            assert_eq!(curve.t(), 0.0, "{slug}");
        }
    }
}

#[test]
fn a_projectile_of_a_multicast_beat_moves_normally_on_that_tick() {
    let beat = |slug: &str| {
        let stats = [("damage", 1.0), ("ranged", 1.0), ("multicast", 2.0)];
        let mut engine = fight(vec![item(slug, 0, 0, 1.0, &stats)]);
        for tick in 1..=100 {
            engine.step_tick(tick);
            if let [_, second] = &engine.state.projectiles[..] {
                return second.active.clone();
            }
        }
        panic!("{slug} has no second cast");
    };
    // Dread's shot slows from 34 toward 6 by 6% per tick: 34 - 0.06 * 28.
    let shot = beat("dread");
    let moved = (shot.position.x - 165.0).hypot(shot.position.y - 237.0);
    assert!((moved - 32.32).abs() < 1e-9, "moved {moved}");
    // A curve takes its first step at launch speed, which is twice the value per 1/120 s.
    // Launcher's recorded extra shots land 26 ticks after their cast instead of 33.
    for (slug, progress) in [("launcher", 0.2), ("skybolt", 0.08)] {
        let ProjectileMotion::Curve(curve) = beat(slug).motion else {
            panic!("{slug} launches a curve");
        };
        assert!(
            (curve.t() - progress).abs() < 1e-9,
            "{slug} at {}",
            curve.t()
        );
    }
}

/// Four recorded fights have an extra shot of Moonveil that hits after 25 ticks. It starts slower
/// than the shot of the cast itself, which already hits after 24.
#[test]
fn an_extra_moon_shot_hits_after_25_ticks_at_the_earliest() {
    let stats = [("damage", 1.0), ("ranged", 1.0), ("multicast", 1.0)];
    let mut earliest = [u32::MAX; 2];
    for seed in 0..60 {
        let items = vec![item("moonveil", 0, 0, 5.0, &stats)];
        let mut engine = fight_from(items, vec![], &[], |start| {
            start.prng.saved_seed = Observed::Observed(seed);
        });
        engine.config.max_ticks = 400;
        let mut launched = std::collections::HashMap::new();
        for event in engine.run().events {
            match event.kind {
                EventKind::ProjectileSpawn { projectile_id, .. } => {
                    let shot = launched.len();
                    launched.insert(projectile_id.into_option(), (shot, event.tick));
                }
                EventKind::ProjectileImpact { projectile_id, .. } => {
                    let (shot, tick) = launched[&projectile_id.into_option()];
                    earliest[shot] = earliest[shot].min(event.tick - tick);
                }
                _ => {}
            }
        }
    }
    assert_eq!(earliest, [24, 25]);
}

#[test]
fn copies_of_a_reacting_item_never_trigger_each_other() {
    // One cast of the source queues one cast of each copy, and nothing after that.
    let sources = [
        ("ace_of_spades", "ace_of_spades", &[][..], 0),
        ("coldshot", "ice_spear", &[], 1),
        ("razorleaf", "venom_ring", &[], 0),
        ("healers_oath", "bone_club", &[("heal", 5.0)], 1),
        ("shardfang", "bone_club", &[("bleed", 1.0)], 1),
        ("fairytale", "toxins", &[], 1),
    ];
    for (slug, source, stats, expected) in sources {
        let copy_stats: &[(&str, f64)] = &[("heal", 5.0), ("bleed", 1.0)];
        let board = || {
            let star = if slug == "shardfang" { 2 } else { 0 };
            let mut once = stats.to_vec();
            once.push(("charges", 1.0));
            fight(vec![
                item(slug, 0, star, 0.0, copy_stats),
                item(slug, 1, star, 0.0, copy_stats),
                item(source, 2, 0, 1.0, &once),
            ])
        };
        let expected = if slug == "shardfang" { 3 } else { expected };
        for slot in [0, 1] {
            assert_eq!(casts(board(), slot, 400), expected, "{slug} slot {slot}");
        }
    }
    // Redemption grows from the heal of a copy, but only other heals trigger it.
    let board = || {
        fight(vec![
            item("redemption", 0, 3, 0.0, &[("heal", 1.0)]),
            item("redemption", 1, 3, 1.0, &[("heal", 1.0), ("charges", 1.0)]),
        ])
    };
    assert_eq!(casts(board(), 0, 200), 0);
    let end = run(board(), 60);
    assert_eq!((at(&end, 0).base_damage, at(&end, 0).base_heal), (4.0, 9.0));
}

#[test]
fn trigger_items_skip_their_own_copies() {
    // Holy Sigil faces left. A copy still gets the Heal at star 3.
    let board = || {
        fight(vec![
            item("holy_sigil", 0, 0, 0.0, &[]),
            item("holy_sigil", 1, 3, 2.0, &[]),
        ])
    };
    assert_eq!(casts(board(), 0, 200), 0);
    assert_eq!(at(&run(board(), 120), 0).base_heal, 50.0);
    for slug in ["amber", "lily_pad_charm"] {
        let (slot, target) = if slug == "amber" { (1, 0) } else { (2, 0) };
        let board = fight(vec![
            item(slug, target, 0, 0.0, &[]),
            item(slug, slot, 0, 2.0, &[]),
        ]);
        assert_eq!(casts(board, u64::from(target), 200), 0, "{slug}");
    }
}

#[test]
fn ranged_items_answer_the_crit_of_their_cast() {
    let stats = [
        ("damage", 10.0),
        ("crit", 100.0),
        ("ranged", 1.0),
        ("charges", 1.0),
    ];
    let board = || fight(vec![item("frostbound", 0, 0, 1.0, &stats)]);
    // The projectile already carries the 2 damage of its own Crit.
    let end = run(board(), 60);
    assert_eq!(at(&end, 0).base_damage, 12.0);
    assert_eq!(end.state.projectiles[0].damage, 12.0);
    // The Crit of the impact does not count again.
    let end = run(board(), 300);
    assert_eq!(end.state.opponent.health.hp, 10_000.0 - 24.0);
    assert_eq!(at(&end, 0).base_damage, 12.0);
}

#[test]
fn dragons_call_gives_as_much_damage_as_it_asks_for_casts() {
    for (crit, amount) in [(0.0, 4.0), (100.0, 8.0)] {
        let end = run(
            fight(vec![
                item("dragons_call", 0, 3, 1.0, &[("crit", crit)]),
                item("coldshot", 1, 0, 0.0, &[]),
                item("dragons_call", 2, 3, 0.0, &[]),
            ]),
            60,
        );
        assert_eq!(at(&end, 1).base_damage, amount);
        assert_eq!(at(&end, 2).base_damage, 0.0);
    }
}

#[test]
fn dusk_shield_gives_a_flat_bonus_only_at_the_start_of_combat() {
    // 20% of 10,000 max HP, plus 100 at the start.
    for (star, opening, cast) in [(0, 100.0, 5.0), (2, 2100.0, 5.0), (3, 2100.0, 2005.0)] {
        let board = || fight(vec![item("dusk_shield", 0, star, 1.0, &[("shield", 5.0)])]);
        assert_eq!(run(board(), 1).state.player.health.shield, opening);
        assert_eq!(run(board(), 60).state.player.health.shield, opening + cast);
    }
    // Warrior Shield answers the opening, the cast and its bonus one by one.
    let end = run(
        fight(vec![
            item("dusk_shield", 0, 3, 1.0, &[("shield", 5.0)]),
            item("warrior_shield", 1, 0, 0.0, &[]),
        ]),
        1,
    );
    assert_eq!(end.state.projectiles.len(), 1);
    let mut end = end;
    end.state.projectiles.clear();
    for tick in 2..=60 {
        end.step_tick(tick);
    }
    assert_eq!(end.state.projectiles.len(), 2);
}

#[test]
fn lifesteal_extras_follow_frozen_jaw_and_the_last_red_rose() {
    let stake = item("stake", 0, 2, 1.0, &[("damage", 10.0), ("lifesteal", 1.0)]);
    let hp = |others: Vec<ItemSnapshot>| {
        let mut items = vec![stake.clone()];
        items.extend(others);
        let mut engine = fight(items);
        engine.state.player.health.hp = 5000.0;
        let end = run(engine, 60);
        (end.state.player.health.hp, end.state.player.max_hp)
    };
    // The hit heals 5. The second Lifesteal counts twice the damage, or 2.5 times with Frozen Jaw.
    assert_eq!(hp(vec![]), (5015.0, 10_000.0));
    let jaw = item("frozen_jaw", 1, 0, 0.0, &[]);
    assert_eq!(hp(vec![jaw]), (5018.0, 10_000.0));
    // Only the last Rose counts, with 20% of heals of 5 and 10. A higher maximum does not heal.
    let roses = [(1, 3), (2, 0)].map(|(slot, star)| item("red_rose", slot, star, 0.0, &[]));
    assert_eq!(hp(roses.to_vec()), (5015.0, 10_003.0));
}

#[test]
fn repeated_debuffs_are_separate_applications() {
    let counted = |source: ItemSnapshot| {
        let end = run(fight(vec![item("voidspike", 5, 0, 0.0, &[]), source]), 60);
        let pools = end.state.opponent.statuses;
        (
            at(&end, 5).damage_bonus / 2.0,
            pools.poison + pools.bleed + pools.shock,
        )
    };
    // (applications, stacks)
    let lightning = item("lightning_to_go", 0, 3, 1.0, &[("shock", 16.0)]);
    assert_eq!(counted(lightning), (4.0, 64.0));
    // Venom Ring gains 20 Poison before its second application.
    let ring = item("venom_ring", 0, 3, 1.0, &[("poison", 100.0)]);
    assert_eq!(counted(ring), (2.0, 220.0));
    // Snowflakes applies Bleed when it fires and again on impact.
    let flakes = item("snowflakes", 0, 3, 1.0, &[("bleed", 8.0), ("ranged", 1.0)]);
    assert_eq!(counted(flakes), (1.0, 8.0));
}

#[test]
fn arcane_items_draw_from_their_own_debuffs() {
    for seed in 0..20 {
        for (slug, star, lowest, highest, shock) in [
            ("arcane_cleaver", 2, 2.0, 2.0, false),
            ("arcane_cleaver", 3, 4.0, 4.0, true),
            ("arcane_mace", 2, 0.0, 1.0, false),
            ("arcane_mace", 3, 2.0, 2.0, true),
        ] {
            let mut engine = fight(vec![item(slug, 0, star, 1.0, &[])]);
            engine.state.rng = oakentower_rng::Well512::seeded(seed).into();
            let end = run(engine, 60);
            let it = at(&end, 0);
            let sum = it.base_bleed + it.base_burn + it.base_poison + it.base_shock;
            assert!((lowest..=highest).contains(&sum), "{slug} {star}: {sum}");
            assert!(shock || it.base_shock == 0.0, "{slug} {star}");
        }
    }
}

#[test]
fn refined_bow_does_not_count_other_refined_bows() {
    let end = run(
        fight(vec![
            item("refined_bow", 0, 1, 0.0, &[]),
            item("refined_bow", 1, 0, 0.0, &[]),
            item("razorleaf", 2, 0, 0.0, &[]),
            item("venom_ring", 3, 0, 0.0, &[]),
        ]),
        1,
    );
    let casts = |slot| at(&end, slot).multicast_bonus;
    assert_eq!((casts(0), casts(1)), (4, 2));
}

#[test]
fn spyglass_gives_opponents_twice_the_damage_at_star_three() {
    let end = run(
        fight_against(
            vec![],
            vec![
                item("spyglass", 0, 3, 1.0, &[]),
                item("bone_club", 1, 0, 0.0, &[]),
            ],
        ),
        60,
    );
    let club = end
        .state
        .opponent
        .items
        .iter()
        .find(|it| it.slot_index == 1);
    let club = club.unwrap();
    assert_eq!((club.base_damage, club.base_crit), (20.0, 40.0));
}

#[test]
fn glass_knife_passes_only_for_the_player_and_spends_whetstone_stacks() {
    let board = || {
        vec![
            item("glass_knife", 0, 3, 2.0, &[]),
            item("whetstone", 1, 0, 1.5, &[("charges", 1.0)]),
            item("kings_blade", 2, 3, 0.0, &[("crit", 5.0)]),
        ]
    };
    // One stone pays for the first pass only. Half of 5% Crit chance rounds to 2.
    let end = run(fight(board()), 240);
    assert_eq!(at(&end, 2).base_damage, 5.0 + 2.0 + 2.0);
    let end = run(fight_against(vec![], board()), 240);
    assert!(
        end.state
            .opponent
            .items
            .iter()
            .all(|it| it.base_damage == 0.0)
    );
}

#[test]
fn a_heal_does_not_fill_new_max_hp_from_lightblade() {
    let mut engine = fight(vec![item("lightblade", 0, 2, 1.0, &[("heal", 30.0)])]);
    engine.state.player.health.hp = 5000.0;
    let end = run(engine, 60);
    assert_eq!(end.state.player.health.hp, 5030.0);
    assert_eq!(end.state.player.max_hp, 10_200.0);
}

#[test]
fn a_burn_tick_does_not_count_the_beat_of_the_same_tick() {
    // Casts at 60, 66, 72, 78, 84 and 90 add 2 Burn each. The first Burn tick is at 90.
    let stats = [("burn", 2.0), ("multicast", 5.0)];
    let mut engine = fight(vec![item("bone_club", 0, 0, 1.0, &stats)]);
    engine.config.max_ticks = 90;
    let events = engine.run().events.into_iter();
    let amounts: Vec<_> = events
        .filter_map(|e| match e.kind {
            EventKind::StatusTick { amount, .. } => Some((e.tick, amount)),
            _ => None,
        })
        .collect();
    assert_eq!(amounts, [(90, Observed::Observed(10.0))]);
}

#[test]
fn shock_and_beats_share_the_turn_order() {
    // Bone Club acts before the opponent's tower, Protector after it.
    for (slug, beat_first) in [("bone_club", true), ("protector", false)] {
        // The cast at 114 starts Shock, which ticks at 174 together with the tenth beat.
        let stats = [("damage", 1.0), ("shock", 1.0), ("multicast", 12.0)];
        let mut engine = fight(vec![item(slug, 0, 0, 1.9, &stats)]);
        engine.config.max_ticks = 174;
        let events = engine.run().events.into_iter();
        let order: Vec<bool> = events
            .filter(|e| e.tick == 174)
            .filter_map(|e| match e.kind {
                EventKind::DirectDamage { .. } => Some(true),
                EventKind::StatusTick { .. } => Some(false),
                _ => None,
            })
            .collect();
        assert_eq!(order, [beat_first, !beat_first], "{slug}");
    }
}

#[test]
fn burn_and_poison_tick_on_the_opponent_first() {
    for (status, tick) in [("burn", 90), ("poison", 120)] {
        let club = || vec![item("bone_club", 0, 0, 1.0, &[(status, 5.0)])];
        let mut engine = fight_against(club(), club());
        engine.config.max_ticks = tick;
        let events = engine.run().events.into_iter();
        let sides: Vec<Side> = events
            .filter_map(|e| match e.kind {
                EventKind::StatusTick { target_side, .. } => Some(target_side),
                _ => None,
            })
            .collect();
        assert_eq!(sides, [Side::Opponent, Side::Player], "{status}");
    }
}

#[test]
fn a_critical_opening_of_kingslayer_uses_its_own_frozen_jaw_multipliers() {
    for (jaw, gain) in [
        (None, 8.0),
        (Some(0), 12.0),
        (Some(2), 20.0),
        (Some(3), 24.0),
    ] {
        let mut items = vec![item("kingslayer", 0, 3, 0.0, &[("crit", 100.0)])];
        items.extend(jaw.map(|star| item("frozen_jaw", 1, star, 0.0, &[])));
        // 4 damage for the one Dragon item.
        assert_eq!(at(&run(fight(items), 1), 0).base_damage, gain);
    }
}

#[test]
fn sanguine_blade_extra_lifesteals_include_bleed_and_stake_is_unchanged() {
    // Recorded 0-star Sanguine Blade (15 damage, x2 crit) with Bleed on the target:
    // (bleed, damage dealt, total owner heal across the hit and its extra Lifesteal).
    for (bleed, damage, heal) in [
        (2.0, 32.0, 32.0),
        (4.0, 34.0, 34.0),
        (6.0, 36.0, 36.0),
        (8.0, 38.0, 38.0),
        (20.0, 50.0, 50.0),
    ] {
        let stats = [("damage", 15.0), ("crit", 100.0), ("lifesteal", 1.0)];
        let mut engine = fight(vec![item("sanguine_blade", 0, 0, 1.0, &stats)]);
        engine.state.player.health.hp = 5000.0;
        engine.state.opponent.statuses.bleed = bleed;
        let end = run(engine, 60);
        assert_eq!(end.state.opponent.health.hp, 10_000.0 - damage);
        assert_eq!(end.state.player.health.hp, 5000.0 + heal);
    }

    // Higher star counts, Frozen Jaw, and Bleed applied by the blade itself all carry into the
    // extra Lifesteals: 15 * 2.5 = 38 (ties to even), + 4 Bleed = 42 -> 21 per Lifesteal, x6.
    let jaw = item("frozen_jaw", 1, 0, 0.0, &[]);
    let stats = [
        ("damage", 15.0),
        ("crit", 100.0),
        ("bleed", 4.0),
        ("lifesteal", 1.0),
    ];
    let mut engine = fight(vec![item("sanguine_blade", 0, 3, 1.0, &stats), jaw]);
    engine.state.player.health.hp = 5000.0;
    assert_eq!(run(engine, 60).state.player.health.hp, 5000.0 + 6.0 * 21.0);

    // Stake keeps its existing rule: the hit heals half of (20 + 100) = 60, while the extra
    // Lifesteal uses 20 without Bleed = 10.
    let stake_stats = [("damage", 10.0), ("crit", 100.0), ("lifesteal", 1.0)];
    let mut engine = fight(vec![item("stake", 0, 2, 1.0, &stake_stats)]);
    engine.state.player.health.hp = 5000.0;
    engine.state.opponent.statuses.bleed = 100.0;
    assert_eq!(run(engine, 60).state.player.health.hp, 5000.0 + 60.0 + 10.0);
}

#[test]
fn poison_dagger_gains_poison_after_its_cast_and_applies_debuffs_twice() {
    let stats = [("poison", 24.0), ("bleed", 1.0)];
    let end = run(
        fight(vec![
            item("poison_dagger", 0, 3, 1.0, &stats),
            item("voidspike", 5, 0, 0.0, &[]),
        ]),
        60,
    );
    let pools = end.state.opponent.statuses;
    assert_eq!((pools.poison, pools.bleed), (24.0 + 27.0, 2.0));
    assert_eq!(at(&end, 0).base_poison, 27.0);
    // Voidspike gains 2 damage for each of the four applications.
    assert_eq!(at(&end, 5).damage_bonus, 8.0);
}

#[test]
fn perk_crits_use_the_multiplier_of_frozen_jaw() {
    let jaw = || item("frozen_jaw", 1, 0, 0.0, &[]);
    // 2.5 times 11 Shield and 13 Heal are 27.5 and 32.5. Halves round to the even number.
    for ranged in [0.0, 1.0] {
        let stats = [("crit", 100.0), ("shield", 11.0), ("heal", 13.0)];
        let mut stats = stats.to_vec();
        stats.extend([("ranged", ranged), ("charges", 1.0)]);
        let items = vec![item("bone_club", 0, 0, 1.0, &stats), jaw()];
        let mut engine = fight_with(items, vec![], &["perk4", "perk6"]);
        engine.state.player.health.hp = 5000.0;
        let health = run(engine, 200).state.player.health;
        assert_eq!((health.shield, health.hp), (28.0, 5032.0), "{ranged}");
    }
}

#[test]
fn the_shield_of_a_projectile_follows_the_crit_of_its_cast() {
    for seed in 0..40 {
        let stats = [
            ("damage", 1.0),
            ("crit", 50.0),
            ("shield", 10.0),
            ("ranged", 1.0),
            ("charges", 1.0),
        ];
        let items = vec![item("bone_club", 0, 0, 1.0, &stats)];
        let mut engine = fight_with(items, vec![], &["perk6"]);
        engine.state.rng = oakentower_rng::Well512::seeded(seed).into();
        engine.config.max_ticks = 200;
        let mut shield = 0.0;
        for event in engine.run().events {
            match event.kind {
                EventKind::ProjectileSpawn { is_crit, .. } => {
                    let crit = is_crit == Observed::Observed(true);
                    shield = if crit { 20.0 } else { 10.0 };
                }
                EventKind::ShieldGain { amount, .. } => {
                    assert_eq!(amount, Observed::Observed(shield), "seed {seed}");
                }
                _ => {}
            }
        }
        assert!(shield > 0.0);
    }
}

#[test]
fn goobert_reacts_on_its_own_turn() {
    // Goobert faces left. Bone Club acts before it on tick 60, Protector after it, so Goobert
    // only notices that cast on tick 61. Its own cast follows 6 ticks later.
    for (slug, tick) in [("bone_club", 66), ("protector", 67)] {
        let board = || {
            fight(vec![
                item(slug, 0, 0, 1.0, &[("charges", 1.0)]),
                item("goobert", 1, 0, 0.0, &[]),
            ])
        };
        assert_eq!(casts(board(), 1, tick - 1), 0, "{slug}");
        assert_eq!(casts(board(), 1, tick), 1, "{slug}");
    }
}

#[test]
fn lily_pad_charm_ignores_its_copies() {
    let end = run(
        fight(vec![
            item("lily_pad_charm", 0, 0, 0.0, &[]),
            item("lily_pad_charm", 2, 3, 1.0, &[]),
        ]),
        60,
    );
    assert_eq!(at(&end, 0).base_heal, 0.0);
}

#[test]
fn projectile_hits_leave_the_shock_timer_alone() {
    // An arrow lands more often than Shock triggers, which is once per 60 frames at 1x speed.
    let arrows = |slot| {
        item(
            "coldshot",
            slot,
            0,
            1.0,
            &[("ranged", 1.0), ("damage", 1.0)],
        )
    };
    let mut engine = fight(vec![
        item(
            "lightning_to_go",
            0,
            0,
            1.0,
            &[("shock", 9.0), ("charges", 1.0)],
        ),
        arrows(1),
        arrows(3),
    ]);
    engine.config.max_ticks = 60 * 6;
    let events = engine.run().events;
    let ticks = |filter: &dyn Fn(&EventKind) -> bool| -> Vec<u32> {
        let events = events.iter().filter(|e| filter(&e.kind));
        events.map(|e| e.tick).collect()
    };
    let hits = ticks(&|kind| matches!(kind, EventKind::ProjectileImpact { .. }));
    assert!(hits.len() >= 8, "{hits:?}");
    let shocks =
        ticks(&|kind| matches!(kind, EventKind::StatusTick { status, .. } if status == "shock"));
    assert_eq!(shocks.len(), 5, "{shocks:?}");
    assert!(shocks.windows(2).all(|w| w[1] - w[0] == 60), "{shocks:?}");
}

#[test]
fn a_vitality_slot_raises_max_hp_by_the_first_four_heals_of_its_item() {
    let max_hp = |stats: &[(&str, f64)], ticks| {
        let items = vec![
            item("paladins_hammer", 0, 0, 1.0, stats),
            // On a normal slot, so its heals do not count.
            item("bone_club", 1, 0, 1.0, &[("heal", 100.0)]),
        ];
        let engine = fight_from(items, vec![], &[], |initial| {
            initial.player.slots[0].slot_kind = Observed::Observed("vitality".to_owned());
        });
        run(engine, ticks).state.player.max_hp
    };
    let heal = [("heal", 10.0)];
    assert_eq!(max_hp(&heal, 59), 10_000.0);
    assert_eq!(max_hp(&heal, 60), 10_010.0);
    assert_eq!(max_hp(&heal, 360), 10_040.0);
    // The Heal and the Lifesteal of 5 of one cast use a charge each.
    let both = [("heal", 10.0), ("damage", 10.0), ("lifesteal", 1.0)];
    assert_eq!(max_hp(&both, 60), 10_015.0);
    assert_eq!(max_hp(&both, 360), 10_030.0);
}

#[test]
fn shock_damage_is_a_stat_of_the_side_that_applies_the_stacks() {
    let spell = || vec![item("lightning_to_go", 0, 0, 1.0, &[("shock", 1.0)])];
    let lost = |perks: &[&str], change: fn(&mut InitialState)| {
        // The stack from tick 60 triggers once by tick 130.
        let end = run(fight_from(spell(), spell(), perks, change), 130);
        let hp = |hp: f64| 10_000.0 - hp;
        (
            hp(end.state.opponent.health.hp),
            hp(end.state.player.health.hp),
        )
    };
    assert_eq!(lost(&[], |_| ()), (20.0, 20.0));
    assert_eq!(
        lost(&[], |initial| {
            initial.player.shock_damage = Observed::Observed(33.0);
        }),
        (33.0, 20.0)
    );
    // The Electric perk adds 5 from day 3, unless the total is known.
    let electric = ["perk12"];
    assert_eq!(lost(&electric, |_| ()), (20.0, 20.0));
    let day_3 = |initial: &mut InitialState| initial.day = Observed::Observed(3);
    assert_eq!(lost(&electric, day_3), (25.0, 20.0));
    assert_eq!(
        lost(&electric, |initial| {
            initial.day = Observed::Observed(3);
            initial.player.shock_damage = Observed::Observed(40.0);
        }),
        (40.0, 20.0)
    );
}

#[test]
fn the_result_check_fixes_the_final_hp() {
    // The heal of the killing cast exceeds the maximum and stays, although the tower would clamp it
    // later on the same tick.
    let stats = [("damage", 10_000.0), ("heal", 30.0)];
    let outcome = fight(vec![item("bone_club", 0, 0, 1.0, &stats)])
        .run()
        .outcome;
    assert_eq!(outcome.final_tick, Observed::Observed(60));
    assert_eq!(outcome.player_hp, Observed::Observed(10_030.0));
}

#[test]
fn projectiles_after_the_result_check_only_change_shield() {
    // The arrow of Coldshot has its turn before the result check, the orb of Frostbound after it.
    for (slug, player_hp) in [("coldshot", 9_970.0), ("frostbound", 10_000.0)] {
        let stats = [
            ("ranged", 1.0),
            ("charges", 1.0),
            ("damage", 50.0),
            ("shield", 7.0),
        ];
        let start = || {
            let mut engine = fight_against(vec![], vec![item(slug, 0, 0, 1.0, &stats)]);
            engine.state.player.health.shield = 20.0;
            engine
        };
        let mut engine = start();
        let hit = (1..600)
            .find(|&tick| {
                engine.step_tick(tick);
                engine.state.opponent.health.shield > 0.0
            })
            .unwrap();

        let mut engine = run(start(), hit - 1);
        engine.state.opponent.health.hp = 0.0;
        assert!(engine.step_tick(hit), "{slug}");
        let (player, opponent) = (&engine.state.player, &engine.state.opponent);
        assert_eq!(player.health.hp, player_hp, "{slug}");
        assert_eq!(player.health.shield, 0.0, "{slug}");
        assert_eq!((opponent.health.hp, opponent.health.shield), (0.0, 7.0));
        assert!(engine.state.projectiles.is_empty());
    }
}

#[test]
fn projectiles_in_the_air_hit_when_the_fight_ends() {
    // The arrow leaves on tick 60 and needs more than ten ticks to arrive.
    let stats = [("ranged", 1.0), ("damage", 50.0), ("shield", 7.0)];
    let mut engine = fight_against(vec![], vec![item("coldshot", 0, 0, 1.0, &stats)]);
    engine.state.player.health.shield = 60.0;
    let mut engine = run(engine, 62);
    assert_eq!(engine.state.projectiles.len(), 1);
    engine.state.opponent.health.hp = 0.0;
    assert!(engine.step_tick(63));
    let (player, opponent) = (&engine.state.player, &engine.state.opponent);
    assert_eq!((player.health.hp, player.health.shield), (10_000.0, 10.0));
    assert_eq!((opponent.health.hp, opponent.health.shield), (0.0, 7.0));
}

#[test]
fn the_orb_of_warrior_shield_covers_30_px_per_tick_and_adds_bleed() {
    let mut engine = fight(vec![
        item("warrior_shield", 0, 0, 0.0, &[]),
        item("bone_club", 1, 0, 1.0, &[("shield", 1.0), ("charges", 1.0)]),
    ]);
    engine.state.opponent.statuses.bleed = 4.0;
    let mut engine = run(engine, 60);
    let orb = &engine.state.projectiles[0].active;
    let moved = (orb.position.x - 165.0).hypot(orb.position.y - 237.0);
    assert!((moved - 30.0).abs() < 1e-9, "moved {moved}");
    for tick in 61..=120 {
        engine.step_tick(tick);
    }
    assert_eq!(engine.state.opponent.health.hp, 10_000.0 - 54.0);
}

#[test]
fn frog_idol_gives_type_specific_buffs() {
    let idol = |star| {
        run(
            fight(vec![
                item("frog_idol", 0, star, 1.0, &[("charges", 1.0)]),
                item("fairytale", 1, 0, 0.0, &[]),
                item("dragons_call", 2, 0, 0.0, &[]),
                item("stake", 3, 0, 0.0, &[]),
                item("silver_lance", 4, 0, 0.0, &[]),
                item("arcane_mace", 5, 0, 0.0, &[]),
            ]),
            180,
        )
    };
    for (star, times) in [(0, 1.0), (1, 2.0), (2, 3.0)] {
        let end = idol(star);
        // The idol is a Fairy item itself.
        assert_eq!(at(&end, 0).base_heal, 2.0 * times);
        assert_eq!(at(&end, 1).base_heal, 2.0 * times);
        assert_eq!(at(&end, 2).base_damage, 0.0);
    }
    let end = idol(3);
    assert_eq!(at(&end, 1).base_heal, 10.0);
    let dragon = at(&end, 2);
    assert_eq!((dragon.base_crit, dragon.base_damage), (25.0, 15.0));
    let vampire = at(&end, 3);
    assert_eq!((vampire.base_damage, vampire.lifesteal), (5.0, 1.0));
    let moon = at(&end, 4);
    assert_eq!((moon.multicast_bonus, moon.base_multicast), (5, 0));
    let mace = at(&end, 5);
    let debuffs = mace.base_poison + mace.base_burn + mace.base_bleed + mace.base_shock;
    assert_eq!(debuffs, 5.0);
}

#[test]
fn rainbow_rod_gains_its_types_before_the_buffs() {
    // Fairy gives 2 Heal per round. Both new Types add at least one more stat.
    for (star, rounds) in [(0, 0.0), (1, 1.0), (2, 2.0)] {
        let end = run(fight(vec![item("rainbow_rod", 0, star, 0.0, &[])]), 1);
        let rod = at(&end, 0);
        assert_eq!(rod.type_count(), 4);
        let heal = if rod.in_pack("Holy") { 7.0 } else { 2.0 };
        assert_eq!(rod.base_heal, heal * rounds, "star {star}");
        let others = rod.base_damage
            + rod.base_crit
            + rod.base_poison
            + rod.base_burn
            + rod.base_bleed
            + rod.base_shock
            + f64::from(rod.multicast_bonus);
        assert_eq!(others > 0.0, star > 0, "star {star}");
    }
}

#[test]
fn lower_stars_of_poison_dagger_gain_one_poison() {
    for (star, bonus, base) in [(0, 0.0, 3.0), (1, 1.0, 3.0), (2, 0.0, 4.0)] {
        let dagger = item("poison_dagger", 0, star, 1.0, &[("poison", 3.0)]);
        let end = run(fight(vec![dagger]), 60);
        let dagger = at(&end, 0);
        assert_eq!((dagger.poison_bonus, dagger.base_poison), (bonus, base));
        // The first cast still applies the old amount.
        assert_eq!(end.state.opponent.statuses.poison, 3.0);
    }
}

#[test]
fn every_cast_of_poison_dagger_applies_the_poison_from_before_it() {
    // (star, Poison on the enemy after the casts at 1 s, 2 s and 3 s)
    // Star 3 applies its Poison a second time after the gain of 3.
    for (star, pools) in [
        (0, [3.0, 6.0, 9.0]),
        (1, [3.0, 7.0, 12.0]),
        (2, [3.0, 7.0, 12.0]),
        (3, [9.0, 24.0, 45.0]),
    ] {
        let dagger = item("poison_dagger", 0, star, 1.0, &[("poison", 3.0)]);
        let mut engine = fight(vec![dagger]);
        for tick in 1..=180 {
            engine.step_tick(tick);
            if tick % 60 == 0 {
                let poison = engine.state.opponent.statuses.poison;
                assert_eq!(poison, pools[tick as usize / 60 - 1], "star {star}, {tick}");
            }
        }
    }
}

#[test]
fn dream_catcher_rounds_half_steps_to_the_even_number() {
    // 5% of 5 s and 7 s are 0.25 s and 0.35 s.
    for (cooldown, left) in [(5.0, 4.8), (7.0, 6.6)] {
        let end = run(
            fight(vec![
                item("bone_club", 0, 0, cooldown, &[]),
                item("dream_catcher", 2, 0, 1.0, &[("charges", 1.0)]),
            ]),
            60,
        );
        let base = at(&end, 0).base_cooldown;
        assert!((base - left).abs() < 1e-9, "{cooldown}: {base}");
    }
}

#[test]
fn whetstone_starts_with_the_stacks_it_kept() {
    let board = |stacks| {
        fight(vec![
            item("glass_knife", 0, 3, 1.0, &[]),
            item("whetstone", 1, 0, 0.0, &[("stacks", stacks)]),
        ])
    };
    for (stacks, damage) in [(0.0, 0.0), (2.0, 10.0)] {
        let end = run(board(stacks), 180);
        assert_eq!(at(&end, 1).base_damage, damage);
    }
}

#[test]
fn slots_count_from_0_at_the_top_left_to_5_at_the_bottom_right_on_both_sides() {
    let items = || (0..6).map(|slot| item("dread", slot, 0, 1.0, &[]));
    let engine = fight_against(items().collect(), items().collect());
    let positions = |tower: &oakentower_combat::state::TowerCombatState| {
        let items = tower.items.iter();
        items
            .map(|it| (it.position.x, it.position.y))
            .collect::<Vec<_>>()
    };
    let rows = |left: f64, right: f64| {
        let rows = [237.0, 377.0, 517.0];
        rows.into_iter()
            .flat_map(|y| [(left, y), (right, y)])
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(&engine.state.player), rows(165.0, 305.0));
    assert_eq!(positions(&engine.state.opponent), rows(1060.0, 1200.0));
}

#[test]
fn a_board_with_another_slot_numbering_is_rejected() {
    let build = |change: fn(&mut InitialState)| {
        let mut initial = InitialState {
            room_speed: 60,
            speedup: 1,
            day: Observed::Unavailable,
            encounter_kind: Observed::Unavailable,
            packs: Observed::Unavailable,
            frame_times: Vec::new(),
            prng: PrngSnapshot::default(),
            player: board(vec![item("dread", 5, 0, 1.0, &[])]),
            opponent: board(vec![item("dread", 1, 0, 1.0, &[])]),
            particle_carry: Observed::Unavailable,
        };
        change(&mut initial);
        CombatEngine::from_initial(&initial, None, SimConfig::default()).map(|engine| {
            let items = [
                &engine.state.player.items[0],
                &engine.state.opponent.items[0],
            ];
            items.map(|it| it.slot_index)
        })
    };
    // No slot 0 is mentioned, and the indices still mean what they say.
    let clear = |initial: &mut InitialState| {
        initial.player.slots.clear();
        initial.opponent.slots.clear();
    };
    assert_eq!(build(clear), Ok([5, 1]));
    let seventh = |initial: &mut InitialState| initial.opponent.items[0].slot_index = 7;
    assert_eq!(build(seventh), Err(SetupError::InvalidSlot(7)));
    let sixth = |initial: &mut InitialState| initial.player.slots[0].index = 6;
    assert_eq!(build(sixth), Err(SetupError::InvalidSlot(6)));
    let too_many = |initial: &mut InitialState| {
        initial.player.items = (0..7).map(|i| item("dread", i % 6, 0, 1.0, &[])).collect();
    };
    assert_eq!(build(too_many), Err(SetupError::TooManyItems(7)));
}

#[test]
fn the_oldest_copy_of_an_item_acts_first() {
    let order = |ids: [u64; 3]| {
        let mut items = vec![
            item("dread", 5, 0, 1.0, &[]),
            item("unlisted", 1, 0, 1.0, &[]),
            item("dread", 3, 0, 1.0, &[]),
        ];
        for (item, id) in items.iter_mut().zip(ids) {
            item.instance_id = id;
        }
        let engine = fight(items);
        let items = engine.state.player.items.iter();
        items.map(|it| it.slot_index).collect::<Vec<_>>()
    };
    // Dread has a place in the turn order, the unlisted item acts last.
    assert_eq!(order([40, 7, 12]), [3, 5, 1]);
    assert_eq!(order([12, 7, 40]), [5, 3, 1]);
    // Without usable IDs the list order decides.
    assert_eq!(order([12, 7, 12]), [5, 3, 1]);
    assert_eq!(order([40, 7, 0]), [5, 3, 1]);
}

#[test]
fn the_age_of_copies_does_not_move_other_items() {
    // Both slugs are missing in the turn order, so their places come from the list.
    let mut items = vec![
        item("unlisted_a", 0, 0, 1.0, &[]),
        item("unlisted_b", 1, 0, 1.0, &[]),
        item("unlisted_a", 2, 0, 1.0, &[]),
    ];
    for (item, id) in items.iter_mut().zip([9, 5, 1]) {
        item.instance_id = id;
    }
    let engine = fight(items);
    let slots: Vec<u16> = engine
        .state
        .player
        .items
        .iter()
        .map(|it| it.slot_index)
        .collect();
    assert_eq!(slots, [2, 1, 0]);
}

#[test]
fn an_item_without_charges_holds_a_full_cooldown_until_a_refill() {
    // Recorded: a refill at tick 240 leads to a cast at tick 360, not at the next multiple of the
    // cooldown.
    let casts_at = |tick| {
        let mut engine = fight(vec![item("bone_club", 0, 0, 2.0, &[("charges", 1.0)])]);
        let mut held = vec![];
        for now in 1..=tick {
            if now == 240 {
                engine.state.player.items[0].charges_left = Some(1.0);
            }
            engine.step_tick(now);
            if (120..240).contains(&now) {
                held.push(at(&engine, 0).cooldown_timer);
            }
        }
        assert!(held.iter().all(|&timer| timer == Some(120.0)));
        at(&engine, 0).casts
    };
    assert_eq!((casts_at(239), casts_at(357), casts_at(361)), (1, 1, 2));
}

#[test]
fn the_orb_of_warrior_shield_hits_after_the_recorded_21_ticks() {
    // The recorded orb of the enemy's slot 0 flew for 21 ticks. Its random height moves that by up
    // to two ticks.
    let mut flights = std::collections::BTreeSet::new();
    for seed in 0..60 {
        let mut engine = fight_against(
            vec![],
            vec![
                item("warrior_shield", 0, 0, 0.0, &[]),
                item("bone_club", 1, 0, 1.0, &[("shield", 1.0), ("charges", 1.0)]),
            ],
        );
        engine.state.rng = oakentower_rng::Well512::seeded(seed).into();
        for tick in 1..=100 {
            engine.step_tick(tick);
            if tick > 60 && engine.state.projectiles.is_empty() {
                flights.insert(tick - 60);
                break;
            }
        }
    }
    assert!(flights.contains(&21));
    assert!(flights.iter().all(|flight| (20..=23).contains(flight)));
}

#[test]
fn a_cooldown_that_restarts_with_dream_catcher_can_be_shorter_than_the_minimum() {
    // Both act at tick 60. The cleaver keeps 1 s, but its next cast comes after 0.9 s.
    let engine = fight(vec![
        item("rusty_cleaver", 0, 0, 1.0, &[]),
        item("dream_catcher", 2, 1, 1.0, &[("charges", 1.0)]),
    ]);
    let end = run(engine, 60);
    assert_eq!(at(&end, 0).cooldown_timer, Some(54.0));
    assert_eq!(at(&end, 0).base_cooldown, 1.0);
}

/// Amounts of all Lifesteal heals until `ticks`, with Lifesteal from the real catalog.
fn lifesteal_heals(items: &[ItemSnapshot], ticks: u32) -> Vec<f64> {
    let initial = fight_initial(items.to_vec());
    let catalog = TypedItemCatalog::load_default().unwrap();
    let mut engine =
        CombatEngine::from_initial(&initial, Some(&catalog), SimConfig::default()).unwrap();
    engine.config.max_ticks = ticks;
    let events = engine.run().events.into_iter();
    events
        .filter_map(|event| match event.kind {
            EventKind::Heal { amount, .. } => amount.into_option(),
            _ => None,
        })
        .collect()
}

#[test]
fn an_observed_lifesteal_wins_over_the_catalog() {
    let blade = |stats: &[(&str, f64)]| {
        let mut all = vec![("damage", 100.0), ("crit", 100.0)];
        all.extend(stats);
        lifesteal_heals(&[item("sanguine_blade", 1, 3, 1.0, &all)], 61).len()
    };
    // The five extra ones do not need Lifesteal on the item, the normal hit does.
    assert_eq!(blade(&[("lifesteal", 0.0)]), 5);
    assert_eq!(blade(&[("lifesteal", 1.0)]), 6);
    assert_eq!(blade(&[]), 6);

    let amulet = |stats: &[(&str, f64)]| {
        let mut all = vec![("damage", 100.0)];
        all.extend(stats);
        lifesteal_heals(&[item("crimson_amulet", 1, 0, 1.0, &all)], 110).len()
    };
    assert_eq!(amulet(&[("lifesteal", 0.0)]), 0);
    assert_eq!(amulet(&[("lifesteal", 1.0)]), 1);
    assert_eq!(amulet(&[]), 1);
}

#[test]
fn endless_casts_start_on_tick_2() {
    // Star 3 hammers never stop, at 1x after every 6 ticks and at 2x after every 3.
    for (speedup, expected) in [(1, [2, 8, 14, 20]), (2, [2, 5, 8, 11])] {
        let hammer = item("astral_hammer", 1, 3, 5.0, &[("damage", 1.0)]);
        let mut initial = fight_initial(vec![hammer]);
        initial.speedup = speedup;
        let mut engine =
            CombatEngine::from_initial(&initial, Some(&catalog()), SimConfig::default()).unwrap();
        engine.config.max_ticks = 21;
        let ticks: Vec<u32> = engine
            .run()
            .events
            .iter()
            .filter(|event| event.phase != EventPhase::StartOfCombat)
            .filter(|event| matches!(event.kind, EventKind::Trigger { .. }))
            .map(|event| event.tick)
            .take(4)
            .collect();
        assert_eq!(ticks, expected, "{speedup}x");
    }
}

#[test]
fn the_catalog_gives_every_star_of_a_lifesteal_item_lifesteal() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    for (slug, def) in catalog.iter() {
        let expected = f64::from(u8::from(def.intrinsic_lifesteal));
        for stats in &def.star_stats {
            assert_eq!(stats.lifesteal, expected, "{slug}");
        }
    }
    assert!(catalog.get("crimson_amulet").unwrap().intrinsic_lifesteal);
}
