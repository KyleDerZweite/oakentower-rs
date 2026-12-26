//! Whole runs through JSON, saved states and the exchange with the shop module.

mod common;

use common::{FIGHT, RUN, SHOP, run};
use oakentower_api::ErrorCode::{self, *};
use oakentower_api::run::{ApplyRequest, RunAction, RunState, RunStep};
use oakentower_api::{Saved, Tower};
use oakentower_catalog::Catalog;
use oakentower_combat::SimConfig;
use oakentower_environment::{Phase, RunSetup};
use oakentower_records::{BoardSnapshot, ItemSnapshot};
use oakentower_rng::Well512;
use oakentower_run::{FightResult, GameRules, Run as Simulator, RunAction as Step};
use oakentower_shop::TypeReads;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const PACKS: [&str; 8] = [
    "arcane", "dark", "dragon", "elven", "flame", "goblin", "moon", "vampire",
];

fn start(seed: u32, perk: &str) -> Value {
    let request = json!({
        "packs": PACKS, "perk": perk, "new_session": true,
        "random": {"from": "seed", "seed": seed},
    });
    run(&request, |r| RUN.start(r)).unwrap()["saved"].clone()
}

fn act(saved: &Value, action: Value) -> Result<Value, ErrorCode> {
    let request = json!({"saved": saved, "action": action});
    run(&request, |r| RUN.apply(r)).map(|step| step["saved"].clone())
}

fn legal(saved: &Value) -> Vec<Value> {
    let result = run(&json!({"saved": saved}), |r| RUN.legal_actions(r)).unwrap();
    result["actions"].as_array().unwrap().clone()
}

/// Goes from a new run to its first open shop.
fn first_shop(seed: u32) -> Value {
    act(&start(seed, "perk1"), json!({"type": "open_shop"})).unwrap()
}

fn settle(won: bool) -> Value {
    json!({"type": "settle_fight", "result": {"won": won}})
}

/// Next action of a simple player who tries all kinds of actions.
fn pick(saved: &Value, actions: &[Value], step: usize) -> Value {
    let state = &saved["state"];
    if state["phase"]["type"] == "fight" {
        return settle(!step.is_multiple_of(3));
    }
    let gold = state["player"]["gold"].as_i64().unwrap();
    let rank = |action: &Value| match action["type"].as_str().unwrap() {
        "take_offer" | "take_fountain" | "take_reward" | "take_potion" => 0,
        "open_potion_shop" | "leave_potion_shop" => 1,
        "finish_fruit_game" => 1,
        "spin_wheel" if gold > 60 => 1,
        "leave_wheel" => 2,
        "choose_option" | "choose_blessing" => 2,
        "open_shop" => 3,
        "open" | "use" => 4,
        "place" => {
            let mut items = state["player"]["items"].as_array().unwrap().iter();
            let item = items.find(|item| item["id"] == action["item"]).unwrap();
            let slots = state["player"]["items"].as_array().unwrap().iter();
            let free = slots.clone().all(|item| item["slot"] != action["slot"]);
            if item["slot"].is_null() && free {
                5
            } else {
                99
            }
        }
        "set_frozen" if action["frozen"] == true && step.is_multiple_of(7) => 6,
        "buy" => 7,
        "buy_level" if step.is_multiple_of(2) => 8,
        "reroll" if gold > 15 => 9,
        "leave_shop" => 10,
        _ => 99,
    };
    let best = actions.iter().map(rank).min().expect("a legal action");
    assert!(best < 99, "stuck in {}", state["phase"]);
    let mut best: Vec<_> = actions
        .iter()
        .filter(|action| rank(action) == best)
        .collect();
    best.swap_remove(step % best.len()).clone()
}

