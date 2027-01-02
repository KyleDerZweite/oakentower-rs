//! Errors and saved states, checked through JSON only.

mod common;

use common::{FIGHT, LOOT, apply, run, start, version};
use oakentower_api::ErrorCode::{self, *};
use oakentower_api::encounters::Encounters;
use oakentower_api::fight::Fight;
use oakentower_api::placement::Placer;
use oakentower_api::shop::Shop;
use oakentower_api::{Catalog, health, loot::Loot};
use serde_json::{Value, json};

fn shop_request() -> Value {
    json!({
        "setup": {"level": 6, "day": 9, "packs": ["dark", "moon"]},
        "random": {"from": "seed", "seed": 4},
    })
}

fn loot_request() -> Value {
    json!({
        "container": {"kind": "chest", "id": "essence"},
        "setup": {"packs": ["frosty", "elven", "witch"]},
        "random": {"from": "seed", "seed": 4},
    })
}

/// The request with one value replaced or added, given by a JSON pointer.
fn with(mut request: Value, path: &str, value: Value) -> Value {
    let (parent, field) = path.rsplit_once('/').expect("path");
    let parent = request.pointer_mut(parent).expect("parent");
    match parent {
        Value::Array(list) => list[field.parse::<usize>().expect("index")] = value,
        _ => parent[field] = value,
    }
    request
}

#[test]
fn shop_input_errors_have_stable_codes() {
    assert!(start(&shop_request()).is_ok());
    let cases: [(&str, Value, ErrorCode); 20] = [
        ("/colour", json!(1), InvalidInput),
        ("/setup/colour", json!(1), InvalidInput),
        ("/setup/modifiers", json!({"stock": true}), InvalidInput),
        ("/setup/credits", json!({"fre": 1}), InvalidInput),
        ("/random/index2", json!(1), InvalidInput),
        ("/random/seed", json!(4_294_967_296u64), InvalidInput),
        ("/setup/level", json!(-1), InvalidInput),
        ("/setup/level", json!(0), OutOfRange),
        ("/setup/day", json!(0), OutOfRange),
        ("/setup/luck", json!(101), OutOfRange),
        ("/setup/gold", json!(-1), OutOfRange),
        ("/setup/packs", json!([]), OutOfRange),
        ("/setup/packs", json!(["fish"]), UnknownPack),
        ("/setup/packs", json!(["dark", "dark"]), DuplicatePack),
        ("/setup/owned", json!([{"item": "fish"}]), UnknownProduct),
        (
            "/setup/owned",
            json!([{"item": "hook", "star": 4}]),
            OutOfRange,
        ),
        (
            "/setup/extra_copies",
            json!([{"item": "fish", "count": 1}]),
            UnknownProduct,
        ),
        (
            "/setup/extra_copies",
            json!([{"item": "cursed_tiara", "count": 1}]),
            NoShopPool,
        ),
        (
            "/frozen",
            json!([{"kind": "item", "id": "fish"}]),
            UnknownProduct,
        ),
        (
            "/random",
            json!({"from": "state", "words": vec![0; 16], "cursor": 0}),
            InvalidRandomState,
        ),
    ];
    for (path, value, code) in cases {
        let request = with(shop_request(), path, value.clone());
        assert_eq!(start(&request), Err(code), "{path} = {value}");
    }
    assert_eq!(start(&json!("shop")), Err(InvalidInput));
    let broken = oakentower_api::call("{", health::table).unwrap_err();
    assert!(broken.starts_with(r#"{"code":"invalid_input","message":"#));
}

#[test]
fn action_errors_have_stable_codes() {
    let step = start(&with(shop_request(), "/setup/gold", json!(2))).unwrap();
    let saved = &step["saved"];
    let cases = [
        (json!({"type": "reroll"}), NotEnoughGold),
        (json!({"type": "buy", "index": 0}), NotEnoughGold),
        (json!({"type": "buy", "index": 7}), NoSuchOffer),
        (
            json!({"type": "set_frozen", "index": 9, "frozen": true}),
            NoSuchOffer,
        ),
        (json!({"type": "reroll", "times": 2}), InvalidInput),
        (json!({"type": "sell"}), InvalidInput),
    ];
    for (action, code) in cases {
        assert_eq!(apply(saved, action.clone()), Err(code), "{action}");
    }
}

#[test]
fn lucky_rerolls_without_owned_items_leave_roll2_empty() {
    let step = start(&shop_request()).unwrap();
    let mut lucky = step["saved"].clone();
    lucky["state"]["setup"]["gold"] = json!(10);
    lucky["state"]["setup"]["credits"]["lucky"] = json!(1);
    let reached = (0..500).any(|seed| {
        let mut saved = lucky.clone();
        saved["random"]["words"][0] = json!(seed);
        let next = apply(&saved, json!({"type": "reroll"})).unwrap();
        if next["event"]["lucky_shop"]["id"] != "roll2" {
            return false;
        }
        let state = &next["saved"]["state"];
        assert_eq!(next["event"]["paid"], 3.0);
        assert!(state["shop"]["offers"].as_array().unwrap().is_empty());
        assert!(next["prices"]["offers"].as_array().unwrap().is_empty());
        assert_eq!(state["setup"]["credits"]["lucky"], 0);
        assert_eq!(state["setup"]["gold"], 7.0);

        let after = apply(&next["saved"], json!({"type": "reroll"})).unwrap();
        assert_eq!(
            after["saved"]["state"]["shop"]["offers"]
                .as_array()
                .unwrap()
                .len(),
            7
        );

        let mut frozen_saved = saved;
        frozen_saved["state"]["setup"]["modifiers"]["deep_freeze"] = json!(true);
        let frozen_step = apply(
            &frozen_saved,
            json!({"type": "set_frozen", "index": 0, "frozen": true}),
        )
        .unwrap();
        let kept_product = frozen_step["saved"]["state"]["shop"]["offers"][0]["product"].clone();
        let deep = apply(&frozen_step["saved"], json!({"type": "reroll"})).unwrap();
        assert_eq!(deep["event"]["lucky_shop"]["id"], "roll2");
        let offers = deep["saved"]["state"]["shop"]["offers"].as_array().unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0]["product"], kept_product);
        assert_eq!(offers[0]["frozen"], true);
        true
    });
    assert!(reached);
}

