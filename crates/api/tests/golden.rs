//! One recorded exchange per module. A difference means that saved states, shared links or
//! consumers may break. If that is intended, raise the schema of the module where needed and run
//! the test with `UPDATE_GOLDEN=1`.

mod common;

use common::{LOOT, SHOP, run, version};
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
