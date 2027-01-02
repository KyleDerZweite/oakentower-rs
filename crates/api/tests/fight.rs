//! Fights through the API, compared with the engine and with recorded fights.

mod common;

use common::{CATALOG, FIGHT, run, typed};
use oakentower_api::fight::{FightBatchRequest, FightRequest, FightSetup, Opponent, Winner};
use oakentower_api::{RandomInput, Tower};
use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, CombatResult, SimConfig, observation_to_fight_record};
use oakentower_records::{
    FightObservation, InitialState, Observed, OutcomeWinner, PrngSnapshot, SlotSnapshot,
};
use oakentower_rng::Well512;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static ITEMS: LazyLock<TypedItemCatalog> =
    LazyLock::new(|| TypedItemCatalog::from_catalog(&CATALOG).unwrap());

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures() -> Vec<PathBuf> {
    let list = |kind| std::fs::read_dir(root().join("data/fixtures").join(kind)).unwrap();
    let mut paths: Vec<_> = ["combat", "oak"]
        .into_iter()
        .flat_map(list)
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    assert!(paths.len() > 100);
    paths
}

fn recorded(path: &Path) -> InitialState {
    let observation = FightObservation::from_path(path).unwrap();
    let record = observation_to_fight_record(&observation, Some(&ITEMS)).unwrap();
    record.initial
}

/// A stream that both the API and the engine can start with.
fn random(initial: &mut InitialState, seed: u32) -> RandomInput {
    let (words, cursor) = Well512::seeded(seed).snapshot();
    initial.prng = PrngSnapshot {
        words: Observed::Observed(words),
        cursor: Observed::Observed(cursor as u8),
        saved_seed: Observed::Unavailable,
    };
    RandomInput::State {
        words,
        cursor: cursor as u8,
    }
}

fn setup(initial: &InitialState) -> FightSetup {
    let tower = |board| Tower::from_board(board).unwrap();
    FightSetup {
        day: initial.day.into_option().unwrap(),
        player: tower(&initial.player),
        opponent: if initial.is_oak() {
            Opponent::Oak {}
        } else {
            Opponent::Tower {
                tower: Box::new(tower(&initial.opponent)),
            }
        },
        speed: initial.speedup,
        fps: initial.room_speed,
        packs: initial.packs.clone().unwrap_or(Vec::new()),
        duos: false,
        extra_copies: Vec::new(),
        disabled_quirks: Vec::new(),
    }
}

/// Compares every number of a fight with the engine and returns the engine's result.
fn assert_same(name: &str, mut initial: InitialState, seed: u32) -> CombatResult {
    let request = FightRequest {
        random: random(&mut initial, seed),
        setup: setup(&initial),
    };
    // Through JSON, like a consumer.
    let request: FightRequest = typed(serde_json::to_value(&request).unwrap());
    let trace = FIGHT.run(&request).unwrap();
    // Both take the items Wild Magic can create from the packs of the fight.
    let engine = CombatEngine::from_recorded(&initial, Some(&ITEMS), SimConfig::default()).unwrap();
    let (result, summary) = engine.run_with_summary();

    let end = &result.outcome;
    let winner = match end.winner.into_option().unwrap() {
        OutcomeWinner::Player => Winner::Player,
        OutcomeWinner::Opponent => Winner::Opponent,
        OutcomeWinner::Draw => Winner::Draw,
    };
    assert_eq!(trace.winner, winner, "{name}");
    assert_eq!(Some(trace.ticks), end.final_tick.into_option(), "{name}");
    let (words, cursor) = result.random.snapshot();
    assert_eq!(trace.random.words, words, "{name}");
    assert_eq!(usize::from(trace.random.cursor), cursor, "{name}");
    let sides = [
        (
            &trace.player,
            &summary.player,
            &initial.player,
            [end.player_hp, end.player_shield],
        ),
        (
            &trace.opponent,
            &summary.opponent,
            &initial.opponent,
            [end.opponent_hp, end.opponent_shield],
        ),
    ];
    for (side, summary, board, vitals) in sides {
        assert_eq!([side.hp, side.shield].map(Observed::Observed), vitals);
        let totals = &side.totals;
        assert_eq!(totals.damage, summary.total_damage(), "{name}");
        assert_eq!(totals.max_hp_gain, summary.max_hp_gain, "{name}");
        assert_eq!(totals.gold_gain, summary.gold_gain, "{name}");
        assert_eq!(totals.items.len(), board.items.len(), "{name}");
        for item in &totals.items {
            let mut sources = summary.damage_by_source.iter();
            let source = sources.find(|s| s.instance_id == item.id).unwrap();
            // The engine names the item that Wild Magic made of it, the API the one of the request.
            let mut items = board.items.iter();
            let placed = items.find(|placed| placed.instance_id == item.id).unwrap();
            assert_eq!(placed.slug, item.item, "{name}");
            let damage = item.damage;
            let channels = [
                damage.direct,
                damage.bleed,
                damage.burn,
                damage.poison,
                damage.shock,
            ];
            assert_eq!(
                channels,
                [
                    source.direct,
                    source.bleed,
                    source.burn,
                    source.poison,
                    source.shock
                ],
                "{name}"
            );
            let mut gains = summary.permanent_gains.iter();
            let gain = gains.find(|g| g.instance_id == item.id);
            // Only an item that Wild Magic replaced has none.
            assert!(gain.is_some() || *source.slug != item.item, "{name}");
            let gain = gain.map_or_else(Default::default, |gain| gain.delta);
            assert_eq!(item.gains.damage, gain.damage, "{name}");
            assert_eq!(item.gains.cooldown, gain.cooldown, "{name}");
        }
    }

    // The changes describe the whole course: every tick has the values of the last change.
    let mut changes = trace.vitals.iter().peekable();
    let mut now = None;
    for sample in &result.ticks {
        now = changes.next_if(|v| v.tick == sample.tick).or(now);
        let now = now.unwrap();
        for (ours, theirs) in [(now.player, sample.player), (now.opponent, sample.opponent)] {
            let ours = [
                ours.hp,
                ours.max_hp,
                ours.shield,
                ours.bleed,
                ours.burn,
                ours.poison,
                ours.shock,
            ];
            let theirs = theirs.fields().map(|(_, value)| value);
            assert_eq!(
                ours.map(Observed::Observed),
                theirs,
                "{name} {}",
                sample.tick
            );
        }
    }
    assert!(changes.next().is_none());
    // Only the random state at the start is not an event.
    assert_eq!(trace.events.len() + 1, result.events.len(), "{name}");
    result
}