#[test]
fn saved_states_of_other_versions_are_rejected() {
    let saved = start(&shop_request()).unwrap()["saved"].clone();
    let reroll = json!({"type": "reroll"});
    let cases = [
        ("/schema", json!(2), UnsupportedSchema),
        ("/schema", json!(0), UnsupportedSchema),
        ("/game_version", json!("v0"), UnsupportedGameVersion),
        ("/module", json!("loot"), WrongModule),
        ("/colour", json!(1), InvalidInput),
        ("/state/colour", json!(1), InvalidInput),
        ("/random/cursor", json!(16), InvalidRandomState),
        ("/random/words", json!([1, 2]), InvalidInput),
        ("/state/shop/paid_rerolls", json!(1), OutOfRange),
        ("/state/setup/packs", json!([]), OutOfRange),
        ("/state/shop/offers/0/index", json!(1), InvalidState),
        (
            "/state/shop/offers/0/product/id",
            json!("fish"),
            UnknownProduct,
        ),
        ("/state/known_items", json!(["fish"]), UnknownProduct),
    ];
    for (path, value, code) in cases {
        let changed = with(saved.clone(), path, value.clone());
        assert_eq!(
            apply(&changed, reroll.clone()),
            Err(code),
            "{path} = {value}"
        );
    }

    // The version is the error even if the new layout has unknown fields.
    let newer = with(with(saved, "/schema", json!(2)), "/state/colour", json!(1));
    assert_eq!(apply(&newer, reroll), Err(UnsupportedSchema));
}

#[test]
fn shop_fill_packs_errors_have_stable_codes() {
    let fill = |request: Value| run(&request, |r| common::SHOP.fill_packs(r));
    let valid = json!({"packs": [], "random": {"from": "seed", "seed": 7}});
    assert!(fill(valid.clone()).is_ok());
    let cases = [
        ("/packs", json!(["fish"]), UnknownPack),
        ("/packs", json!(["dark", "dark"]), DuplicatePack),
        (
            "/random",
            json!({"from": "state", "words": vec![0; 16], "cursor": 0}),
            InvalidRandomState,
        ),
        ("/extra", json!(1), InvalidInput),
    ];
    for (path, value, code) in cases {
        let request = with(valid.clone(), path, value.clone());
        assert_eq!(fill(request), Err(code), "{path} = {value}");
    }
}