#[test]
fn a_run_from_json_goes_on_like_an_uninterrupted_one() {
    let rules = &GameRules::from_catalog(&Catalog::load_default().unwrap()).unwrap();
    let perks = ["perk1", "perk12", "perk23", "perk31", "perk4", "perk28"];
    let seen: BTreeSet<String> = std::thread::scope(|scope| {
        let runs = (0..).zip(perks);
        let runs: Vec<_> = runs
            .map(|(seed, perk)| scope.spawn(move || play_both(seed, perk, rules)))
            .collect();
        runs.into_iter()
            .flat_map(|run| run.join().unwrap())
            .collect()
    });
    for kind in [
        "choose_option",
        "take_reward",
        "use",
        "place",
        "set_frozen",
        "reroll",
        "buy_level",
    ] {
        assert!(seen.contains(kind), "{kind} never happened: {seen:?}");
    }
}

/// Plays the same run through JSON and with the simulator alone, which never touches a saved state.
/// Compares both after every step and returns the kinds of actions.
fn play_both(seed: u32, perk: &str, rules: &GameRules) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut saved = start(seed, perk);
    let (words, cursor) = stream(seed);
    let mut rng = Well512::restore(words, cursor.into()).unwrap();
    let setup = RunSetup {
        packs: PACKS.map(str::to_owned).to_vec(),
        perk: Some(perk.to_owned()),
        ..RunSetup::default()
    };
    let mut whole = Simulator::new(setup, TypeReads::new_session(), rules, &mut rng).unwrap();
    for step in 0..260 {
        let (actions, own) = (legal(&saved), whole.legal_actions(rules));
        assert_same(&saved, &whole, &rng);
        assert_eq!(actions.len(), own.len());
        if matches!(whole.state.phase, Phase::Over(_)) {
            break;
        }
        let action = pick(&saved, &actions, step);
        seen.insert(action["type"].as_str().unwrap().to_owned());
        // The lists have the same order.
        let next = match actions.iter().position(|other| *other == action) {
            Some(place) => own[place].clone(),
            None => {
                assert_eq!(action["type"], "settle_fight");
                assert_same_fight(&saved, &whole, &rng, rules);
                Step::SettleFight(FightResult::without_gains(action["result"]["won"] == true))
            }
        };
        whole.apply(&next, rules, &mut rng).unwrap();
        saved = act(&saved, action).unwrap();
    }
    seen
}

/// The fight module gets the same fight from the saved run as the simulator from its own.
fn assert_same_fight(saved: &Value, whole: &Simulator, rng: &Well512, rules: &GameRules) {
    let hp = 150.0 * f64::from(whole.state.day);
    let opponent = BoardSnapshot {
        hp,
        max_hp: hp,
        items: vec![ItemSnapshot {
            instance_id: 1000,
            slug: "stake".to_owned(),
            tier: 1,
            cooldown: 4.0,
            base_cooldown: 4.0,
            damage: 30.0,
            ..ItemSnapshot::default()
        }],
        ..BoardSnapshot::default()
    };
    let config = SimConfig::default();
    let mut rng = rng.clone();
    let expected = whole
        .simulate_fight(&opponent, rules, config, &mut rng)
        .unwrap();

    let entry = run(&json!({"saved": saved}), |r| RUN.tower(r)).unwrap();
    let mut random = entry["random"].clone();
    random["from"] = json!("state");
    let request = json!({
        "setup": {
            "day": entry["day"], "packs": entry["packs"], "player": entry["tower"],
            "opponent": {"type": "tower", "tower": Tower::from_board(&opponent).unwrap()},
        },
        "random": random,
    });
    let trace = run(&request, |r| FIGHT.run(r)).unwrap();
    assert_eq!(trace["winner"] == "player", expected.result.won);
    assert_eq!(
        trace["player"]["hp"].as_f64(),
        expected.outcome.player_hp.into_option()
    );
    let gains = &expected.result.gains;
    assert_eq!(
        trace["player"]["max_hp_gain"].as_f64(),
        Some(gains.max_hp_gain)
    );
    for item in trace["player"]["items"].as_array().unwrap() {
        let mut own = gains.permanent_gains.iter();
        let own = own.find(|gain| item["id"] == gain.instance_id).unwrap();
        assert_eq!(item["gains"]["damage"].as_f64(), Some(own.delta.damage));
    }
}

