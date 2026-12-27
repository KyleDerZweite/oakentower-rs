mod common;

use common::{CATALOG, FIGHT, run, version};
use oakentower_api::static_rules::static_rules;
use serde_json::{Value, json};

fn rules() -> Value {
    serde_json::to_value(static_rules(&CATALOG).unwrap()).unwrap()
}

fn find(list: &Value, id: &str) -> Value {
    let mut entries = list.as_array().unwrap().iter();
    entries.find(|entry| entry["id"] == id).unwrap().clone()
}

#[test]
fn the_numbers_are_those_of_the_simulators() {
    let rules = rules();
    assert_eq!(rules["game_version"], version());
    assert_eq!(
        rules["shop_odds"][2],
        json!({"level": 3, "common": 54, "rare": 35, "epic": 10, "legendary": 1})
    );
    assert_eq!(rules["shop_odds"].as_array().unwrap().len(), 7);
    let days = rules["luck"]["days"].as_array().unwrap();
    assert_eq!(days[0], json!({"day": 3, "gain": 1, "total": 1}));
    assert_eq!(days.last().unwrap()["total"], 15);

    let poison = find(&rules["slots"], "poison");
    assert_eq!(poison["values"][1], json!({"from_day": 4, "value": 3.0}));
    assert_eq!(find(&rules["slots"], "night")["values"], json!([]));
    assert_eq!(find(&rules["slots"], "frog")["support"], "unsupported");

    let goblet = &find(&rules["items"], "midas_goblet")["stars"][0];
    assert_eq!(
        (&goblet["support"], &goblet["needs"]),
        (&json!("simulated"), &json!("price"))
    );
    let magic = &find(&rules["items"], "wild_magic")["stars"][0];
    assert_eq!(
        (&magic["support"], &magic["needs"]),
        (&json!("simulated"), &json!("packs"))
    );
    assert_eq!(
        find(&rules["items"], "bone_club")["stars"][0]["support"],
        "no_ability"
    );
    let modules = rules["modules"].as_array().unwrap();
    let names: Vec<_> = modules.iter().map(|module| &module["module"]).collect();
    assert_eq!(
        names,
        [
            "shop",
            "loot",
            "health",
            "fight",
            "placement",
            "encounters",
            "run",
            "build_code"
        ]
    );
    assert!(
        modules
            .iter()
            .all(|module| !module["rules"].as_array().unwrap().is_empty())
    );
}

/// The static table and the check of a tower come from the same rules.
#[test]
fn quirks_and_support_match_the_fight_module() {
    let rules = rules();
    let quirks: Vec<_> = rules["quirks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["id"].clone())
        .collect();
    assert!(quirks.len() > 20);
    for item in rules["items"].as_array().unwrap() {
        for star in item["stars"].as_array().unwrap() {
            let tower = json!({"max_hp": 1, "slots": [
                {"item": {"id": 1, "item": item["id"], "star": star["star"]}},
            ]});
            let setup = json!({
                "day": 1, "player": tower, "opponent": {"type": "oak"}, "disabled_quirks": quirks,
            });
            let support = run(&json!({"setup": setup}), |r| FIGHT.support(r)).unwrap();
            let covered = star["support"] != "unsupported" && star["needs"].is_null();
            assert_eq!(support["complete"], covered, "{} {star}", item["id"]);
        }
    }
}

#[test]
fn the_text_never_changes_between_runs() {
    let text = || serde_json::to_string(&static_rules(&CATALOG).unwrap()).unwrap();
    assert_eq!(text(), text());
}