#[test]
fn loot_errors_have_stable_codes() {
    let open = |request: &Value| run(request, |r| LOOT.open(r));
    let opened = open(&loot_request()).unwrap();
    let cases = [
        ("/container/id", json!("fish"), UnknownContainer),
        ("/container/kind", json!("item"), UnknownContainer),
        ("/container/kind", json!("box"), InvalidInput),
        ("/container/id", json!("treasure_chest"), NotOpenable),
        ("/setup/packs", json!(["elven"]), PoolTooSmall),
        ("/setup/packs", json!(["fish"]), UnknownPack),
        ("/setup/colour", json!(1), InvalidInput),
    ];
    for (path, value, code) in cases {
        let request = with(loot_request(), path, value.clone());
        assert_eq!(open(&request), Err(code), "{path} = {value}");
    }
    assert_eq!(
        apply(&opened["saved"], json!({"type": "reroll"})),
        Err(WrongModule)
    );

    let batch = |block: Value| {
        let mut request = loot_request();
        request.as_object_mut().unwrap().remove("random");
        request["block"] = block;
        run(&request, |r| LOOT.batch(r)).map(drop)
    };
    assert_eq!(batch(json!({"seed": 1, "count": 0})), Err(OutOfRange));
    assert_eq!(
        batch(json!({"seed": 1, "count": 1_000_001})),
        Err(OutOfRange)
    );
    let last = json!({"seed": 1, "offset": u32::MAX, "count": 1});
    assert_eq!(batch(last), Err(OutOfRange));
}

#[test]
fn fight_input_errors_have_stable_codes() {
    let request = json!({
        "setup": {
            "day": 3,
            "player": {
                "max_hp": 500,
                "perks": ["perk4", "perk12"],
                "encounters": [{"id": "priest1", "day": 4}],
                "slots": [
                    {"item": {"id": 1, "item": "hook"}},
                    {"kind": "damage", "item": {"id": 2, "item": "hook", "star": 2}},
                ],
            },
            "opponent": {"type": "tower", "tower": {"max_hp": 500}},
        },
        "random": {"from": "seed", "seed": 4},
    });
    let fight = |request: &Value| run(request, |r| FIGHT.run(r)).map(drop);
    assert_eq!(fight(&request), Ok(()));
    let item = "/setup/player/slots/0/item";
    let cases = [
        ("/setup/day", json!(0), OutOfRange),
        ("/setup/day", Value::Null, InvalidInput),
        ("/setup/speed", json!(3), OutOfRange),
        ("/setup/packs", json!(["fish"]), UnknownPack),
        ("/setup/packs", json!(["dark", "dark"]), DuplicatePack),
        ("/setup/disabled_quirks", json!(["fish"]), UnknownQuirk),
        ("/setup/opponent/type", json!("fish"), InvalidInput),
        (
            "/setup/opponent",
            json!({"type": "oak", "tower": {"max_hp": 1}}),
            InvalidInput,
        ),
        ("/setup/opponent/tower/max_hp", json!(0), OutOfRange),
        (
            "/setup/opponent/tower/max_hp",
            json!(9_007_199_254_740_992u64),
            OutOfRange,
        ),
        (
            "/setup/player/hp",
            json!(9_007_199_254_740_992u64),
            OutOfRange,
        ),
        (
            "/setup/player/start_shield",
            json!(9_007_199_254_740_992u64),
            OutOfRange,
        ),
        ("/setup/player/perks", json!(["perk99"]), UnknownPerk),
        (
            "/setup/player/encounters/0/id",
            json!("fish"),
            UnknownEncounter,
        ),
        ("/setup/player/slots", json!(vec![json!({}); 7]), OutOfRange),
        ("/setup/player/slots/0/kind", json!("fish"), UnknownSlot),
        ("/setup/player/slots/0/kind", json!("Poison"), UnknownSlot),
        (&format!("{item}/id"), json!(0), OutOfRange),
        (&format!("{item}/id"), json!(2), DuplicateItemId),
        (&format!("{item}/item"), json!("fish"), UnknownProduct),
        (&format!("{item}/star"), json!(4), OutOfRange),
        (&format!("{item}/types"), json!(["Fish"]), UnknownType),
        (&format!("{item}/rotation"), json!("north"), InvalidInput),
        (&format!("{item}/stats"), json!({"damage": -1}), OutOfRange),
        (&format!("{item}/stats"), json!({"dmg": 1}), InvalidInput),
    ];
    for (path, value, code) in cases {
        let changed = with(request.clone(), path, value.clone());
        assert_eq!(fight(&changed), Err(code), "{path} = {value}");
    }

    let batch = |count: u32| {
        let block = json!({"seed": 1, "count": count});
        let request = json!({"setup": request["setup"], "block": block});
        run(&request, |r| FIGHT.batch(r)).map(drop)
    };
    assert_eq!(batch(0), Err(OutOfRange));
    assert_eq!(batch(10_001), Err(OutOfRange));
}

