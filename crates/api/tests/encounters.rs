//! Encounters without a run.

mod common;

use common::{ENCOUNTERS, RUN, run, tolerance};
use oakentower_api::ErrorCode::{self, *};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn options(player: Value) -> Result<Value, ErrorCode> {
    run(&json!({"player": player}), |r| ENCOUNTERS.options(r))
}

fn choose(
    player: Value,
    encounter: &str,
    option: usize,
    target: Value,
) -> Result<Value, ErrorCode> {
    let request = json!({
        "player": player, "encounter": encounter, "option": option, "target": target,
        "random": {"from": "seed", "seed": 3},
    });
    run(&request, |r| ENCOUNTERS.choose(r))
}

fn ids(day: &Value) -> Vec<&str> {
    let encounters = day["encounters"].as_array().unwrap().iter();
    encounters.map(|e| e["id"].as_str().unwrap()).collect()
}

#[test]
fn a_day_lists_what_it_can_offer() {
    let none = options(json!({"day": 5})).unwrap();
    assert_eq!(
        none,
        json!({"offered": 0, "encounters": [], "fountain": null})
    );
    let priest = options(json!({"day": 3})).unwrap();
    assert_eq!(
        (ids(&priest), &priest["encounters"][0]["chance"]),
        (vec!["priest"], &json!(1.0))
    );

    let day = options(json!({"day": 4})).unwrap();
    assert_eq!((day["offered"].as_u64(), ids(&day).len()), (Some(2), 8));
    assert_eq!(day["encounters"][0]["chance"], 0.25);
    let more = options(json!({"day": 4, "rules": ["third_encounter_option"]})).unwrap();
    assert_eq!(more["offered"], 3);

    let fountain = options(json!({"day": 14})).unwrap();
    assert_eq!(fountain["fountain"]["id"], "holy_water");
    assert!(ids(&options(json!({"day": 18})).unwrap()).is_empty());
    let dealer = options(json!({"day": 18, "shady_dealer": true})).unwrap();
    assert_eq!(ids(&dealer), ["shady_dealer"]);

    assert_eq!(
        ids(&options(json!({"day": 9, "lives": 0})).unwrap()),
        ["miriel"]
    );
    let late = options(json!({"day": 9, "lives": 1, "revived": true})).unwrap();
    assert_eq!(ids(&late), ["cleric"]);
}

#[test]
fn options_name_cost_targets_and_what_is_not_simulated() {
    let items = json!([{"id": 1, "item": "hook"}, {"id": 2, "item": "hook", "star": 2}]);
    let day = options(json!({"day": 9, "gold": 20, "items": items})).unwrap();
    let option = |id: &str, option: usize| {
        let mut encounters = day["encounters"].as_array().unwrap().iter();
        encounters.find(|e| e["id"] == id).unwrap()["options"][option].clone()
    };
    let upgrade = option("alderos", 0);
    assert_eq!(
        (&upgrade["cost"], &upgrade["possible"]),
        (&json!(25), &json!(false))
    );
    assert_eq!(option("celestia", 1)["targets"], json!([2]));
    assert_eq!(option("kingmidas", 1)["cost"], 20);
    assert_eq!(option("carmen", 0)["targets"], Value::Null);

    let day = options(json!({"day": 18, "shady_dealer": true})).unwrap();
    let trade = &day["encounters"][0]["options"][1]["unsupported"];
    assert_eq!(*trade, json!(["rating"]));
    let items = json!([{"id": 4, "item": "hook"}]);
    let fruit = choose(json!({"items": items}), "katya", 1, json!(4)).unwrap();
    assert_eq!(fruit["unsupported"], json!(["side_event"]));
    assert_eq!(fruit["changes"]["pending"], json!([{"type": "fruit_game"}]));
}

#[test]
fn a_choice_returns_the_changes() {
    // 1000 max HP and 85% more.
    let priest = choose(
        json!({"day": 3, "gold": 5, "max_hp": 1000}),
        "priest",
        0,
        json!(null),
    );
    let priest = priest.unwrap();
    assert_eq!(
        priest["changes"]["values"],
        json!({"gold": {"before": 5, "after": 15}, "max_hp": {"before": 1000, "after": 1850}})
    );
    assert_eq!(priest["phase"], json!({"type": "shop"}));

    let pirate = choose(json!({"day": 4}), "pirate", 0, json!(null)).unwrap();
    let gained = pirate["changes"]["items_gained"].as_array().unwrap();
    assert_eq!((gained.len(), &gained[0]["item"]), (1, &json!("hook")));

    // The gained copy keeps its ID and uses up the owned ones.
    let owned = json!([{"id": 1, "item": "hook"}, {"id": 2, "item": "hook"}]);
    let merged = choose(json!({"day": 4, "items": owned}), "pirate", 0, json!(null)).unwrap();
    assert_eq!(merged["changes"]["items_lost"], json!([1, 2]));
    assert_eq!(merged["changes"]["items_gained"][0]["star"], 1);

    let wish = json!({"day": 9, "items": [{"id": 7, "item": "hook", "star": 2}]});
    let wish = choose(wish, "celestia", 1, json!(7)).unwrap();
    assert_eq!(wish["changes"]["items_changed"][0]["wished"], true);
    assert_eq!(wish["changes"]["values"], json!({}));

    // Mr. Spook promises items that this version does not give.
    let nothing = choose(json!({}), "mr_spook", 1, json!(null)).unwrap();
    assert_eq!(nothing["changes"]["values"], json!({}));
    assert_eq!(nothing["changes"]["items_gained"], json!([]));
}