#[test]
fn recorded_fights_run_exactly_like_in_the_engine() {
    let all = fixtures();
    let oak = all
        .iter()
        .filter(|path| path.to_string_lossy().contains("/oak/"));
    let pvp = all
        .iter()
        .filter(|path| path.to_string_lossy().contains("/combat/"));
    for path in oak.step_by(5).chain(pvp.step_by(12)) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert_same(&name, recorded(path), 3);
    }
}

#[test]
fn every_recorded_tower_fits_into_the_input() {
    for path in fixtures() {
        let initial = recorded(&path);
        let setup = setup(&initial);
        let request = json!({"setup": setup});
        assert_eq!(
            serde_json::from_value::<FightSetup>(request["setup"].clone()).unwrap(),
            setup
        );
        let support = run(&request, |r| FIGHT.support(r));
        assert!(support.is_ok(), "{}: {support:?}", path.display());
    }
}

/// Fills everything a fight record of a tower can hold and the simulator reads.
#[test]
fn values_only_a_recorder_knows_act_like_in_the_engine() {
    let path = fixtures()
        .into_iter()
        .find(|path| path.ends_with("fight_100.json"))
        .unwrap();
    let mut initial = recorded(&path);
    initial.packs = Observed::Observed(vec!["dark".into(), "moon".into()]);
    for (board, x) in [
        (&mut initial.player, 170.0),
        (&mut initial.opponent, 1070.0),
    ] {
        board.hp = board.max_hp - 7.5;
        board.shield = 33.0;
        board.shock_damage = Observed::Observed(41.0);
        board.level = Observed::Observed(9);
        board.slots = (0..6)
            .map(|index| SlotSnapshot {
                index,
                slot_kind: Observed::Observed(if index == 0 { "poison" } else { "damage" }.into()),
                stat: Observed::Observed(4.0),
                position: Observed::Unavailable,
            })
            .collect();
        for item in &mut board.items {
            item.cooldown = 2.3;
            item.base_cooldown = 2.7;
            item.position = Observed::Observed((x, 300.0 + f64::from(item.slot_index)));
            item.granted_tags = Observed::Observed(vec!["Moon".into(), "Bow".into()]);
            for (key, value) in [
                ("lifesteal", 1.0),
                ("price", 31.0),
                ("stacks", 5.0),
                ("ranged", 1.0),
                ("projectile_speed", 6.0),
                ("projectile_scale", 1.5),
                ("activation_priority", f64::from(9 - item.slot_index)),
                ("has_start_of_combat", 1.0),
                ("charges", 2.0),
                ("max_charges", 3.0),
            ] {
                item.set_stat(key, value);
            }
        }
    }
    let changed = assert_same("changed", initial, 5);
    let plain = assert_same("plain", recorded(&path), 5);
    assert_ne!(changed.outcome, plain.outcome);
}