/// State of sample 0 of a seed.
fn stream(seed: u32) -> ([u32; 16], u8) {
    let request = json!({
        "player": {"day": 1}, "random": {"from": "seed", "seed": seed},
    });
    // Day 1 draws nothing.
    let drawn = run(&request, |r| common::ENCOUNTERS.draw(r)).unwrap();
    let words = serde_json::from_value(drawn["random"]["words"].clone()).unwrap();
    (words, drawn["random"]["cursor"].as_u64().unwrap() as u8)
}

fn assert_same(saved: &Value, run: &Simulator, rng: &Well512) {
    let (words, cursor) = rng.snapshot();
    assert_eq!(saved["random"], json!({"words": words, "cursor": cursor}));
    let (state, player) = (&run.state, &saved["state"]["player"]);
    let numbers = [
        ("day", i64::from(state.day)),
        ("level", state.level.into()),
        ("xp", state.xp),
        ("gold", state.gold),
        ("max_hp", state.max_hp),
        ("luck", state.luck),
        ("lives", state.lives.into()),
        ("next_id", state.next_id as i64),
    ];
    for (name, value) in numbers {
        assert_eq!(player[name], value, "{name} on day {}", state.day);
    }
    let items = player["items"].as_array().unwrap();
    assert_eq!(items.len(), state.items.len());
    for (item, owned) in items.iter().zip(&state.items) {
        let stats = &owned.state.stats;
        assert_eq!(item["item"], owned.state.slug);
        assert_eq!(item["stats"]["damage"].as_f64(), Some(stats.damage));
        assert_eq!(item["stats"]["cooldown"].as_f64(), Some(stats.cooldown));
        assert_eq!(item["stats"]["cost"].as_f64(), Some(stats.cost));
    }
    let offers = saved["state"]["shop"]["offers"].as_array();
    let offers = offers.into_iter().flatten().map(|o| &o["product"]["id"]);
    let own = run.shop.iter().flat_map(|shop| shop.offers());
    assert!(offers.eq(own.map(|offer| offer.product.id.as_str())));
}

#[test]
fn typed_states_survive_json_unchanged() {
    let mut saved = start(9, "perk1");
    for step in 0..80 {
        let typed: Saved<RunState> = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap(), saved);
        let action = pick(&saved, &legal(&saved), step);
        let kept: RunStep = RUN
            .apply(&ApplyRequest {
                saved: typed,
                action: serde_json::from_value::<RunAction>(action.clone()).unwrap(),
            })
            .unwrap();
        saved = act(&saved, action).unwrap();
        assert_eq!(serde_json::to_value(&kept.saved).unwrap(), saved);
    }
}

#[test]
fn a_backpack_item_stays_in_the_epic_pool() {
    let mut saved = first_shop(1);
    saved["state"]["player"]["pending"] = json!([{"type": "reward", "reward": {
        "offers": [{"kind": "item", "id": "pan"}], "joins_pool": true,
    }}]);
    let saved = act(&saved, json!({"type": "take_reward", "choice": 0})).unwrap();
    let copies = &saved["state"]["player"]["extra_copies"];
    assert_eq!(
        *copies,
        json!([{"item": "pan", "count": 1, "pool": "Epic"}])
    );
    // The shop module sees the same pool.
    let shop = run(&json!({"saved": saved}), |r| RUN.to_shop(r)).unwrap();
    let chances = json!({"setup": shop["saved"]["state"]["setup"]});
    assert!(run(&chances, |r| SHOP.chances(r)).is_ok());
    act(&saved, json!({"type": "reroll"})).unwrap();
}