#[test]
fn blessings_are_a_second_choice() {
    let midas = choose(json!({"day": 9, "gold": 30}), "kingmidas", 1, json!(null)).unwrap();
    assert_eq!(midas["changes"]["values"]["gold"]["after"], 10);
    assert_eq!(midas["phase"]["type"], "blessing");
    let offered = midas["phase"]["offered"].as_array().unwrap();
    assert_eq!(offered.len(), 2);
    let mut random = midas["random"].clone();
    random["from"] = json!("state");
    let bless = |index: Value| {
        let request = json!({"player": midas["player"], "blessing": index, "random": random});
        run(&request, |r| ENCOUNTERS.choose_blessing(r))
    };
    assert_eq!(bless(offered[0].clone()).unwrap()["phase"]["type"], "shop");
    assert_eq!(bless(json!(10)), Err(NoSuchOption));
}

#[test]
fn drawn_encounters_match_their_chance() {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    let samples = 1500;
    for index in 0..samples {
        let request = json!({
            "player": {"day": 6}, "random": {"from": "seed", "seed": 1, "index": index},
        });
        let drawn = run(&request, |r| ENCOUNTERS.draw(r)).unwrap();
        let ids = drawn["encounters"].as_array().unwrap();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        for id in ids {
            *counts.entry(id.as_str().unwrap().to_owned()).or_default() += 1;
        }
    }
    assert_eq!(counts.len(), 8);
    for (id, count) in counts {
        let share = f64::from(count) / f64::from(samples);
        assert!(
            (share - 0.25).abs() < tolerance(0.25, samples),
            "{id}: {share}"
        );
    }
}

#[test]
fn a_run_gives_the_same_result() {
    let start = json!({"packs": ["dark"], "random": {"from": "seed", "seed": 3}});
    let mut saved = run(&start, |r| RUN.start(r)).unwrap()["saved"].clone();
    saved["state"]["player"]["day"] = json!(6);
    for (encounter, option) in [
        ("elder", 1),
        ("sage", 1),
        ("chronomancer", 0),
        ("enchanter", 0),
    ] {
        saved["state"]["phase"] = json!({"type": "encounter", "offered": ["priest", encounter]});
        let action = json!({"type": "choose_option", "encounter": 1, "option": option});
        let step = json!({"saved": saved, "action": action});
        let step = run(&step, |r| RUN.apply(r)).unwrap()["saved"].clone();
        let mut random = saved["random"].clone();
        random["from"] = json!("state");
        let request = json!({
            "player": saved["state"]["player"], "encounter": encounter, "option": option,
            "random": random,
        });
        let alone = run(&request, |r| ENCOUNTERS.choose(r)).unwrap();
        assert_eq!(alone["player"], step["state"]["player"]);
        assert_eq!(alone["random"], step["random"]);
        saved = step;
    }
}

#[test]
fn wrong_input_has_stable_codes() {
    let one = json!([{"id": 1, "item": "hook"}]);
    let cases = [
        (json!({}), "fish", 0, json!(null), UnknownEncounter),
        (json!({}), "priest", 2, json!(null), NoSuchOption),
        (
            json!({"items": one}),
            "celestia",
            1,
            json!(null),
            TargetNeeded,
        ),
        (
            json!({"items": one}),
            "celestia",
            1,
            json!(1),
            InvalidTarget,
        ),
        (json!({"items": one}), "celestia", 1, json!(5), UnknownItem),
        (
            json!({"gold": 1}),
            "kingmidas",
            1,
            json!(null),
            NotEnoughGold,
        ),
        (json!({"colour": 1}), "priest", 0, json!(null), InvalidInput),
        (json!({"day": 0}), "priest", 0, json!(null), OutOfRange),
        (
            json!({"packs": ["fish"]}),
            "priest",
            0,
            json!(null),
            UnknownPack,
        ),
        (
            json!({"items": [{"id": 1, "item": "fish"}]}),
            "priest",
            0,
            json!(null),
            UnknownProduct,
        ),
    ];
    for (player, encounter, option, target, code) in cases {
        let result = choose(player.clone(), encounter, option, target);
        assert_eq!(result, Err(code), "{encounter} {player}");
    }
}
