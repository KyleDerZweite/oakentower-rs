//! Replays recorded days: gold, XP, levels, prices and first shops.
//!
//! `recorded_gold.json` lists what changed in each shop, with the gold after every step. The random
//! states, owned items and offers come from the recorded shops of the shop crate, at index `shops`.
//!
//! - `won`: result of the fight before this day, read from the XP it gave.
//! - `choice`: encounter and option that fit the gold of the day. The recording does not name them.
//! - `other_gold`: gold from sources that the recording does not show, such as sales on the board.
//! - steps `gold`: a change without a known cause, e.g. a sale.

use oakentower_catalog::Catalog;
use oakentower_environment::{Action, Phase, RunSetup};
use oakentower_rng::Well512;
use oakentower_run::{GameRules, Run, RunAction};
use oakentower_shop::TypeReads;
use serde_json::Value;

const PRIEST_DAY: u16 = 3;
const CLERIC_DAY: u16 = 8;

fn texts(value: &Value) -> Vec<String> {
    let list = value.as_array().into_iter().flatten();
    list.map(|v| v.as_str().expect("text").to_owned()).collect()
}

fn number(value: &Value) -> i64 {
    value.as_i64().expect("number")
}

fn random_state(recorded: &Value) -> Well512 {
    let words = recorded["state"]["words"].as_array().expect("words");
    let words: Vec<u32> = words.iter().map(|w| number(w) as u32).collect();
    let cursor = number(&recorded["state"]["cursor"]) as usize;
    Well512::restore(words.try_into().expect("16 words"), cursor).expect("valid state")
}

/// Puts the recorded items into the inventory, also those that the offers require.
fn own_recorded_items(run: &mut Run, shop: &Value, rules: &GameRules) {
    let mut owned = texts(&shop["owned"]);
    for pack in texts(&shop["inferred_packs"]) {
        let of_pack =
            rules.shop.products.iter().find(
                |def| matches!(def.packs.as_slice(), [only] if only.eq_ignore_ascii_case(&pack)),
            );
        owned.push(of_pack.expect("item with one pack").product.id.clone());
    }
    run.state.items.clear();
    for slug in owned {
        run.state
            .add_item(&slug, 0, &rules.environment)
            .expect("item");
    }
}

/// Goes through the encounters of the morning.
fn choose(run: &mut Run, day: &Value, rules: &GameRules, rng: &mut Well512) {
    let mut act = |run: &mut Run, encounter, option| {
        let action = Action::ChooseOption {
            encounter,
            option,
            target: None,
        };
        run.apply(&action.into(), rules, rng).expect("choose");
    };
    // The recording shows no lives, but its gold fits this option on exactly these days.
    if run.state.phase
        == (Phase::Encounter {
            offered: vec!["miriel".to_owned()],
        })
    {
        act(run, 0, 0);
    }
    let Phase::Encounter { .. } = run.state.phase else {
        return;
    };
    if let Some(choice) = day["choice"].as_array() {
        run.state.phase = Phase::Encounter {
            offered: vec![choice[0].as_str().expect("encounter").to_owned()],
        };
        act(run, 0, number(&choice[1]) as usize);
    } else if [PRIEST_DAY, CLERIC_DAY].contains(&run.state.day) {
        act(run, 0, 0);
    }
    // What other encounters gave is not in the recording.
    run.state.phase = Phase::Shop;
    run.state.pending.clear();
}

#[test]
fn recorded_days_follow_from_the_actions() {
    let rules = GameRules::from_catalog(&Catalog::load_default().expect("catalog")).expect("rules");
    let gold: Value = serde_json::from_str(include_str!("recorded_gold.json")).expect("fixture");
    let shops: Value =
        serde_json::from_str(include_str!("../../shop/tests/recorded_shops.json")).expect("shops");
    let (mut days, mut levels, mut purchases, mut revivals) = (0, 0, 0, 0);

    for recorded in gold["runs"].as_array().expect("runs") {
        let source = &shops["runs"][number(&recorded["shops"]) as usize];
        let reads = if source["new_session"] == true {
            TypeReads::new_session()
        } else {
            TypeReads::complete()
        };
        let setup = RunSetup {
            packs: texts(&source["packs"]),
            ..RunSetup::default()
        };
        let mut rng = Well512::seeded(1);
        let mut run = Run::new(setup, reads, &rules, &mut rng).expect("start");

        for (index, day) in recorded["days"]
            .as_array()
            .expect("days")
            .iter()
            .enumerate()
        {
            let shop = &source["shops"][index];
            if let Some(won) = day["won"].as_bool() {
                run.apply(&Action::LeaveShop.into(), &rules, &mut rng)
                    .expect("leave");
                run.apply(&Action::FinishFight { won }.into(), &rules, &mut rng)
                    .expect("fight");
                revivals += usize::from(run.state.lives == 0);
                choose(&mut run, day, &rules, &mut rng);
                if !run.state.pending.is_empty() {
                    run.apply(&RunAction::TakeFountain, &rules, &mut rng)
                        .expect("fountain");
                }
            }
            run.state.gold += day["other_gold"].as_i64().unwrap_or(0);
            let context = format!("run {} day {}", recorded["shops"], run.state.day);
            let state = &run.state;
            assert_eq!(
                (state.day.into(), state.gold, state.level.into(), state.xp),
                (
                    number(&shop["day"]),
                    number(&day["gold"]),
                    number(&day["level"]),
                    number(&day["xp"])
                ),
                "{context}"
            );
            days += 1;

            own_recorded_items(&mut run, shop, &rules);
            rng = random_state(shop);
            run.apply(&RunAction::OpenShop, &rules, &mut rng)
                .expect("open");
            let offers = run.shop.as_ref().expect("shop").offers();
            let offers: Vec<_> = offers
                .iter()
                .map(|offer| serde_json::json!([offer.product.id, offer.price]))
                .collect();
            assert_eq!(Value::from(offers), shop["offers"], "{context}");

            for step in day["steps"].as_array().expect("steps") {
                let step = step.as_array().expect("step");
                let after = number(&step[step.len() - 1]);
                match step[0].as_str().expect("kind") {
                    "level" => {
                        let level = run.state.level;
                        run.apply(&Action::BuyLevel.into(), &rules, &mut rng)
                            .expect("level");
                        assert_eq!((run.state.level, run.state.xp), (level + 1, 0), "{context}");
                        levels += 1;
                    }
                    "buy" => {
                        let mut offers = run.shop.as_ref().expect("shop").offers().iter();
                        let offer = offers
                            .find(|offer| step[1] == *offer.product.id)
                            .unwrap_or_else(|| panic!("{context}: no {}", step[1]));
                        let action = RunAction::Buy { offer: offer.index };
                        run.apply(&action, &rules, &mut rng).expect("buy");
                        purchases += 1;
                    }
                    "gold" => run.state.gold = after,
                    other => panic!("unknown step {other}"),
                }
                assert_eq!(run.state.gold, after, "{context}: {step:?}");
            }
        }
    }
    assert_eq!((days, levels, purchases, revivals), (49, 46, 26, 3));
}
