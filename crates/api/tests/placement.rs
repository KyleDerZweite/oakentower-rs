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
        (&json!(14), &json!(14))
    );
    let blocks = [(10, 4), (0, 5), (5, 5)].map(|(from, n)| score(&setup, from, n).unwrap());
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
    assert_eq!(score(&setup(), 14, 5).unwrap()["scored"], 0);
}

#[test]
fn items_turn_only_with_the_encounter() {
    let mut setup = json!({
        "day": 5,
        "tower": {
            "max_hp": 1000,
            "slots": [
                {"item": {"id": 7, "item": "time_pendant"}},
                {"item": {"id": 8, "item": "bone_club", "star": 2}},
                {},
                {},
                {"kind": "multicast"},
                {"kind": "multicast"},
            ],
        },
    });
    setup["tower"]["encounters"] = json!([{"id": "backpack_girl1"}]);
    let fixed_block = score(&setup, 0, 1000).unwrap();
    let fixed = finish(&setup, &fixed_block["candidates"]).unwrap();
    assert_eq!(fixed["best"]["items"][0]["rotation"], json!(null));

    setup["tower"]["encounters"] = json!([{"id": "backpack_girl2"}]);
    let rotated_block = score(&setup, 0, 1000).unwrap();
    let rotated = finish(&setup, &rotated_block["candidates"]).unwrap();
    assert!(matches!(
        rotated["best"]["items"][0]["rotation"].as_str(),
        Some("left" | "right")
    ));
    assert!(
        rotated["best"]["score"]["total"].as_f64().unwrap()
            > fixed["best"]["score"]["total"].as_f64().unwrap()
    );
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
        finish(&setup(), &json!([{"layout": 14, "score": 1}])),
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

fn with_rival() -> Value {
    let mut setup = setup();
    // The same IDs as on the other tower are fine.
    setup["rival"] = json!({
        "max_hp": 900,
        "slots": [{"item": {"id": 7, "item": "bone_club", "star": 2}}],
    });
    setup["speed"] = json!(2);
    setup
}

/// The win rate of the current order is the one of a batch with the same seeds.
#[test]
fn a_rival_is_fought_like_in_a_fight() {
    let mut setup = with_rival();
    setup["tower"]["start_shield"] = json!(30);
    setup["tower"]["hp"] = json!(700);
    setup["tower"]["slots"][1]["item"]["stats"] = json!({"cooldown": 2, "base_cooldown": 4});
    let result = finish(&setup, &json!([])).unwrap();
    let score = &result["current"]["score"];
    assert!(score.get("burst_dps").is_none());
    let (mut wins, mut lead) = (0.0, 0.0);
    for seed in 0..32 {
        let fight = json!({
            "setup": {"day": 5, "speed": 2, "player": setup["tower"],
                "opponent": {"type": "tower", "tower": setup["rival"]}},
            "random": {"from": "seed", "seed": seed},
        });
        let trace = run(&fight, |r| FIGHT.run(r)).unwrap();
        wins += f64::from(u8::from(trace["winner"] == "player"));
        let hp = |side: &str| trace[side]["hp"].as_f64().unwrap().max(0.0);
        lead += hp("player") - hp("opponent");
    }
    assert_eq!(score["win_rate"], json!(wins / 32.0));
    assert!((score["hp_lead"].as_f64().unwrap() - lead / 32.0).abs() < 1e-6);
    let notes = result["notes"].as_array().unwrap();
    assert!(
        notes
            .iter()
            .all(|note| note["part"]["id"] == 7 || note["side"] == "player")
    );
    assert_eq!(result["current"]["items"][0]["id"], 7);
}

#[test]
fn compared_blocks_lead_to_the_result_of_finish() {
    let mut setup = with_rival();
    // Short fights.
    setup["rival"]["max_hp"] = json!(150);
    let candidates = score(&setup, 0, 100).unwrap()["candidates"].clone();
    let compare = |offset: u32, count: u32| {
        let block = json!({"offset": offset, "count": count});
        let request = json!({"setup": setup, "candidates": candidates, "block": block});
        run(&request, |r| PLACER.compare(r))
    };
    let first = compare(0, 10).unwrap();
    let finalists = first["finalists"].as_u64().unwrap() as u32;
    assert_eq!(finalists, 13);
    let rest = compare(10, 100).unwrap();
    let blocks = [first, rest].map(|block| block["compared"].as_array().unwrap().clone());
    let compared = blocks.concat();
    assert_eq!(compared.len(), finalists as usize);
    let total = |c: &Value| c["score"].as_f64().unwrap();
    // The first one wins a tie.
    let best = compared
        .iter()
        .rev()
        .max_by(|a, b| total(a).total_cmp(&total(b)));
    let short = finish(&setup, &json!([best.unwrap()])).unwrap();
    assert_eq!(short, finish(&setup, &candidates).unwrap());
    assert_eq!(compare(finalists, 5).unwrap()["compared"], json!([]));
    assert_eq!(compare(0, 0), Err(OutOfRange));
}

#[test]
fn rival_and_speed_are_checked() {
    let mut wrong = with_rival();
    wrong["speed"] = json!(3);
    assert_eq!(score(&wrong, 0, 1), Err(OutOfRange));
    wrong = with_rival();
    wrong["rival"]["slots"][0]["item"]["item"] = json!("nothing");
    assert_eq!(score(&wrong, 0, 1), Err(UnknownProduct));
}