fn duel() -> Value {
    json!({
        "day": 7,
        "player": {
            "max_hp": 900,
            "slots": [
                {"kind": "poison", "item": {"id": 1, "item": "bone_club", "star": 1}},
                {},
                {"item": {"id": 2, "item": "amethyst_bow", "stats": {"crit": 40}}},
            ],
        },
        "opponent": {"type": "tower", "tower": {
            "max_hp": 900,
            "slots": [
                {"item": {"id": 1, "item": "bone_club", "star": 1, "stats": {"crit": 30}}},
                {"kind": "burn", "item": {"id": 2, "item": "hunters_tome"}},
            ],
        }},
    })
}

fn batch(setup: &Value, seed: u32, offset: u32, count: u32) -> Value {
    let block = json!({"seed": seed, "offset": offset, "count": count});
    run(&json!({"setup": setup, "block": block}), |r| FIGHT.batch(r)).unwrap()
}

/// Adds two results like a consumer: numbers are summed, lists of samples joined.
fn merge(a: &Value, b: &Value) -> Value {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_u64(), y.as_u64()) {
            (Some(x), Some(y)) => json!(x + y),
            _ => json!(x.as_f64().unwrap() + y.as_f64().unwrap()),
        },
        (Value::Object(x), Value::Object(y)) => {
            let fields = x.iter().map(|(key, value)| {
                let merged = match key.as_str() {
                    "id" | "item" => value.clone(),
                    "samples" => [value, &y[key]]
                        .into_iter()
                        .flat_map(|list| list.as_array().unwrap().clone())
                        .collect(),
                    _ => merge(value, &y[key]),
                };
                (key.clone(), merged)
            });
            Value::Object(fields.collect())
        }
        (Value::Array(x), Value::Array(y)) => x.iter().zip(y).map(|(x, y)| merge(x, y)).collect(),
        _ => panic!("cannot add {a} and {b}"),
    }
}

#[test]
fn seed_independent_batch_matches_single_fights_at_each_offset() {
    let mut setup = duel();
    setup["player"]["slots"] = json!([{"item":{"id":1,"item":"bone_club","star":1}}]);
    setup["opponent"]["tower"]["slots"] = json!([{"item":{"id":1,"item":"bone_club"}}]);
    let singles = (7..11)
        .map(|offset| batch(&setup, 91, offset, 1))
        .reduce(|a, b| merge(&a, &b))
        .unwrap();
    assert_eq!(batch(&setup, 91, 7, 4), singles);
}

#[test]
fn blocks_add_up_to_one_large_block() {
    // Burn and Poison of several items are shared out in fractions.
    let shared = fixtures()
        .into_iter()
        .find(|p| p.ends_with("fight_100.json"))
        .unwrap();
    let recorded = serde_json::to_value(setup(&recorded(&shared))).unwrap();
    for setup in [duel(), recorded] {
        let whole = batch(&setup, 9, 100, 60);
        let blocks = [
            batch(&setup, 9, 100, 1),
            batch(&setup, 9, 101, 42),
            batch(&setup, 9, 143, 17),
        ];
        assert_eq!(merge(&merge(&blocks[0], &blocks[1]), &blocks[2]), whole);
        let sum = ["wins", "losses", "draws"].map(|field| whole[field].as_u64().unwrap());
        assert_eq!(sum.iter().sum::<u64>(), 60);
    }
}

#[test]
fn a_sample_is_the_trace_with_its_index() {
    let tally = batch(&duel(), 9, 20, 12);
    let hp: BTreeSet<_> = (0..12)
        .map(|i| tally["samples"][i]["player"]["hp"].to_string())
        .collect();
    assert!(hp.len() > 3, "Crits make a difference");
    for sample in tally["samples"].as_array().unwrap() {
        let random = json!({"from": "seed", "seed": 9, "index": sample["index"]});
        let trace = run(&json!({"setup": duel(), "random": random}), |r| {
            FIGHT.run(r)
        })
        .unwrap();
        for field in ["winner", "ticks"] {
            assert_eq!(trace[field], sample[field]);
        }
        for side in ["player", "opponent"] {
            for field in ["hp", "shield", "damage"] {
                assert_eq!(trace[side][field], sample[side][field]);
            }
        }
    }
}

