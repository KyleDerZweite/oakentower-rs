//! Rules of the shop module and its chances against the simulator.

mod common;

use common::{SHOP, offers, tolerance, typed};
use oakentower_api::shop::{ApplyRequest, Shop, ShopAction, ShopChances, ShopStep, StartRequest};
use oakentower_api::{ErrorCode, Product};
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
    let mut setup = json!({"level": 3, "day": 4, "packs": ["dark"]});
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
    let step = start(&json!({"level": 3, "day": 4, "packs": ["dark"]}), 2);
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

    let credit = json!({"level": 4, "day": 9, "packs": ["dark"], "credits": {"lucky": 1}});
    let total: f64 = chances(&credit).lucky_shops.iter().map(|s| s.chance).sum();
    assert!((total - 1.0).abs() < 1e-9);
}

#[test]
fn empty_packs_are_rejected_and_fill_packs_prevents_essence_empty_pool() {
    // Every shop endpoint that takes a setup rejects an empty pack list up front.
    let empty_setup = json!({"level": 1, "day": 1, "packs": [], "luck": 100});
    assert_eq!(
        common::start(&json!({
            "setup": empty_setup,
            "random": {"from": "seed", "seed": 7},
        })),
        Err(ErrorCode::OutOfRange)
    );
    assert_eq!(
        common::run(&json!({"setup": empty_setup}), |r| SHOP.chances(r)),
        Err(ErrorCode::OutOfRange)
    );
    assert_eq!(
        search(|r| r["setup"]["packs"] = json!([])),
        Err(ErrorCode::OutOfRange)
    );
    let mut tampered = common::start(&json!({
        "setup": {"level": 1, "day": 1, "packs": ["dark"], "credits": {"lucky": 1}},
        "random": {"from": "seed", "seed": 7},
    }))
    .unwrap()["saved"]
        .clone();
    tampered["state"]["setup"]["packs"] = json!([]);
    assert_eq!(
        common::apply(&tampered, json!({"type": "reroll"})),
        Err(ErrorCode::OutOfRange)
    );
    assert_eq!(
        common::run(&json!({"saved": tampered}), |r| SHOP.prices(r)),
        Err(ErrorCode::OutOfRange)
    );

    // `shop.fill_packs` applies the in-game 8-random-pack fallback.
    let filled = common::run(&json!({"random": {"from": "seed", "seed": 7}}), |r| {
        SHOP.fill_packs(r)
    })
    .unwrap();
    let packs = filled["packs"].as_array().unwrap().clone();
    assert_eq!(packs.len(), 8);
    assert_eq!(filled["added"], filled["packs"]);

    let partial = common::run(
        &json!({"packs": ["dark", "moon"], "random": {"from": "seed", "seed": 7}}),
        |r| SHOP.fill_packs(r),
    )
    .unwrap();
    let partial_packs = partial["packs"].as_array().unwrap();
    assert_eq!(partial_packs.len(), 8);
    assert_eq!(&partial_packs[..2], [json!("dark"), json!("moon")]);
    assert_eq!(partial["added"].as_array().unwrap().len(), 6);

    let full = common::run(
        &json!({"packs": packs, "random": {"from": "seed", "seed": 7}}),
        |r| SHOP.fill_packs(r),
    )
    .unwrap();
    assert_eq!(full["packs"], Value::Array(packs.clone()));
    assert_eq!(full["added"], json!([]));

    // With the filled 8 packs, the issue #117 seeds and roll16 never hit empty_pool.
    let mut hit_roll16 = false;
    for (day, seed) in [(1, 7u32), (10, 2u32)] {
        let setup = json!({
            "level": 4, "day": day, "packs": packs, "luck": 100,
            "credits": {"lucky": 1},
        });
        let opened = common::start(&json!({
            "setup": setup, "random": {"from": "seed", "seed": seed},
        }))
        .unwrap();
        let rerolled = common::apply(&opened["saved"], json!({"type": "reroll"})).unwrap();
        assert_eq!(rerolled["event"]["type"], "rerolled");

        let searched = search(|r| {
            r["setup"] = json!({"level": 4, "day": day, "packs": packs, "luck": 100});
            r["product"] = json!({"kind": "item", "id": "bone_club"});
            r["copies"] = json!(1);
            r["rerolls_per_day"] = json!(5);
            r["limit"] = json!(30);
            r["block"] = json!({"seed": seed, "count": 40});
        })
        .unwrap();
        assert_eq!(searched["shops"].as_array().unwrap().len(), 40);
    }

    for seed in 0..300u32 {
        let setup = json!({
            "level": 4, "day": 9, "packs": packs, "credits": {"lucky": 1},
        });
        let opened = common::start(&json!({
            "setup": setup, "random": {"from": "seed", "seed": seed},
        }))
        .unwrap();
        let rerolled = common::apply(&opened["saved"], json!({"type": "reroll"})).unwrap();
        if rerolled["event"]["lucky_shop"]["id"] == "roll16" {
            let offers = rerolled["saved"]["state"]["shop"]["offers"]
                .as_array()
                .unwrap();
            assert_eq!(offers.len(), 7);
            assert!(offers.iter().all(|o| o["product"]["kind"] == "potion"));
            hit_roll16 = true;
            break;
        }
    }
    assert!(hit_roll16, "expected to reach roll16 with 8 filled packs");
}