#[test]
fn a_fight_result_changes_the_run_once() {
    let mut saved = first_shop(3);
    let offers = saved["state"]["shop"]["offers"].as_array().unwrap().clone();
    let offer = offers
        .iter()
        .find(|o| o["product"]["kind"] == "item")
        .unwrap();
    saved = act(&saved, json!({"type": "buy", "offer": offer["index"]})).unwrap();
    let item = saved["state"]["player"]["items"][0].clone();
    let fight = act(&saved, json!({"type": "leave_shop"})).unwrap();
    assert_eq!(legal(&fight), Vec::<Value>::new());

    let random = json!({"words": (1..17).collect::<Vec<u32>>(), "cursor": 5});
    let result = json!({
        "won": true, "random": random,
        "gains": {"items": [{"item": item["id"], "stats": {"damage": 2.5}}], "max_hp": 40, "gold": 3},
    });
    let next = act(&fight, json!({"type": "settle_fight", "result": result})).unwrap();
    let (before, after) = (&fight["state"]["player"], &next["state"]["player"]);
    assert_eq!(after["trophies"], 1);
    assert_eq!(after["gold"], before["gold"].as_i64().unwrap() + 45 + 3);
    let damage = |item: &Value| item["stats"]["damage"].as_f64().unwrap();
    assert_eq!(damage(&after["items"][0]), damage(&item) + 2.5);
    // Day 2 draws nothing, so the stream goes on where the fight ended.
    assert_eq!(next["random"], random);

    let mut wrong = result.clone();
    wrong["gains"]["items"][0]["item"] = json!(99);
    let wrong = json!({"type": "settle_fight", "result": wrong});
    assert_eq!(act(&fight, wrong), Err(UnknownItem));
    let again = json!({"type": "settle_fight", "result": result});
    assert_eq!(act(&next, again), Err(WrongPhase));
}

/// The words a fight used must not come up again in the next days.
#[test]
fn a_run_goes_on_with_the_random_state_after_the_fight() {
    let mut saved = first_shop(3);
    let offers = saved["state"]["shop"]["offers"].as_array().unwrap().clone();
    let mut items = offers.iter().filter(|o| o["product"]["kind"] == "item");
    let offer = &items.next().unwrap()["index"];
    saved = act(&saved, json!({"type": "buy", "offer": offer})).unwrap();
    let item = &saved["state"]["player"]["items"][0]["id"];
    saved = act(&saved, json!({"type": "place", "item": item, "slot": 0})).unwrap();
    let saved = act(&saved, json!({"type": "leave_shop"})).unwrap();

    let tower = run(&json!({"saved": saved}), |r| RUN.tower(r)).unwrap();
    assert_eq!(tower["random"], saved["random"]);
    let mut random = tower["random"].clone();
    random["from"] = json!("state");
    let setup = json!({
        "day": tower["day"], "packs": tower["packs"], "player": tower["tower"],
        "opponent": {"type": "oak"},
    });
    let trace = run(&json!({"setup": setup, "random": random}), |r| FIGHT.run(r)).unwrap();
    assert_ne!(trace["random"], saved["random"]);

    let result = json!({"won": true, "random": trace["random"]});
    let next = act(&saved, json!({"type": "settle_fight", "result": result})).unwrap();
    // Day 2 draws nothing.
    assert_eq!(next["random"], trace["random"]);
}