#[test]
fn sums_match_the_samples() {
    let request: FightBatchRequest =
        typed(json!({"setup": duel(), "block": {"seed": 1, "count": 50}}));
    let tally = FIGHT.batch(&request).unwrap();
    let damage: f64 = tally
        .samples
        .iter()
        .map(|sample| sample.player.damage)
        .sum();
    assert!((tally.player.totals.damage - damage).abs() < 50.0 / 1024.0);
    let net: f64 = tally.samples.iter().map(|sample| sample.opponent.hp).sum();
    assert!((tally.opponent.hp_left - tally.opponent.overkill - net).abs() < 100.0 / 1024.0);
}

/// Poison ticks on the opponent at the start of the fight, caused by one slow item.
fn stacks_applied(player: &Value) -> f64 {
    let setup = json!({"day": 4, "player": player, "opponent": {"type": "tower", "tower": {"max_hp": 5000}}});
    let random = json!({"from": "seed", "seed": 1});
    let trace = run(&json!({"setup": setup, "random": random}), |r| FIGHT.run(r)).unwrap();
    let events = trace["events"].as_array().unwrap().clone();
    let applied = |event: &&Value| event["type"] == "debuff_applied" && event["debuff"] == "poison";
    let first = events.iter().find(applied);
    first.map_or(0.0, |event| event["stacks"].as_f64().unwrap())
}

#[test]
fn the_simulator_adds_the_slot_bonus_to_the_item_stats() {
    let tower = |slot: Value| {
        let mut slot = slot;
        slot["item"] = json!({"id": 1, "item": "bone_club", "stats": {"poison": 10}});
        json!({"max_hp": 5000, "slots": [slot]})
    };
    assert_eq!(stacks_applied(&tower(json!({}))), 10.0);
    assert_eq!(stacks_applied(&tower(json!({"kind": "poison"}))), 13.0);
    assert_eq!(
        stacks_applied(&tower(json!({"kind": "poison", "value": 7}))),
        17.0
    );
}

#[test]
fn the_oak_shows_its_damage_as_overkill() {
    let mut setup = duel();
    setup["opponent"] = json!({"type": "oak"});
    let tally = batch(&setup, 1, 0, 5);
    assert_eq!(
        (&tally["wins"], &tally["opponent"]["hp_left"]),
        (&json!(5), &json!(0.0))
    );
    let overkill = tally["opponent"]["overkill"].as_f64().unwrap();
    assert!(overkill >= tally["player"]["damage"].as_f64().unwrap());
    assert_eq!(tally["opponent"]["items"], json!([]));
}

#[test]
fn a_disabled_quirk_changes_the_fight() {
    let mut setup = duel();
    setup["speed"] = json!(2);
    let before = batch(&setup, 1, 0, 3);
    setup["disabled_quirks"] = json!(["timers_truncate_to_frames", "projectile_speed_ignores_2x"]);
    assert_ne!(before, batch(&setup, 1, 0, 3));
}

#[test]
fn support_names_gaps_and_open_points() {
    let item =
        |id: u64, item: &str, star: u8| json!({"item": {"id": id, "item": item, "star": star}});
    let mut frog = item(4, "bone_club", 0);
    frog["kind"] = json!("frog");
    let knife = json!({"max_hp": 100, "slots": [item(1, "moon_knife", 3)]});
    let mut setup = json!({
        "day": 5,
        "player": {
            "max_hp": 100,
            "encounters": [{"id": "blacksmith1", "day": 6}],
            "slots": [
                item(1, "wild_magic", 0), item(2, "midas_goblet", 0), item(3, "piggy_bank", 0), frog,
                item(5, "rainbow_rod", 0),
            ],
        },
        "opponent": {"type": "tower", "tower": knife},
    });
    let support = |setup: &Value| run(&json!({"setup": setup}), |r| FIGHT.support(r)).unwrap();
    let find = |support: &Value, side: &str, name: &str, coverage: &str| {
        let notes = support["notes"].as_array().unwrap().clone();
        notes.into_iter().find(|note| {
            let part = &note["part"];
            let named = ["item", "kind", "id"]
                .iter()
                .any(|key| part[key] == json!(name));
            named && note["side"] == side && note["coverage"] == coverage
        })
    };
    let first = support(&setup);
    assert_eq!(first["complete"], false);
    for (name, coverage) in [
        ("wild_magic", "missing_input"),
        ("midas_goblet", "missing_input"),
        ("blacksmith1", "missing_input"),
        ("piggy_bank", "out_of_combat"),
        ("rainbow_rod", "unconfirmed"),
    ] {
        assert!(find(&first, "player", name, coverage).is_some(), "{name}");
    }
    assert!(find(&first, "player", "frog", "unsupported").is_none());
    let detail = find(&first, "player", "rainbow_rod", "unconfirmed").unwrap();
    assert!(detail["detail"].is_string());
    let magic = find(&first, "player", "wild_magic", "missing_input").unwrap();
    assert_eq!(magic["missing"], "packs");
    setup["packs"] = json!(["arcane"]);
    let known = support(&setup);
    assert!(find(&known, "player", "wild_magic", "missing_input").is_none());
    assert!(find(&known, "player", "wild_magic", "unconfirmed").is_some());
    let knife = find(&first, "opponent", "moon_knife", "missing_input").unwrap();
    assert_eq!(knife["missing"], "level");

    // The game takes the level of the player for both sides.
    setup["opponent"]["tower"]["level"] = json!(9);
    assert!(find(&support(&setup), "opponent", "moon_knife", "missing_input").is_some());
    setup["player"]["level"] = json!(9);
    assert!(find(&support(&setup), "opponent", "moon_knife", "missing_input").is_none());

    setup["player"]["start_shield"] = json!(10);
    setup["player"]["slots"] = json!([item(1, "bone_club", 0)]);
    assert_eq!(support(&setup)["complete"], true);
}

