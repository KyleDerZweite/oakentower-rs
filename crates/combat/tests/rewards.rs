use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, FightReward, PotionRewardPool, SimConfig};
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
