//! Rules of the shop module and its chances against the simulator.

mod common;

use common::{SHOP, offers, tolerance, typed};
use oakentower_api::Product;
use oakentower_api::shop::{ApplyRequest, ShopAction, ShopChances, ShopStep, StartRequest};
use oakentower_catalog::{Catalog, RunPools};
use oakentower_rng::Random;
use oakentower_shop::{
    OwnedItem, Shop as Simulator, ShopCatalog, ShopContext, ShopModifiers, TypeReads,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn start(setup: &Value, index: u32) -> ShopStep {
    let random = json!({"from": "seed", "seed": 11, "index": index});
    let request: StartRequest = typed(json!({"setup": setup, "random": random}));
    SHOP.start(&request).expect("start")
}

fn act(step: &ShopStep, action: ShopAction) -> ShopStep {
    let saved = step.saved.clone();
    SHOP.apply(&ApplyRequest { saved, action }).expect("action")
}

fn chances(setup: &Value) -> ShopChances {
    SHOP.chances(&typed(json!({"setup": setup})))
        .expect("chances")
}

#[test]
fn gold_limits_only_a_setup_with_gold() {
    let mut setup = json!({"level": 3, "day": 4, "packs": []});
    let free = act(&start(&setup, 0), ShopAction::Reroll {});
    assert_eq!(free.saved.state.setup.gold, None);
    assert_eq!(free.prices.reroll.affordable, None);

    setup["gold"] = json!(100);
    let step = act(&start(&setup, 0), ShopAction::Reroll {});
    assert_eq!(step.saved.state.setup.gold, Some(97.0));
    let price = step.prices.offers[3].price;
    let step = act(&step, ShopAction::Buy { index: 3 });
    assert_eq!(step.saved.state.setup.gold, Some(97.0 - price));
    assert_eq!(offers(&step).len(), 6);
    assert_eq!(step.saved.state.setup.owned.len(), 1);
}

#[test]
fn frozen_offers_return_and_a_flash_sale_ends_with_a_reroll() {
    let setup = json!({
        "level": 3, "day": 3, "packs": ["moon"], "modifiers": {"flash_sale": true},
    });
    let step = start(&setup, 1);
    assert!(offers(&step).iter().all(|offer| offer.on_sale));
    let frozen = offers(&step)[5].product.clone();
    let step = act(
        &step,
        ShopAction::SetFrozen {
            index: 5,
            frozen: true,
        },
    );
    let next = act(&step, ShopAction::NextDay {});
    assert_eq!(next.saved.state.setup.day, 4);
    assert_eq!(offers(&next)[0].product, frozen);
    assert!(offers(&next)[0].on_sale);

    let rerolled = act(&next, ShopAction::Reroll {});
    assert!(!rerolled.saved.state.setup.modifiers.flash_sale);
    assert!(offers(&rerolled).iter().all(|offer| !offer.on_sale));
}

#[test]
fn a_changed_setup_changes_the_prices() {
    let step = start(&json!({"level": 3, "day": 4, "packs": []}), 2);
    let mut saved = step.saved;
    saved.state.setup.credits.half_price = 1;
    saved.state.setup.gold = Some(0.0);
    let request = oakentower_api::shop::PricesRequest { saved };
    let prices = SHOP.prices(&request).unwrap();
    assert_eq!(prices.reroll.price, 1.0);
    assert_eq!(prices.reroll.affordable, Some(false));
    assert_eq!((prices.offers[0].row, prices.offers[0].column), (0, 1));
}

/// Words chosen for the first offer. Everything else is 0, which leaves shuffled lists in order.
struct Scripted {
    word: usize,
    first: usize,
    chosen: [u32; 3],
}

impl Random for Scripted {
    fn next_u32(&mut self) -> u32 {
        let place = self.word.checked_sub(self.first);
        self.word += 1;
        place
            .and_then(|place| self.chosen.get(place))
            .copied()
            .unwrap_or(0)
    }
}

/// Finds the exact border between any two items in the simulator and compares the share of the
/// random words each item gets with its chance.
#[test]
fn item_chances_are_those_of_the_simulator() {
    let catalog = ShopCatalog::from_catalog(&Catalog::load_default().unwrap()).unwrap();
    let packs = ["dark", "moon"];
    let pools = RunPools::new(&catalog.pools, &packs, false).unwrap();
    let of_pack = |pack: &str| {
        let mut defs = catalog.products.iter();
        let def = defs.find(|def| def.packs == [pack]).expect("item");
        def.product.id.clone()
    };
    let owned = [
        OwnedItem {
            item: of_pack("Dark"),
            star: 0,
        },
        OwnedItem {
            item: of_pack("Dark"),
            star: 0,
        },
        OwnedItem {
            item: of_pack("Moon"),
            star: 1,
        },
    ];
    let level = 5;
    let first = pools.items.iter().map(Vec::len).sum::<usize>() * 16;
    let ctx = ShopContext {
        catalog: &catalog,
        pools: &pools,
        level,
        day: 5,
        owned: &owned,
        modifiers: ShopModifiers::default(),
    };
    let first_item = |roll: u32, word: u32| {
        let mut random = Scripted {
            word: 0,
            first,
            chosen: [roll - 1, 0, word],
        };
        let reads = &mut TypeReads::complete();
        let shop = Simulator::open_day(&mut random, &ctx, reads, Vec::new()).unwrap();
        Product::from(&shop.offers()[0].product)
    };

    let owned: Vec<_> = owned
        .iter()
        .map(|o| json!({"item": o.item, "star": o.star}))
        .collect();
    let chances = chances(&json!({
        "level": level, "day": 5, "packs": packs, "owned": owned,
    }));
    let chance_of: BTreeMap<_, _> = chances
        .offers
        .iter()
        .map(|offer| (offer.product.clone(), offer.chance))
        .collect();

    let mut roll = 0;
    for (pool, rarity) in pools.items.iter().zip(&chances.rarities) {
        // The last roll of the rarity.
        roll += (rarity.chance * 100.0).round() as u32;
        let place = |word| {
            let item = first_item(roll, word);
            let found = pool.iter().position(|p| Product::from(p) == item);
            found.expect("item of the rolled rarity")
        };
        let mut border = 0u64;
        for (index, item) in pool.iter().enumerate() {
            let (mut low, mut high) = (border, 1u64 << 32);
            while low < high {
                let middle = (low + high) / 2;
                if place(middle as u32) <= index {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            let share = (low - border) as f64 / 2f64.powi(32);
            border = low;
            let expected = chance_of[&item.into()] / rarity.chance;
            // The simulator moves every border by a tiny amount.
            assert!(
                (share - expected).abs() < 2e-6,
                "{item}: {share} {expected}"
            );
        }
    }
    assert_eq!(roll, 100);
}

#[test]
fn sampled_offers_match_the_chances() {
    let extra = json!([{"item": "goblet", "count": 9}]);
    for setup in [
        json!({"level": 1, "day": 1, "packs": ["elven"], "extra_copies": extra}),
        json!({
            "level": 6, "day": 9, "packs": ["dark", "moon"],
            "owned": [{"item": "hook"}, {"item": "moon_knife", "star": 2}],
            "modifiers": {"trick_or_treat": true, "presents": true, "eight_offers": true},
        }),
    ] {
        let chances = chances(&setup);
        let total: f64 = chances.offers.iter().map(|offer| offer.chance).sum();
        assert!((total - 1.0).abs() < 1e-9);

        const SHOPS: u32 = 1500;
        let mut seen: BTreeMap<Product, (u32, u32)> = BTreeMap::new();
        let mut size = 0;
        for index in 0..SHOPS {
            let step = start(&setup, index);
            let shop = offers(&step);
            size = shop.len() as u32;
            for (place, offer) in shop.iter().enumerate() {
                let count = seen.entry(offer.product.clone()).or_default();
                count.0 += 1;
                let new = shop[..place].iter().all(|o| o.product != offer.product);
                count.1 += u32::from(new);
            }
        }
        for offer in &chances.offers {
            let (count, shops) = seen.remove(&offer.product).unwrap_or_default();
            let samples = SHOPS * size;
            let share = f64::from(count) / f64::from(samples);
            let limit = tolerance(offer.chance, samples);
            assert!((share - offer.chance).abs() < limit, "{offer:?}: {share}");
            let share = f64::from(shops) / f64::from(SHOPS);
            let limit = tolerance(offer.in_shop, SHOPS);
            assert!((share - offer.in_shop).abs() < limit, "{offer:?}: {share}");
        }
        assert!(seen.is_empty(), "offers without a chance: {seen:?}");
    }
}

#[test]
fn sampled_mass_production_matches_the_chances() {
    let setup = json!({
        "level": 3, "day": 3, "packs": ["dark"], "modifiers": {"mass_production": true},
    });
    let items = chances(&setup)
        .repeated_item
        .expect("day 3 repeats an item");
    let mut seen: BTreeMap<Product, u32> = BTreeMap::new();
    const SHOPS: u32 = 1500;
    for index in 0..SHOPS {
        let step = start(&setup, index);
        *seen.entry(offers(&step)[0].product.clone()).or_default() += 1;
    }
    for item in items {
        let share = f64::from(seen.remove(&item.product).unwrap_or(0)) / f64::from(SHOPS);
        assert!((share - item.chance).abs() < tolerance(item.chance, SHOPS));
        assert_eq!(item.chance, item.in_shop);
    }
    assert!(seen.is_empty());

    let mut later = setup;
    later["day"] = json!(4);
    assert_eq!(chances(&later).repeated_item, None);
}

#[test]
fn sampled_lucky_shops_match_the_chances() {
    for (day, luck, hoard) in [(5, 100, false), (9, 60, true), (13, 100, false)] {
        let setup = json!({
            "level": 4, "day": day, "packs": ["dark"], "luck": luck,
            "owned": [{"item": "hook"}], "credits": {"dragons_hoard": hoard},
        });
        let expected = chances(&setup).lucky_shops;
        let total: f64 = expected.iter().map(|shop| shop.chance_if_lucky).sum();
        assert!((total - 1.0).abs() < 1e-9);

        const REROLLS: u32 = 1500;
        let mut seen: BTreeMap<String, u32> = BTreeMap::new();
        for index in 0..REROLLS {
            let step = act(&start(&setup, index), ShopAction::Reroll {});
            let event = serde_json::to_value(&step.event).unwrap();
            if let Some(id) = event["lucky_shop"]["id"].as_str() {
                *seen.entry(id.to_owned()).or_default() += 1;
            }
        }
        for shop in expected {
            let share = f64::from(seen.remove(&shop.shop.id).unwrap_or(0)) / f64::from(REROLLS);
            let limit = tolerance(shop.chance, REROLLS);
            assert!(
                (share - shop.chance).abs() < limit,
                "{day}: {shop:?} {share}"
            );
        }
        assert!(seen.is_empty(), "{seen:?}");
    }

    let credit = json!({"level": 4, "day": 9, "packs": [], "credits": {"lucky": 1}});
    let total: f64 = chances(&credit).lucky_shops.iter().map(|s| s.chance).sum();
    assert!((total - 1.0).abs() < 1e-9);
}