#[test]
fn a_shop_goes_into_a_run_and_back() {
    let mut words: Vec<u32> = (100..116).collect();
    words[3] = u32::MAX;
    let request = json!({
        "setup": {
            "level": 5, "day": 9, "packs": ["dark", "moon", "storm"], "luck": 25, "gold": 90,
            "owned": [{"item": "hook", "star": 1}, {"item": "pan"}],
            "extra_copies": [{"item": "treasure_chest", "count": 2}],
            "credits": {"free": 1, "half_price": 1, "lucky": 1, "dragons_hoard": true},
            "modifiers": {
                "eight_offers": true, "flash_sale": true, "salesman": true, "deep_freeze": true,
                "cheaper_rerolls": true, "presents": true, "trick_or_treat": true,
            },
        },
        "new_session": true,
        "random": {"from": "state", "words": words, "cursor": 11},
    });
    let mut shop = run(&request, |r| SHOP.start(r)).unwrap()["saved"].clone();
    let into_run = |shop: &Value| {
        let request = json!({
            "shop": shop, "xp": 8, "income": 65, "max_hp": 4000, "lives": 7, "trophies": 5,
        });
        run(&request, |r| RUN.from_shop(r)).map(|step| step["saved"].clone())
    };
    let to_shop = |saved: &Value| {
        run(&json!({"saved": saved}), |r| RUN.to_shop(r)).map(|shop| shop["saved"].clone())
    };
    let give_back = |saved: &Value, shop: &Value| {
        let request = json!({"saved": saved, "shop": shop});
        run(&request, |r| RUN.return_shop(r)).map(|step| step["saved"].clone())
    };

    let mut saved = into_run(&shop).unwrap();
    assert_eq!(to_shop(&saved).unwrap(), shop);
    assert_eq!(give_back(&saved, &shop).unwrap(), saved);

    // Both modules make the same shops with the same prices from the same random state.
    let freeze_shop = json!({"type": "set_frozen", "index": 3, "frozen": true});
    let freeze_run = json!({"type": "set_frozen", "offer": 3, "frozen": true});
    let reroll = json!({"type": "reroll"});
    let steps = [
        (freeze_shop, freeze_run),
        (reroll.clone(), reroll.clone()),
        (reroll.clone(), reroll.clone()),
        (reroll.clone(), reroll.clone()),
        (reroll.clone(), reroll),
    ];
    let first = saved.clone();
    for (in_shop, in_run) in steps {
        shop = common::apply(&shop, in_shop).unwrap()["saved"].clone();
        saved = act(&saved, in_run).unwrap();
        assert_eq!(to_shop(&saved).unwrap(), shop);
        assert_eq!(give_back(&first, &shop).unwrap(), saved);
    }

    // A purchase belongs into the run.
    let index = shop["state"]["shop"]["offers"][0]["index"].clone();
    let mut rich = shop.clone();
    rich["state"]["setup"]["gold"] = json!(1000);
    assert_eq!(give_back(&saved, &rich), Err(ShopMismatch));
    let rich_run = into_run(&rich).unwrap();
    let bought = common::apply(&rich, json!({"type": "buy", "index": index})).unwrap();
    assert_eq!(give_back(&rich_run, &bought["saved"]), Err(ShopMismatch));
    // The run has rerolled further than this shop.
    assert_eq!(
        give_back(&saved, &to_shop(&first).unwrap()),
        Err(ShopMismatch)
    );

    assert_eq!(to_shop(&start(1, "perk1")), Err(ShopClosed));
    for (gold, code) in [(Value::Null, InvalidState), (json!(1.5), InvalidState)] {
        let mut changed = shop.clone();
        changed["state"]["setup"]["gold"] = gold;
        assert_eq!(into_run(&changed), Err(code));
    }
    assert_eq!(into_run(&saved), Err(WrongModule));
    let mut old = shop.clone();
    old["schema"] = json!(99);
    old["state"]["colour"] = json!(1);
    assert_eq!(into_run(&old), Err(UnsupportedSchema));
    assert_eq!(give_back(&saved, &old), Err(UnsupportedSchema));
}

/// `value` with the place at a JSON pointer replaced or added.
fn with(mut value: Value, path: &str, new: Value) -> Value {
    let (parent, field) = path.rsplit_once('/').unwrap();
    match value.pointer_mut(parent).expect("parent") {
        Value::Array(list) => list[field.parse::<usize>().unwrap()] = new,
        parent => parent[field] = new,
    }
    value
}

