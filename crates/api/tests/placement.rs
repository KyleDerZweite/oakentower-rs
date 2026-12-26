//! The placement search in blocks.

mod common;

use common::{FIGHT, PLACER, run};
use oakentower_api::ErrorCode::{self, *};
use serde_json::{Value, json};

fn setup() -> Value {
    json!({
        "day": 5,
        "tower": {
            "max_hp": 1000,
            "slots": [
                {"item": {"id": 7, "item": "time_pendant"}},
                {"item": {"id": 8, "item": "bone_club", "star": 2}},
                {},
                {"kind": "multicast"},
            ],
        },
    })
}

fn score(setup: &Value, offset: u32, count: u32) -> Result<Value, ErrorCode> {
    let block = json!({"offset": offset, "count": count});
    run(&json!({"setup": setup, "block": block}), |r| {
        PLACER.score(r)
    })
}

fn finish(setup: &Value, candidates: &Value) -> Result<Value, ErrorCode> {
    let request = json!({"setup": setup, "candidates": candidates});
    run(&request, |r| PLACER.finish(r))
}

fn join(blocks: &[Value]) -> Value {
    let lists = blocks.iter().map(|b| b["candidates"].as_array().unwrap());
    lists.flatten().cloned().collect()
}

#[test]
fn blocks_in_any_order_find_the_best_order_of_a_whole_search() {
    let setup = setup();
    let whole = score(&setup, 0, 100).unwrap();
    assert_eq!(
        (&whole["layouts"], &whole["scored"]),
        (&json!(30), &json!(30))
    );
    let blocks = [(20, 10), (0, 7), (7, 13)].map(|(from, n)| score(&setup, from, n).unwrap());
    let joined = join(&blocks);
    let mut ranked = joined.as_array().unwrap().clone();
    let key = |c: &Value| (c["score"].as_f64().unwrap(), c["layout"].as_u64().unwrap());
    ranked.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        b.0.total_cmp(&a.0).then(a.1.cmp(&b.1))
    });
    ranked.truncate(24);
    assert_eq!(json!(ranked), whole["candidates"]);

    let best = finish(&setup, &joined).unwrap();
    // The club belongs into the Multicast slot, and the pendant faces down onto it.
    assert_eq!(
        best["best"]["items"][0],
        json!({"id": 7, "slot": 1, "rotation": null})
    );
    assert_eq!(best["best"]["items"][1]["slot"], 3);
    assert_eq!(best["current"]["items"][1]["slot"], 1);
    let total = |order: &str| best[order]["score"]["total"].as_f64().unwrap();
    assert!(total("best") > total("current"));
}

#[test]
fn a_stopped_search_compares_what_it_has() {
    let nothing = finish(&setup(), &json!([])).unwrap();
    assert_eq!(nothing["best"], nothing["current"]);
    assert_eq!(score(&setup(), 30, 5).unwrap()["scored"], 0);
}

#[test]
fn items_turn_only_with_the_encounter() {
    let mut setup = setup();
    setup["tower"]["encounters"] = json!([{"id": "backpack_girl2"}]);
    let found = score(&setup, 0, 1000).unwrap();
    assert!(found["layouts"].as_u64().unwrap() > 30);
    setup["tower"]["encounters"] = json!([{"id": "backpack_girl1"}]);
    assert_eq!(score(&setup, 0, 1).unwrap()["layouts"], 30);
}

/// The score of the current order is the damage of the same tower in a fight without crits.
#[test]
fn scores_use_all_values_of_the_tower() {
    let mut setup = setup();
    setup["tower"]["shock_damage"] = json!(55);
    setup["tower"]["slots"] = json!([
        {"kind": "damage", "value": 9, "item": {"id": 1, "item": "bone_club",
            "stats": {"cooldown": 2.5, "damage": 12, "crit": 0, "shock": 3}}},
        {"item": {"id": 2, "item": "midas_goblet", "stats": {"price": 50, "crit": 0}}},
    ]);
    let current = finish(&setup, &json!([])).unwrap()["current"]["score"].clone();
    let fight = json!({
        "setup": {"day": 5, "player": setup["tower"],
            "opponent": {"type": "tower", "tower": {"max_hp": 1e9}}},
        "random": {"from": "seed", "seed": 1},
    });
    let trace = run(&fight, |r| FIGHT.run(r)).unwrap();
    let vitals = trace["vitals"].as_array().unwrap();
    let last = vitals
        .iter()
        .rfind(|v| v["tick"].as_u64().unwrap() <= 600)
        .unwrap();
    let damage = 1e9 - last["opponent"]["hp"].as_f64().unwrap();
    assert!(damage > 0.0);
    assert!((current["burst_dps"].as_f64().unwrap() - damage / 10.0).abs() < 1e-6);
}

#[test]
fn placement_errors_have_stable_codes() {
    assert_eq!(score(&setup(), 0, 0), Err(OutOfRange));
    assert_eq!(
        finish(&setup(), &json!([{"layout": 30, "score": 1}])),
        Err(OutOfRange)
    );
    let mut wrong = setup();
    wrong["day"] = json!(0);
    assert_eq!(score(&wrong, 0, 1), Err(OutOfRange));
    wrong = setup();
    wrong["packs"] = json!(["fish"]);
    assert_eq!(score(&wrong, 0, 1), Err(UnknownPack));
    wrong = setup();
    wrong["tower"]["slots"][1]["item"]["id"] = json!(7);
    assert_eq!(score(&wrong, 0, 1), Err(DuplicateItemId));
}
