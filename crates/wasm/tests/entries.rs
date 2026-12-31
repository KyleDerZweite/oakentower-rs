//! The bindings against the golden files of the API, so both give the same bytes.

use oakentower_catalog::Catalog;
use oakentower_wasm::{Simulator, game_version};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::LazyLock;

static SIMULATOR: LazyLock<Simulator> =
    LazyLock::new(|| Simulator::new(&Catalog::load_default().unwrap().to_bundle()).unwrap());

fn error(result: Result<String, String>) -> Value {
    serde_json::from_str::<Value>(&result.unwrap_err()).unwrap()["code"].clone()
}

#[test]
fn every_golden_exchange_runs_through_the_bindings() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../api/tests/golden");
    let mut entries = 0;
    for file in std::fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        let module = path.file_stem().unwrap().to_str().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text.replace("<GAME_VERSION>", &game_version());
        let exchanges: Vec<Value> = serde_json::from_str(&text).unwrap();
        for exchange in exchanges {
            let entry = format!("{module}.{}", exchange["entry"].as_str().unwrap());
            let result = SIMULATOR.call(&entry, &exchange["request"].to_string());
            let result: Value = serde_json::from_str(&result.expect(&entry)).unwrap();
            assert_eq!(result, exchange["result"], "{entry}");
            entries += 1;
        }
    }
    assert!(entries >= 20, "{entries}");
}

/// An entry point without a golden exchange still has to be reachable.
#[test]
fn every_entry_point_is_known() {
    for entry in [
        "shop.start",
        "shop.apply",
        "shop.prices",
        "shop.chances",
        "shop.search",
        "shop.plan",
        "loot.open",
        "loot.open_next",
        "loot.chances",
        "loot.batch",
        "health.table",
        "progression.start",
        "progression.apply",
        "encounters.options",
        "encounters.draw",
        "encounters.choose",
        "encounters.choose_blessing",
        "run.start",
        "run.legal_actions",
        "run.apply",
        "run.tower",
        "run.to_shop",
        "run.from_shop",
        "run.return_shop",
        "fight.run",
        "fight.batch",
        "fight.support",
        "placement.score",
        "placement.compare",
        "placement.finish",
        "placement.oak_score",
        "placement.oak_compare",
        "placement.oak_finish",
        "build_code.decode",
        "build_code.encode",
    ] {
        let failed = SIMULATOR
            .call(entry, r#"{"unknown field": 1}"#)
            .unwrap_err();
        assert!(!failed.contains("unknown entry point"), "{entry}");
    }
}

#[test]
fn errors_are_json() {
    assert_eq!(error(SIMULATOR.call("shop.sell", "{}")), "invalid_input");
    assert_eq!(error(SIMULATOR.call("shop.start", "{")), "invalid_input");
    let code = json!({"code": "hello"}).to_string();
    assert_eq!(
        error(SIMULATOR.call("build_code.decode", &code)),
        "not_a_build_code"
    );
    assert_eq!(
        error(Simulator::new("{}").map(|_| String::new())),
        "invalid_catalog"
    );
}

#[test]
fn static_rules_have_every_module() {
    let rules: Value = serde_json::from_str(&SIMULATOR.static_rules().unwrap()).unwrap();
    assert_eq!(rules["game_version"], game_version());
    assert_eq!(rules["modules"].as_array().unwrap().len(), 8);
}