#[test]
fn wrong_input_has_stable_codes() {
    let request = json!({"packs": ["dark"], "random": {"from": "seed", "seed": 1}});
    let cases = [
        ("/packs", json!(["fish"]), UnknownPack),
        ("/packs", json!(["dark", "dark"]), DuplicatePack),
        ("/perk", json!("fish"), UnknownPerk),
        ("/random/seed", json!(-1), InvalidInput),
        ("/colour", json!(1), InvalidInput),
    ];
    for (path, value, code) in cases {
        let request = with(request.clone(), path, value);
        assert_eq!(run(&request, |r| RUN.start(r)), Err(code), "{path}");
    }

    let saved = first_shop(2);
    let item = json!({"id": 1, "item": "hook"});
    let cases = [
        ("/module", json!("shop"), WrongModule),
        ("/schema", json!(2), UnsupportedSchema),
        ("/game_version", json!("v0"), UnsupportedGameVersion),
        ("/random/cursor", json!(16), InvalidRandomState),
        ("/random/words", json!(vec![0; 16]), InvalidRandomState),
        ("/state/colour", json!(1), InvalidInput),
        ("/state/phase", json!({"type": "sleep"}), InvalidInput),
        ("/state/phase", json!({"type": "fight"}), InvalidState),
        (
            "/state/phase",
            json!({"type": "encounter", "offered": ["fish"]}),
            UnknownEncounter,
        ),
        ("/state/player/gold", json!(-1), OutOfRange),
        ("/state/player/xp", json!(52), OutOfRange),
        ("/state/player/lives", json!(11), OutOfRange),
        ("/state/player/packs", json!(["fish"]), UnknownPack),
        ("/state/player/perk", json!("fish"), UnknownPerk),
        ("/state/player/rules", json!(["fish"]), InvalidInput),
        ("/state/player/slots/0", json!("fish"), UnknownSlot),
        ("/state/player/slots/0", json!("crit"), InvalidState),
        (
            "/state/player/free_slots",
            json!([0, 0, 1, 2, 3, 4]),
            InvalidState,
        ),
        ("/state/player/items", json!([item]), InvalidState),
        ("/state/player/next_id", json!(0), OutOfRange),
        ("/state/shop/reroll_price", json!(2.5), InvalidState),
        ("/state/shop/offers/0/price", json!(0.5), InvalidState),
        ("/state/shop/offers/0/index", json!(1), InvalidState),
        (
            "/state/frozen",
            json!([{"kind": "item", "id": "fish"}]),
            UnknownProduct,
        ),
        ("/state/known_items", json!(["fish"]), UnknownProduct),
    ];
    for (path, value, code) in cases {
        let changed = with(saved.clone(), path, value.clone());
        let result = act(&changed, json!({"type": "reroll"}));
        assert_eq!(result, Err(code), "{path} = {value}");
    }
    let newer = with(
        with(saved.clone(), "/schema", json!(2)),
        "/state/colour",
        json!(1),
    );
    assert_eq!(
        act(&newer, json!({"type": "reroll"})),
        Err(UnsupportedSchema)
    );

    let cases = [
        (json!({"type": "open_shop"}), ShopOpen),
        (json!({"type": "buy", "offer": 9}), NoSuchOffer),
        (json!({"type": "take_offer", "offer": 0}), NothingPending),
        (json!({"type": "take_reward", "choice": 0}), NoSuchOption),
        (json!({"type": "sell_item", "item": 5}), UnknownItem),
        (json!({"type": "choose_blessing", "choice": 0}), WrongPhase),
        (settle(true), WrongPhase),
        (json!({"type": "reroll", "times": 2}), InvalidInput),
        (json!({"type": "dance"}), InvalidInput),
    ];
    for (action, code) in cases {
        assert_eq!(act(&saved, action.clone()), Err(code), "{action}");
    }
    let poor = with(saved, "/state/player/gold", json!(0));
    assert_eq!(act(&poor, json!({"type": "reroll"})), Err(NotEnoughGold));
    assert_eq!(act(&poor, json!({"type": "buy_xp"})), Err(NotEnoughGold));
}
