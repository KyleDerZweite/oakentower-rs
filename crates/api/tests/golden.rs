//! One recorded exchange per module. A difference means that saved states, shared links or
//! consumers may break. If that is intended, raise the schema of the module where needed and run
//! the test with `UPDATE_GOLDEN=1`.

mod common;

use common::{BUILD_CODE, ENCOUNTERS, FIGHT, LOOT, PLACER, RUN, SHOP, run, version};
use oakentower_api::{health, progression};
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
fn progression() {
    let start = json!({});
    let start_result = run(&start, progression::start).unwrap();

    let morning = json!({
        "state": {
            "day": 1, "level": 1, "xp": 0, "gold": 55, "income": 45,
            "max_hp": 500, "levels_past_cap": 0, "shock_damage": 0,
        },
        "action": {"type": "next_day", "won": true},
    });
    let morning_result = run(&morning, progression::apply).unwrap();

    let buy_level = json!({
        "state": {
            "day": 2, "level": 1, "xp": 12, "gold": 100, "income": 45,
            "max_hp": 500, "levels_past_cap": 0, "shock_damage": 0,
        },
        "action": {"type": "buy_level"},
    });
    let buy_result = run(&buy_level, progression::apply).unwrap();

    let rewards = json!({
        "state": {
            "day": 2, "level": 2, "xp": 0, "gold": 60, "income": 50,
            "max_hp": 658, "levels_past_cap": 0, "shock_damage": 0,
        },
        "action": {
            "type": "fight_rewards",
            "max_hp": 30.4, "shock_damage": 5.6, "gold": 6.5,
        },
    });
    let rewards_result = run(&rewards, progression::apply).unwrap();

    check(
        "progression",
        &json!([
            {"entry": "start", "request": start, "result": start_result},
            {"entry": "apply", "request": morning, "result": morning_result},
            {"entry": "apply", "request": buy_level, "result": buy_result},
            {"entry": "apply", "request": rewards, "result": rewards_result},
        ]),
    );
}

#[test]
fn encounters() {
    let player = json!({
        "day": 4, "gold": 30, "packs": ["dark"],
        "items": [{"id": 1, "item": "hook"}, {"id": 2, "item": "hook"}],
    });
    let random = json!({"from": "seed", "seed": 7});
    let options = json!({"player": player});
    let options_result = run(&options, |r| ENCOUNTERS.options(r)).unwrap();
    let draw = json!({"player": player, "random": random});
    let drawn = run(&draw, |r| ENCOUNTERS.draw(r)).unwrap();
    let choose = json!({
        "player": player, "encounter": "pirate", "option": 0, "random": random,
    });
    let chosen = run(&choose, |r| ENCOUNTERS.choose(r)).unwrap();
    check(
        "encounters",
        &json!([
            {"entry": "options", "request": options, "result": options_result},
            {"entry": "draw", "request": draw, "result": drawn},
            {"entry": "choose", "request": choose, "result": chosen},
        ]),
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
fn whole_run() {
    let start = json!({
        "packs": ["dark", "moon"], "perk": "perk1", "random": {"from": "seed", "seed": 7},
    });
    let started = run(&start, |r| RUN.start(r)).unwrap();
    let open = json!({"saved": started["saved"], "action": {"type": "open_shop"}});
    let opened = run(&open, |r| RUN.apply(r)).unwrap();
    let legal = json!({"saved": opened["saved"]});
    let actions = run(&legal, |r| RUN.legal_actions(r)).unwrap();
    let shop = run(&legal, |r| RUN.to_shop(r)).unwrap();
    check(
        "run",
        &json!([
            {"entry": "start", "request": start, "result": started},
            {"entry": "apply", "request": open, "result": opened},
            {"entry": "legal_actions", "request": legal, "result": actions},
            {"entry": "to_shop", "request": legal, "result": shop},
        ]),
    );
}

#[test]
fn build_code() {
    let encode = json!({
        "tower": {
            "max_hp": 1200, "level": 4, "shock_damage": 25, "perks": ["perk4"],
            "encounters": [{"id": "priest1", "day": 3}],
            "slots": [
                {"kind": "poison", "item": {
                    "id": 1, "item": "bone_club", "star": 1, "stats": {"damage": 12.5, "price": 6},
                }},
                {},
                {"item": {"id": 2, "item": "whetstone"}},
            ],
        },
        "run": {"luck": 3, "lives": 9, "trophies": 2},
        "date": {"year": 2026, "month": 12, "day": 27},
    });
    let encoded = run(&encode, |r| BUILD_CODE.encode(r)).unwrap();
    let decode = json!({"code": encoded["code"]});
    let decoded = run(&decode, |r| BUILD_CODE.decode(r)).unwrap();
    check(
        "build_code",
        &json!([
            {"entry": "encode", "request": encode, "result": encoded},
            {"entry": "decode", "request": decode, "result": decoded},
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
    let mut setup = setup;
    setup["speed"] = json!(2);
    setup["rival"] = json!({"max_hp": 900, "slots": [{"item": {"id": 1, "item": "bone_club"}}]});
    let rival = json!({"setup": setup, "candidates": scored["candidates"]});
    let won = run(&rival, |r| PLACER.finish(r)).unwrap();
    let mut compare = rival.clone();
    compare["block"] = json!({"offset": 0, "count": 2});
    let compared = run(&compare, |r| PLACER.compare(r)).unwrap();
    let setup = json!({
        "day": 5,
        "player": {"max_hp": 200, "slots": setup["tower"]["slots"]},
        "opponent": {"type": "oak"},
        "speed": 2,
    });
    let oak_score = json!({"setup": setup, "block": {"offset": 0, "count": 4}});
    let oak_scored = run(&oak_score, |r| PLACER.oak_score(r)).unwrap();
    let oak_finish = json!({"setup": setup, "candidates": oak_scored["candidates"]});
    let oak_finished = run(&oak_finish, |r| PLACER.oak_finish(r)).unwrap();
    let mut oak_compare = oak_finish.clone();
    oak_compare["block"] = json!({"offset": 0, "count": 2});
    let oak_compared = run(&oak_compare, |r| PLACER.oak_compare(r)).unwrap();
    check(
        "placement",
        &json!([
            {"entry": "score", "request": score, "result": scored},
            {"entry": "finish", "request": finish, "result": finished},
            {"entry": "compare", "request": compare, "result": compared},
            {"entry": "finish", "request": rival, "result": won},
            {"entry": "oak_score", "request": oak_score, "result": oak_scored},
            {"entry": "oak_compare", "request": oak_compare, "result": oak_compared},
            {"entry": "oak_finish", "request": oak_finish, "result": oak_finished},
        ]),
    );
}
