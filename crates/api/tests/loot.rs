//! Batches and chances of the loot module.

mod common;

use common::{LOOT, tolerance, typed};
use oakentower_api::loot::LootTally;
use serde_json::{Value, json};

const ALL: [(&str, &str); 14] = [
    ("chest", "rare"),
    ("chest", "epic"),
    ("chest", "legendary"),
    ("chest", "cursed"),
    ("chest", "backpack"),
    ("chest", "essence"),
    ("present", "green_present"),
    ("present", "purple_present"),
    ("present", "blue_present"),
    ("present", "shiny_present"),
    ("present", "fragile_present"),
    ("present", "red_present"),
    ("present", "leftover_package"),
    ("present", "special_present"),
];

fn setup() -> Value {
    json!({
        "packs": ["moon", "dark", "frosty", "elven"],
        "extra_copies": [{"item": "goblet", "count": 5}],
        "treasure_perk": true,
        "midas_goblets": true,
    })
}

fn batch(kind: &str, id: &str, offset: u32, count: u32) -> LootTally {
    LOOT.batch(&typed(json!({
        "container": {"kind": kind, "id": id},
        "setup": setup(),
        "block": {"seed": 3, "offset": offset, "count": count},
    })))
    .expect("batch")
}

#[test]
fn sampled_openings_match_the_chances() {
    const OPENINGS: u32 = 3000;
    for (kind, id) in ALL {
        let chances = LOOT
            .chances(&typed(json!({
                "container": {"kind": kind, "id": id}, "setup": setup(),
            })))
            .expect("chances");
        let total: f64 = chances.rewards.iter().map(|r| r.expected).sum();
        assert!((total - chances.offers as f64).abs() < 1e-9, "{id}");

        let tally = batch(kind, id, 0, OPENINGS);
        let offers: u32 = tally.rewards.iter().map(|r| r.offers).sum();
        assert_eq!(offers as usize, OPENINGS as usize * chances.offers);
        for (chance, seen) in chances.rewards.iter().zip(&tally.rewards) {
            assert_eq!(chance.product, seen.product);
            let share = f64::from(seen.openings) / f64::from(OPENINGS);
            let limit = tolerance(chance.chance, OPENINGS);
            assert!(
                (share - chance.chance).abs() < limit,
                "{id}: {chance:?} {share}"
            );
        }
    }
}

#[test]
fn blocks_add_up_to_one_batch() {
    let whole = batch("chest", "rare", 5, 300);
    let blocks = [(105, 200), (5, 1), (6, 99)].map(|(o, n)| batch("chest", "rare", o, n));
    assert_eq!(
        blocks.iter().map(|b| b.openings).sum::<u32>(),
        whole.openings
    );
    for (place, reward) in whole.rewards.iter().enumerate() {
        let sum = |count: fn(&LootTally, usize) -> u32| -> u32 {
            blocks.iter().map(|block| count(block, place)).sum()
        };
        assert!(
            blocks
                .iter()
                .all(|b| b.rewards[place].product == reward.product)
        );
        assert_eq!(sum(|b, i| b.rewards[i].offers), reward.offers);
        assert_eq!(sum(|b, i| b.rewards[i].openings), reward.openings);
    }
}

#[test]
fn a_sample_of_a_batch_can_be_opened_alone() {
    let tally = batch("present", "blue_present", 77, 1);
    let opened = LOOT
        .open(&typed(json!({
            "container": {"kind": "present", "id": "blue_present"},
            "setup": setup(),
            "random": {"from": "seed", "seed": 3, "index": 77},
        })))
        .expect("open");
    let offers = &opened.saved.state.offers;
    assert_eq!(offers.len(), 3);
    for reward in tally.rewards {
        assert_eq!(reward.openings == 1, offers.contains(&reward.product));
    }
}