fn search(change: impl FnOnce(&mut Value)) -> Result<Value, ErrorCode> {
    let mut request = json!({
        "setup": {
            "level": 4, "day": 9, "packs": ["dark", "moon"], "luck": 20,
            "owned": [{"item": "hook", "star": 1}],
        },
        "product": {"kind": "item", "id": "hook"},
        "copies": 2, "rerolls_per_day": 3, "limit": 12,
        "block": {"seed": 5, "count": 100},
    });
    change(&mut request);
    common::run(&request, |r| SHOP.search(r))
}

#[test]
fn search_blocks_combine() {
    let all = search(|_| ()).unwrap();
    let mut joined = Vec::new();
    for offset in [0, 50] {
        let block = json!({"seed": 5, "offset": offset, "count": 50});
        let part = search(|r| r["block"] = block).unwrap();
        joined.extend(part["shops"].as_array().unwrap().clone());
    }
    assert_eq!(all["shops"], Value::Array(joined.clone()));
    assert_eq!(joined.len(), 100);
    assert!(joined.contains(&Value::Null) && joined.iter().any(Value::is_u64));
}

#[test]
fn a_searched_sample_equals_the_same_shops_opened_one_by_one() {
    let samples = search(|r| r["rerolls_per_day"] = json!(11)).unwrap();
    for (index, expected) in samples["shops"].as_array().unwrap()[..20]
        .iter()
        .enumerate()
    {
        let mut step = common::start(&json!({
            "setup": {
                "level": 4, "day": 9, "packs": ["dark", "moon"], "luck": 20,
                "owned": [{"item": "hook", "star": 1}],
            },
            "random": {"from": "seed", "seed": 5, "index": index},
        }))
        .unwrap();
        let mut found = 0;
        let mut needed = Value::Null;
        for shops in 1..=12 {
            for offer in step["saved"]["state"]["shop"]["offers"].as_array().unwrap() {
                if offer["product"] == json!({"kind": "item", "id": "hook"}) {
                    found += offer["copies"].as_u64().unwrap();
                }
            }
            if found >= 2 {
                needed = json!(shops);
                break;
            }
            step = common::apply(&step["saved"], json!({"type": "reroll"})).unwrap();
        }
        assert_eq!(*expected, needed, "sample {index}");
    }
}