#[test]
fn wild_magic_creates_items_of_the_run() {
    let slot = |id: u64, item: &str| json!({"item": {"id": id, "item": item, "star": 0}});
    let mut setup = duel();
    setup["player"]["slots"] = json!([slot(1, "wild_magic"), slot(2, "bone_club")]);
    let without = batch(&setup, 1, 0, 5);
    setup["packs"] = json!(["arcane", "dark"]);
    let solo = batch(&setup, 1, 0, 5);
    assert_ne!(solo, without);
    assert_eq!(solo, batch(&setup, 1, 0, 5));
    setup["duos"] = json!(true);
    assert_ne!(batch(&setup, 1, 0, 5), solo);
    setup["duos"] = json!(false);
    setup["extra_copies"] = json!([{"item": "goblet", "count": 200}]);
    assert_ne!(batch(&setup, 1, 0, 5), solo);
}

/// Counts the recorded fights with each item and slot. `UPDATE_GOLDEN=1` writes the file.
#[test]
fn recorded_fights_are_counted() {
    let mut items: BTreeMap<String, [u32; 4]> = BTreeMap::new();
    let mut slots: BTreeMap<String, u32> = BTreeMap::new();
    for path in fixtures() {
        let initial = recorded_board_parts(&path);
        for (item, star) in initial.0 {
            items.entry(item).or_default()[usize::from(star)] += 1;
        }
        for slot in initial.1 {
            *slots.entry(slot).or_default() += 1;
        }
    }
    let lines = |entries: Vec<String>| entries.join(",\n    ");
    let items = items
        .iter()
        .map(|(id, n)| format!("{}: {}", json!(id), json!(n)));
    let slots = slots.iter().map(|(id, n)| format!("{}: {n}", json!(id)));
    let text = format!(
        "{{\n  \"items\": {{\n    {}\n  }},\n  \"slots\": {{\n    {}\n  }}\n}}\n",
        lines(items.collect()),
        lines(slots.collect())
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fight/recorded.json");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert!(
        std::fs::read_to_string(&path).unwrap() == text,
        "run with UPDATE_GOLDEN=1"
    );
}

/// Items with their star and the kinds of slots with an item, each once per fight.
fn recorded_board_parts(path: &Path) -> (BTreeSet<(String, u8)>, BTreeSet<String>) {
    let initial = recorded(path);
    let boards = [&initial.player, &initial.opponent];
    let mut parts = (BTreeSet::new(), BTreeSet::new());
    for board in boards {
        for item in &board.items {
            parts.0.insert((item.slug.clone(), item.tier - 1));
            let slot = board
                .slots
                .iter()
                .find(|slot| slot.index == item.slot_index);
            if let Some(Observed::Observed(kind)) = slot.map(|slot| &slot.slot_kind) {
                parts.1.insert(kind.clone());
            }
        }
    }
    parts
}

#[test]
fn frame_rate_sets_the_ticks_of_a_second() {
    let tower = json!({"max_hp": 100, "slots": []});
    let request = |fps: u32| -> FightRequest {
        typed(json!({
            "setup": {"day": 1, "player": tower, "opponent": {"type": "oak"}, "fps": fps},
            "random": {"from": "seed", "seed": 0},
        }))
    };
    let seconds = |fps| f64::from(FIGHT.run(&request(fps)).unwrap().ticks) / f64::from(fps);
    assert!((seconds(60) - seconds(90)).abs() < 1.0);
    let error = FIGHT.run(&request(75)).unwrap_err();
    assert_eq!(error.code, oakentower_api::ErrorCode::OutOfRange);
}
