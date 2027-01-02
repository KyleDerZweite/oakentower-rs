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

#[test]
fn high_max_hp_build_codes_round_trip_and_respect_safe_integer_limit() {
    const REPORTED_MAX_HP: f64 = 1_000_000_000_001_240.0;
    const MAX_SAFE_HP: f64 = 9_007_199_254_740_991.0;
    const OVER_LIMIT_HP: f64 = 9_007_199_254_740_992.0;

    for (max_hp, heavy_armor, expected_shield) in [
        (REPORTED_MAX_HP, false, 0.0),
        (REPORTED_MAX_HP, true, (REPORTED_MAX_HP / 10.0).ceil()),
        (MAX_SAFE_HP, false, 0.0),
        (MAX_SAFE_HP, true, (MAX_SAFE_HP / 10.0).ceil()),
    ] {
        let encounters = if heavy_armor {
            json!([{"id": "blacksmith1", "day": 6}])
        } else {
            json!([])
        };
        let tower = json!({
            "max_hp": max_hp,
            "encounters": encounters,
            "slots": [
                {"item": {"id": 1, "item": "dusk_shield", "star": 3}},
                {"item": {"id": 2, "item": "executioner", "star": 3}},
            ],
        });
        let encoded = encode(&tower, &json!({})).unwrap();
        let decoded = decode(encoded["code"].as_str().unwrap());
        assert_eq!(decoded["tower"]["max_hp"].as_f64(), Some(max_hp));
        assert_eq!(decoded["tower"]["hp"].as_f64(), Some(max_hp));
        assert_eq!(
            decoded["tower"]["start_shield"].as_f64(),
            Some(expected_shield)
        );

        let setup = json!({
            "day": 9,
            "speed": 2,
            "player": decoded["tower"],
            "opponent": {"type": "tower", "tower": {"max_hp": max_hp}},
        });
        let trace = run(
            &json!({"setup": setup, "random": {"from": "seed", "seed": 7}}),
            |r| FIGHT.run(r),
        )
        .unwrap();
        assert_eq!(trace["winner"], "player");
        assert!(trace["ticks"].as_u64().unwrap() < 7_200);
        assert!(trace["player"]["hp"].as_f64().unwrap().is_finite());
        assert!(trace["player"]["shield"].as_f64().unwrap().is_finite());
        assert!(trace["opponent"]["hp"].as_f64().unwrap().is_finite());

        let batch = run(
            &json!({"setup": setup, "block": {"seed": 7, "offset": 0, "count": 4}}),
            |r| FIGHT.batch(r),
        )
        .unwrap();
        assert_eq!(batch["fights"], 4);
        assert_eq!(batch["wins"], 4);
        assert!(batch["player"]["hp_left"].as_f64().unwrap().is_finite());
    }

    // At 1x speed, the 120-second tick limit stops Sudden Death below ~1e15, ending in a draw
    // with finite remaining HP.
    let draw_setup = json!({
        "day": 9,
        "speed": 1,
        "player": {"max_hp": REPORTED_MAX_HP},
        "opponent": {"type": "tower", "tower": {"max_hp": REPORTED_MAX_HP}},
    });
    let draw_trace = run(
        &json!({"setup": draw_setup, "random": {"from": "seed", "seed": 7}}),
        |r| FIGHT.run(r),
    )
    .unwrap();
    assert_eq!(draw_trace["winner"], "draw");
    assert_eq!(draw_trace["ticks"], 7_200);
    assert!(draw_trace["player"]["hp"].as_f64().unwrap().is_finite());

    assert_eq!(
        encode(&json!({"max_hp": OVER_LIMIT_HP}), &json!({})),
        Err(OutOfRange)
    );

    // A build code with max_hp above Number.MAX_SAFE_INTEGER decodes in oakentower-build
    // but must be rejected by API tower validation.
    let over_limit_build = oakentower_build::Build {
        max_hp: OVER_LIMIT_HP,
        level: None,
        shock_damage: None,
        run: oakentower_build::RunStats::default(),
        items: Default::default(),
        slots: Default::default(),
        choices: Default::default(),
    };
    let over_limit_code = oakentower_build::encode(
        &over_limit_build,
        oakentower_build::CodeDate {
            year: 2026,
            month: 12,
            day: 27,
        },
    )
    .unwrap();
    assert_eq!(
        run(&json!({"code": over_limit_code}), |r| BUILD_CODE.decode(r)),
        Err(OutOfRange)
    );
}
