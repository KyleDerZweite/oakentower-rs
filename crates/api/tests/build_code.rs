//! Build codes through the API, checked with every code of the repository.

mod common;

use common::{BUILD_CODE, FIGHT, run};
use oakentower_api::ErrorCode::*;
use serde_json::{Value, json};
use std::path::Path;

fn codes() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/build-codes");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|end| end == "json"))
        .collect();
    files.sort();
    let read =
        |path| -> Vec<String> { serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap() };
    let codes: Vec<_> = files.into_iter().flat_map(read).collect();
    assert!(codes.len() >= 4377);
    codes
}

fn decode(code: &str) -> Value {
    run(&json!({"code": code}), |r| BUILD_CODE.decode(r)).unwrap()
}

const DATE: &str = r#"{"year": 2026, "month": 12, "day": 27}"#;

fn encode(tower: &Value, values: &Value) -> Result<Value, oakentower_api::ErrorCode> {
    let date: Value = serde_json::from_str(DATE).unwrap();
    let request = json!({"tower": tower, "run": values, "date": date});
    run(&request, |r| BUILD_CODE.encode(r))
}

#[test]
fn every_code_gives_the_same_tower_after_a_round_trip() {
    for code in codes() {
        let decoded = decode(&code);
        let written = encode(&decoded["tower"], &decoded["run"]).unwrap();
        assert_eq!(decode(written["code"].as_str().unwrap()), decoded);
    }
}

#[test]
fn the_estimated_day_is_null_if_no_day_fits() {
    let tower = json!({"max_hp": 500, "perks": ["perk4"]});
    let estimate = |values: Value| {
        let code = encode(&tower, &values).unwrap();
        decode(code["code"].as_str().unwrap())["estimated_day"].clone()
    };
    assert_eq!(estimate(json!({})), 1);
    assert_eq!(estimate(json!({"trophies": 1})), 2);
    // The encounter of day 3 is missing.
    assert_eq!(estimate(json!({"trophies": 5})), Value::Null);
}

#[test]
fn a_decoded_tower_can_fight() {
    for code in codes().iter().step_by(20) {
        let tower = &decode(code)["tower"];
        // The day of the fight decides the bonus of a slot.
        let slots = tower["slots"].as_array().unwrap();
        assert!(slots.iter().all(|slot| slot.get("value").is_none()));
        let setup = json!({"day": 9, "player": tower, "opponent": {"type": "oak"}});
        let request = json!({"setup": setup, "random": {"from": "seed", "seed": 7}});
        run(&request, |r| FIGHT.run(r)).unwrap();
    }
}

#[test]
fn warnings_count_slots_from_zero() {
    let tower = json!({"max_hp": 500, "slots": [{}, {"item": {"id": 9, "item": "whetstone"}}]});
    let code = encode(&tower, &json!({})).unwrap();
    let decoded = decode(code["code"].as_str().unwrap());
    let warnings = decoded["warnings"].as_array().unwrap();
    let counter = warnings.iter().find(|w| w["code"] == "missing_counter");
    assert_eq!(counter.unwrap()["slot"], 1);
    // Left out run values are those of a new run.
    assert_eq!(decoded["run"]["lives"], 10);
}

#[test]
fn errors_have_stable_codes() {
    let code = &codes()[0];
    let cut = &code[code.len() / 2..];
    for (text, expected) in [
        ("hello", NotABuildCode),
        ("", NotABuildCode),
        (cut, DamagedBuildCode),
        (&"A".repeat(70_000), BuildCodeTooLarge),
    ] {
        let result = run(&json!({"code": text}), |r| BUILD_CODE.decode(r));
        assert_eq!(result, Err(expected));
    }

    let item = |id: &str| json!([{"item": {"id": 1, "item": id}}]);
    for (tower, expected) in [
        (json!({"max_hp": 0}), OutOfRange),
        (
            json!({"max_hp": 5, "slots": item("nothing")}),
            UnknownProduct,
        ),
        (
            json!({"max_hp": 5, "slots": item("midas_goblet")}),
            MissingBlessing,
        ),
        (
            json!({"max_hp": 5, "perks": ["perk1", "perk4"]}),
            UnclearDay,
        ),
        (
            json!({"max_hp": 5, "encounters": [{"id": "priest1"}]}),
            UnclearDay,
        ),
    ] {
        assert_eq!(encode(&tower, &json!({})), Err(expected), "{tower}");
    }
    let request = json!({"tower": {"max_hp": 5}, "date": {"year": 2026, "month": 13, "day": 1}});
    assert_eq!(run(&request, |r| BUILD_CODE.encode(r)), Err(OutOfRange));
}