#[test]
fn a_shop_from_json_goes_on_like_an_uninterrupted_one() {
    let request = with(
        with(shop_request(), "/new_session", json!(true)),
        "/setup",
        json!({
            "level": 6, "day": 2, "packs": ["dark", "moon", "storm"], "luck": 20, "gold": 500,
            "owned": [{"item": "hook", "star": 1}, {"item": "bone_club"}],
            "credits": {"free": 1, "half_price": 2, "lucky": 1, "dragons_hoard": true},
            "modifiers": {"mass_production": true, "salesman": true, "deep_freeze": true},
        }),
    );
    let actions = [
        json!({"type": "set_frozen", "index": 2, "frozen": true}),
        json!({"type": "reroll"}),
        json!({"type": "buy", "index": 1}),
        json!({"type": "next_day"}),
        json!({"type": "reroll"}),
        json!({"type": "set_frozen", "index": 4, "frozen": true}),
        json!({"type": "set_frozen", "index": 0, "frozen": true}),
        json!({"type": "set_frozen", "index": 4, "frozen": false}),
        json!({"type": "reroll"}),
        json!({"type": "reroll"}),
        json!({"type": "next_day"}),
        json!({"type": "reroll"}),
    ];

    // One run stays in memory. The other one is written and read after every step.
    let mut kept = common::SHOP.start(&common::typed(request.clone())).unwrap();
    let mut stored = start(&request).unwrap();
    assert_eq!(serde_json::to_value(&kept).unwrap(), stored);
    for action in actions {
        let text = serde_json::to_string(&kept.saved).unwrap();
        let read: oakentower_api::Saved<oakentower_api::shop::ShopState> =
            serde_json::from_str(&text).unwrap();
        assert_eq!(read, kept.saved);

        kept = common::SHOP
            .apply(&oakentower_api::shop::ApplyRequest {
                saved: kept.saved,
                action: serde_json::from_value(action.clone()).unwrap(),
            })
            .unwrap();
        stored = apply(&stored["saved"], action).unwrap();
        assert_eq!(serde_json::to_value(&kept).unwrap(), stored);
    }
}

#[test]
fn loot_from_json_goes_on_like_an_uninterrupted_one() {
    use oakentower_api::loot::{LootState, OpenNextRequest};
    let mut kept = LOOT.open(&common::typed(loot_request())).unwrap();
    let mut stored = run(&loot_request(), |r| LOOT.open(r)).unwrap();
    for id in ["essence", "epic", "essence", "legendary"] {
        let text = serde_json::to_string(&kept.saved).unwrap();
        let read: oakentower_api::Saved<LootState> = serde_json::from_str(&text).unwrap();
        assert_eq!(read, kept.saved);

        let container = json!({"kind": "chest", "id": id});
        kept = LOOT
            .open_next(&OpenNextRequest {
                saved: kept.saved,
                container: serde_json::from_value(container.clone()).unwrap(),
            })
            .unwrap();
        stored = run(
            &json!({"saved": stored["saved"], "container": container}),
            |r| LOOT.open_next(r),
        )
        .unwrap();
        assert_eq!(serde_json::to_value(&kept).unwrap(), stored);
    }
}

#[test]
fn a_catalog_of_another_version_is_rejected() {
    let other = json!({"game_version": "v0", "collections": {}});
    let err = Catalog::from_bundle(&other.to_string()).unwrap_err();
    assert_eq!(
        oakentower_api::ApiError::from(err).code,
        UnsupportedGameVersion
    );
    let empty = json!({"game_version": version(), "collections": {}});
    let err = Catalog::from_bundle(&empty.to_string()).unwrap_err();
    assert_eq!(oakentower_api::ApiError::from(err).code, InvalidCatalog);
}

#[test]
fn every_module_lists_its_rules() {
    assert_eq!(Shop::rules().len(), oakentower_shop::RULES.len());
    for rules in [
        &Shop::rules()[..],
        Loot::rules(),
        health::rules(),
        Encounters::rules(),
        Fight::rules(),
        Placer::rules(),
    ] {
        assert!(!rules.is_empty());
        let json = serde_json::to_value(rules).unwrap();
        assert!(matches!(
            json[0]["evidence"].as_str(),
            Some("confirmed" | "assumed")
        ));
    }
}
