use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, FightReward, ItemRewardPool, PotionRewardPool, SimConfig};
use oakentower_model::Rotation;
use oakentower_records::{
    BoardSnapshot, InitialState, ItemSnapshot, Observed, PrngSnapshot, SlotSnapshot,
};
use oakentower_rng::Well512;

fn catalog() -> TypedItemCatalog {
    TypedItemCatalog::load_default().unwrap()
}

fn item(id: u64, slug: &str, slot: u16, star: u8, stats: &[(&str, f64)]) -> ItemSnapshot {
    let cooldown = stats
        .iter()
        .find(|(k, _)| *k == "cooldown")
        .map_or(2.0, |(_, v)| *v);
    let stat = |key: &str| {
        stats
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(0.0, |(_, v)| *v)
    };
    let mut snap = ItemSnapshot {
        instance_id: id,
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
            .filter(|(k, _)| !matches!(*k, "damage" | "crit" | "cooldown")),
    );
    snap.rotation = Observed::Observed(Rotation::Up);
    snap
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

fn engine(items: Vec<ItemSnapshot>) -> CombatEngine {
    let (words, cursor) = Well512::seeded(1).snapshot();
    let initial = InitialState {
        room_speed: 60,
        speedup: 1,
        day: Observed::Observed(1),
        prng: PrngSnapshot {
            words: Observed::Observed(words),
            cursor: Observed::Observed(cursor as u8),
            saved_seed: Observed::Observed(1),
        },
        player: board(items),
        opponent: board(Vec::new()),
        ..InitialState::default()
    };
    CombatEngine::from_initial(&initial, Some(&catalog()), SimConfig::default()).unwrap()
}

#[test]
fn crook_queues_potions_by_star_on_crit() {
    let expected = [
        (
            0,
            vec![FightReward::Potion {
                pool: PotionRewardPool::Lesser,
                count: 1,
            }],
        ),
        (
            1,
            vec![FightReward::Potion {
                pool: PotionRewardPool::Lesser,
                count: 2,
            }],
        ),
        (
            2,
            vec![
                FightReward::Potion {
                    pool: PotionRewardPool::Lesser,
                    count: 2,
                },
                FightReward::Potion {
                    pool: PotionRewardPool::Vial,
                    count: 1,
                },
            ],
        ),
        (
            3,
            vec![FightReward::Potion {
                pool: PotionRewardPool::Any,
                count: 2,
            }],
        ),
    ];
    for (star, want) in expected {
        let mut eng = engine(vec![item(1, "crook", 0, star, &[("crit", 100.0)])]);
        eng.step_to(130);
        assert_eq!(eng.summary().player.rewards, want, "crook star {star}");
    }
}

#[test]
fn simple_curses_counts_distinct_positive_debuffs() {
    let mut eng = engine(vec![item(
        1,
        "simple_curses",
        0,
        2,
        &[("poison", 5.0), ("burn", 2.0), ("shock", 1.0)],
    )]);
    eng.step_to(130);
    assert_eq!(
        eng.summary().player.rewards,
        vec![
            FightReward::Potion {
                pool: PotionRewardPool::Vial,
                count: 3,
            },
            FightReward::Potion {
                pool: PotionRewardPool::Lesser,
                count: 6,
            },
        ]
    );
}

#[test]
fn brew_today_queues_potions_by_star() {
    let expected = [
        (0, PotionRewardPool::Vial, 1),
        (1, PotionRewardPool::Vial, 2),
        (2, PotionRewardPool::Regular, 2),
        (3, PotionRewardPool::Any, 4),
    ];
    for (star, pool, count) in expected {
        let mut eng = engine(vec![item(
            1,
            "brew_today",
            0,
            star,
            &[("charges", 1.0), ("max_charges", 1.0)],
        )]);
        eng.step_to(130);
        assert_eq!(
            eng.summary().player.rewards,
            vec![FightReward::Potion { pool, count }],
            "brew_today star {star}"
        );
    }
}

#[test]
fn cauldron_star_three_counts_active_witch_items() {
    let mut eng = engine(vec![
        item(1, "cauldron", 0, 3, &[]),
        item(2, "crook", 1, 0, &[("cooldown", 99.0)]),
        item(3, "anvil", 2, 0, &[("cooldown", 99.0)]),
    ]);
    eng.step_to(130);
    assert_eq!(
        eng.summary().player.rewards,
        vec![FightReward::Potion {
            pool: PotionRewardPool::Any,
            count: 2,
        }]
    );

    let mut eng = engine(vec![item(1, "cauldron", 0, 2, &[])]);
    eng.step_to(130);
    assert!(eng.summary().player.rewards.is_empty());
}

#[test]
fn conjure_spear_copies_faced_spear_by_star() {
    for (star, count) in [(0, 1), (1, 2), (2, 3), (3, 6)] {
        let mut conjure = item(
            1,
            "conjure_spear",
            0,
            star,
            &[("charges", 1.0), ("max_charges", 1.0)],
        );
        conjure.rotation = Observed::Observed(Rotation::Down);
        let spear = item(2, "cobalt_spear", 2, 2, &[("cooldown", 99.0)]);
        let mut eng = engine(vec![conjure, spear]);
        eng.step_to(130);
        assert_eq!(
            eng.summary().player.rewards,
            vec![FightReward::Item {
                slug: "cobalt_spear".to_owned(),
                count,
            }],
            "conjure_spear star {star}"
        );
    }

    let mut conjure = item(
        1,
        "conjure_spear",
        0,
        1,
        &[("charges", 1.0), ("max_charges", 1.0)],
    );
    conjure.rotation = Observed::Observed(Rotation::Down);
    let non_spear = item(2, "anvil", 2, 0, &[("cooldown", 99.0)]);
    let mut eng = engine(vec![conjure, non_spear]);
    eng.step_to(130);
    assert!(eng.summary().player.rewards.is_empty());
}

#[test]
fn mimic_rod_copies_faced_item_by_star() {
    for (star, count) in [(0, 1), (1, 2), (2, 3), (3, 4)] {
        let mut rod = item(1, "mimic_rod", 2, star, &[]);
        rod.rotation = Observed::Observed(Rotation::Up);
        let target = item(2, "anvil", 0, 1, &[("cooldown", 99.0)]);
        let mut eng = engine(vec![rod, target]);
        eng.step_to(130);
        assert_eq!(
            eng.summary().player.rewards,
            vec![FightReward::Item {
                slug: "anvil".to_owned(),
                count,
            }],
            "mimic_rod star {star}"
        );
    }
}

#[test]
fn anvil_star_three_queues_forge_blade() {
    let mut eng = engine(vec![item(1, "anvil", 0, 3, &[])]);
    eng.step_to(130);
    assert_eq!(
        eng.summary().player.rewards,
        vec![FightReward::RandomItem {
            pool: ItemRewardPool::ForgeBlade,
            count: 1,
        }]
    );

    let mut eng = engine(vec![item(1, "anvil", 0, 2, &[])]);
    eng.step_to(130);
    assert!(eng.summary().player.rewards.is_empty());
}

#[test]
fn coffin_queues_dreads_by_star_including_six_at_three_stars() {
    for (star, count) in [(0, 1), (1, 2), (2, 3), (3, 6)] {
        let mut eng = engine(vec![item(1, "coffin", 0, star, &[])]);
        eng.step_to(130);
        assert_eq!(
            eng.summary().player.rewards,
            vec![FightReward::Item {
                slug: "dread".to_owned(),
                count,
            }],
            "coffin star {star}"
        );
    }
}

#[test]
fn hook_star_three_queues_two_goblets_on_crit() {
    let mut eng = engine(vec![item(1, "hook", 0, 3, &[("crit", 100.0)])]);
    eng.step_to(130);
    assert_eq!(
        eng.summary().player.rewards,
        vec![FightReward::Item {
            slug: "goblet".to_owned(),
            count: 2,
        }]
    );
    assert_eq!(eng.summary().player.gold_gain, 0.0);
}

#[test]
fn wild_magic_reports_replacement_in_transforms() {
    use oakentower_catalog::{Catalog, RunPools, TypedShopPools};
    use oakentower_combat::effects::TransformPools;
    use std::sync::Arc;

    let mut magic = item(1, "wild_magic", 0, 2, &[]);
    magic.rotation = Observed::Observed(Rotation::Right);
    let target = item(2, "bone_club", 1, 0, &[("cooldown", 99.0)]);
    let full = Catalog::load_default().unwrap();
    let shop = TypedShopPools::from_catalog(&full).unwrap();
    let run_pools = RunPools::new(&shop, &[] as &[&str], false).unwrap();
    let pools = TransformPools::new(&run_pools, &catalog()).unwrap();
    let mut eng = engine(vec![magic, target]).with_transform_pools(Arc::new(pools));
    eng.step_to(10);
    let summary = eng.summary().player;
    assert_eq!(summary.transforms.len(), 1);
    assert_eq!(summary.transforms[0].instance_id, 2);
    assert_eq!(summary.transforms[0].star, 2);
    assert!(summary.permanent_gains.iter().all(|g| g.instance_id != 2));
}
