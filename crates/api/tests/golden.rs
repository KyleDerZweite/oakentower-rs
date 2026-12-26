//! One recorded exchange per module. A difference means that saved states, shared links or
//! consumers may break. If that is intended, raise the schema of the module where needed and run
//! the test with `UPDATE_GOLDEN=1`.

mod common;

use common::{FIGHT, LOOT, PLACER, SHOP, run, version};
use oakentower_api::health;
use serde_json::{Value, json};
use std::path::Path;

const VERSION: &str = "<GAME_VERSION>";

fn check(module: &str, exchange: &Value) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{module}.json"));
    let mut text = serde_json::to_string_pretty(exchange).unwrap() + "\n";
    // Only a changed rule should change the files, not every new game version.
    text = text.replace(version(), VERSION);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let golden = std::fs::read_to_string(&path).expect("golden file");
    assert!(golden == text, "{} differs", path.display());
}

#[test]
fn shop() {
    let start = json!({
        "setup": {
            "level": 4, "day": 8, "packs": ["dark", "moon"], "luck": 3, "gold": 120,
            "owned": [{"item": "hook", "star": 1}],
            "credits": {"lucky": 1},
        },
        "random": {"from": "seed", "seed": 7},
    });
    let started = run(&start, |r| SHOP.start(r)).unwrap();
    let apply = json!({"saved": started["saved"], "action": {"type": "reroll"}});
    let applied = run(&apply, |r| SHOP.apply(r)).unwrap();
    let chances = json!({"setup": start["setup"]});
    let chances_result = run(&chances, |r| SHOP.chances(r)).unwrap();
    let prices = json!({"saved": applied["saved"]});
    assert_eq!(run(&prices, |r| SHOP.prices(r)).unwrap(), applied["prices"]);
    check(
        "shop",
        &json!([
            {"entry": "start", "request": start, "result": started},
            {"entry": "apply", "request": apply, "result": applied},
            {"entry": "chances", "request": chances, "result": chances_result},
        ]),
    );
}

#[test]
fn loot() {
    let container = json!({"kind": "present", "id": "red_present"});
    let setup = json!({"packs": ["dark", "moon"]});
    let open = json!({
        "container": container, "setup": setup, "random": {"from": "seed", "seed": 7},
    });
    let opened = run(&open, |r| LOOT.open(r)).unwrap();
    let next = json!({"saved": opened["saved"], "container": {"kind": "chest", "id": "essence"}});
    let next_result = run(&next, |r| LOOT.open_next(r)).unwrap();
    let chances = json!({"container": container, "setup": setup});
    let chances_result = run(&chances, |r| LOOT.chances(r)).unwrap();
    let batch = json!({
        "container": container, "setup": setup, "block": {"seed": 7, "offset": 0, "count": 100},
    });
    let tally = run(&batch, |r| LOOT.batch(r)).unwrap();
    check(
        "loot",
        &json!([
            {"entry": "open", "request": open, "result": opened},
            {"entry": "open_next", "request": next, "result": next_result},
            {"entry": "chances", "request": chances, "result": chances_result},
            {"entry": "batch", "request": batch, "result": tally},
        ]),
    );
}

#[test]
fn health() {
    let table = json!({
        "start_max_hp": 500,
        "to_level": 10,
        "rewards": [
            {"type": "percent", "level": 2, "percent": 85},
            {"type": "add", "level": 5, "amount": 2500},
        ],
    });
    let result = run(&table, health::table).unwrap();
    check(
        "health",
        &json!([{"entry": "table", "request": table, "result": result}]),
    );
}

#[test]
fn fight() {
    let setup = json!({
        "day": 5,
        "player": {
            "max_hp": 150, "start_shield": 10, "level": 4, "perks": ["perk4", "perk6"],
            "slots": [
                {"kind": "poison", "item": {"id": 1, "item": "bone_club", "star": 1}},
                {"item": {"id": 2, "item": "amethyst_bow", "stats": {"crit": 50}}},
            ],
        },
        "opponent": {"type": "tower", "tower": {
            "max_hp": 150,
            "slots": [{"kind": "burn", "value": 4, "item": {"id": 1, "item": "hunters_tome"}}],
        }},
    });
    let trace = json!({"setup": setup, "random": {"from": "seed", "seed": 7}});
    let trace_result = run(&trace, |r| FIGHT.run(r)).unwrap();
    let batch = json!({"setup": setup, "block": {"seed": 7, "offset": 0, "count": 3}});
    let tally = run(&batch, |r| FIGHT.batch(r)).unwrap();
    let support = json!({"setup": setup});
    let support_result = run(&support, |r| FIGHT.support(r)).unwrap();
    check(
        "fight",
        &json!([
            {"entry": "run", "request": trace, "result": trace_result},
            {"entry": "batch", "request": batch, "result": tally},
            {"entry": "support", "request": support, "result": support_result},
        ]),
    );
}

#[test]
fn placement() {
    let setup = json!({
        "day": 5,
        "tower": {
            "max_hp": 1000,
            "slots": [{"item": {"id": 1, "item": "bone_club"}}, {"kind": "damage"}],
        },
    });
    let score = json!({"setup": setup, "block": {"offset": 0, "count": 4}});
    let scored = run(&score, |r| PLACER.score(r)).unwrap();
    let finish = json!({"setup": setup, "candidates": scored["candidates"]});
    let finished = run(&finish, |r| PLACER.finish(r)).unwrap();
    check(
        "placement",
        &json!([
            {"entry": "score", "request": score, "result": scored},
            {"entry": "finish", "request": finish, "result": finished},
        ]),
    );
}