#[test]
fn a_search_with_luck_allows_an_empty_inventory() {
    let block = json!({"seed": 5, "offset": 0, "count": 1});
    let without_items = |change: fn(&mut Value)| {
        search(|r| {
            r["setup"]["owned"] = json!([]);
            r["block"] = block.clone();
            change(r);
        })
    };
    assert!(without_items(|_| ()).is_ok());
    assert!(without_items(|r| r["limit"] = json!(2)).is_ok());
    // No reroll can be lucky.
    assert!(without_items(|r| r["setup"]["luck"] = json!(0)).is_ok());
    assert!(without_items(|r| r["rerolls_per_day"] = json!(0)).is_ok());
    assert!(without_items(|r| r["limit"] = json!(1)).is_ok());

    // Reaching roll2 with an empty inventory yields 0 offers and lets the search continue.
    let samples = search(|r| {
        r["setup"]["day"] = json!(5);
        r["setup"]["luck"] = json!(100);
        r["setup"]["owned"] = json!([]);
        r["rerolls_per_day"] = json!(9);
        r["limit"] = json!(10);
        r["block"] = json!({"seed": 5, "offset": 0, "count": 20});
    })
    .unwrap();
    let mut saw_empty_roll2 = false;
    for (index, expected) in samples["shops"].as_array().unwrap().iter().enumerate() {
        let mut step = common::start(&json!({
            "setup": {
                "level": 4, "day": 5, "packs": ["dark", "moon"], "luck": 100,
                "owned": [],
            },
            "random": {"from": "seed", "seed": 5, "index": index},
        }))
        .unwrap();
        let mut found = 0;
        let mut needed = Value::Null;
        for shops in 1..=10 {
            let offers = step["saved"]["state"]["shop"]["offers"].as_array().unwrap();
            if step["event"]["lucky_shop"]["id"] == "roll2" {
                assert!(offers.is_empty());
                saw_empty_roll2 = true;
            }
            for offer in offers {
                if offer["product"] == json!({"kind": "item", "id": "hook"}) {
                    found += offer["copies"].as_u64().unwrap();
                }
            }
            if found >= 2 {
                needed = json!(shops);
                break;
            }
            step = common::apply(&step["saved"], json!({"type": "reroll"})).unwrap();
        }
        assert_eq!(*expected, needed, "sample {index}");
    }
    assert!(saw_empty_roll2);

    let needs = |luck: u8, credits: Value, owned: Value| {
        let setup = json!({
            "level": 4, "day": 9, "packs": ["dark"], "luck": luck, "credits": credits,
            "owned": owned,
        });
        chances(&setup).needs_owned_item
    };
    assert!(!needs(1, json!({}), json!([])));
    assert!(!needs(0, json!({"lucky": 1}), json!([])));
    assert!(!needs(0, json!({}), json!([])));
    assert!(!needs(0, json!({"dragons_hoard": true}), json!([])));
    assert!(!needs(5, json!({}), json!([{"item": "hook"}])));
}

#[test]
fn search_and_plan_errors_have_stable_codes() {
    use ErrorCode::*;
    let cases = [
        ("copies", json!(0), OutOfRange),
        ("limit", json!(0), OutOfRange),
        ("limit", json!(100_001), OutOfRange),
        ("block", json!({"seed": 1, "count": 0}), OutOfRange),
        (
            "product",
            json!({"kind": "item", "id": "fish"}),
            UnknownProduct,
        ),
        ("luck", json!(3), InvalidInput),
    ];
    for (field, value, code) in cases {
        assert_eq!(search(|r| r[field] = value), Err(code), "{field}");
    }
    let plan = |request: Value| common::run(&request, Shop::plan);
    assert_eq!(
        plan(json!({"shops": 0, "rerolls_per_day": 1})),
        Err(OutOfRange)
    );
    assert_eq!(
        plan(json!({"shops": 36, "rerolls_per_day": 17})),
        Ok(json!({"days": 2, "rerolls": 34, "gold": 114.0}))
    );
    let credits = json!({"free": 1, "half_price": 2});
    assert_eq!(
        plan(json!({
            "shops": 5, "rerolls_per_day": 3, "credits": credits, "cheaper_rerolls": true,
        })),
        Ok(json!({"days": 2, "rerolls": 3, "gold": 3.0}))
    );
}
