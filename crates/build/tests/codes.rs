use oakentower_build::{
    Build, BuildItem, BuildStats, CodeDate, DecodeError, Decoded, ExportError, Warning, decode,
    encode,
};
use oakentower_catalog::{TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{CombatEngine, SimConfig, observation_to_fight_record};
use oakentower_model::{Rotation, SlotKind};
use oakentower_records::{
    BoardSnapshot, FightObservation, InitialState, Observed, PrngSnapshot, RecordedStats,
};
use serde_json::{Value, json};

const DATE: CodeDate = CodeDate {
    year: 2026,
    month: 12,
    day: 26,
};

fn catalog() -> TypedItemCatalog {
    TypedItemCatalog::load_default().expect("items")
}

/// Every code of the repository with its file and position, parsed once per test binary.
fn all_codes() -> &'static [(String, String)] {
    static CODES: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    CODES.get_or_init(|| {
        let dir = resolve_data_dir()
            .unwrap()
            .unwrap()
            .join("data/build-codes");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|end| end == "json"))
            .collect();
        files.sort();
        let mut codes = Vec::new();
        for file in files {
            let list: Vec<String> =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).expect("list of codes");
            let day = file.file_stem().unwrap().to_string_lossy().into_owned();
            codes.extend(
                (0..)
                    .zip(list)
                    .map(|(i, code)| (format!("{day}[{i}]"), code)),
            );
        }
        codes
    })
}

/// Owned copy for tests that iterate the list. The parsed cache is shared.
fn codes() -> Vec<(String, String)> {
    all_codes().to_vec()
}

fn code(label: &str) -> String {
    all_codes()
        .iter()
        .find(|(name, _)| name == label)
        .map(|(_, code)| code.clone())
        .expect(label)
}

fn build(label: &str) -> Build {
    decode(&code(label)).expect(label).build
}

/// A code with this content, which `change` edits. Items and sections are plain objects.
fn edited(label: &str, change: impl FnOnce(&mut Value)) -> String {
    let mut fields = fields(&code(label));
    change(&mut fields);
    let mut raw = fields.to_string().into_bytes();
    raw.extend(b"\0sum?");
    let zlib = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    use base64::Engine;
    let text = base64::engine::general_purpose::STANDARD.encode(zlib);
    text.chars().rev().collect()
}

/// The JSON text in a code.
fn json_text(code: &str) -> String {
    use base64::Engine;
    let text: String = code.chars().rev().collect();
    let zlib = base64::engine::general_purpose::STANDARD.decode(text);
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&zlib.unwrap()).unwrap();
    let json = raw.split(|&b| b == 0).next().unwrap();
    String::from_utf8(json.to_vec()).unwrap()
}

/// The content of a code with its inner JSON unpacked.
fn fields(code: &str) -> Value {
    let mut fields: Value = serde_json::from_str(&json_text(code).replace(".00", "")).unwrap();
    for section in fields.as_object_mut().unwrap().values_mut() {
        *section = serde_json::from_str(section.as_str().unwrap()).unwrap();
    }
    fields
}

#[test]
fn every_code_survives_a_round_trip() {
    let codes = codes();
    assert!(codes.len() >= 4377);
    for (label, code) in &codes {
        let Decoded { build, warnings } = decode(code).expect(label);
        let expected = warnings
            .iter()
            .all(|warning| matches!(warning, Warning::UnconfirmedName { .. }));
        assert!(expected, "{label} {warnings:?}");
        let again = decode(&encode(&build, DATE).expect(label)).expect(label);
        assert_eq!(again.build, build, "{label}");
        assert_eq!(again.warnings, warnings, "{label}");
    }
}

/// The JSON text of a code without the `stats` section.
fn text_without_stats(code: &str) -> String {
    let json = json_text(code);
    let start = json.find("\"stats\":").unwrap();
    let end = start + json[start..].find("}\"").unwrap() + 2;
    // The game writes `1.00` for a value that is not exactly 1.
    (json[..start].to_owned() + &json[end..]).replace(".00", "")
}

/// The order of the fields is not needed to read a code, but it is the one of the game.
#[test]
fn export_writes_the_text_of_copied_codes() {
    for (label, code) in codes().into_iter().filter(|(_, code)| is_copied(code)) {
        let exported = encode(&build_of(&code), DATE).unwrap();
        let (before, after) = (text_without_stats(&code), text_without_stats(&exported));
        assert_eq!(before, after, "{label}");
    }
}

/// The other codes were generated. See the README next to them.
fn is_copied(code: &str) -> bool {
    let stats = &fields(code)["stats"];
    let name = stats["name"].as_str().unwrap_or_default();
    stats["rating"] != "0" || (name != "Build" && !name.starts_with("opp-"))
}

/// Everything but the profile and the date is written exactly as the game wrote it.
#[test]
fn export_writes_the_same_fields() {
    for (label, code) in codes() {
        let mut before = fields(&code);
        let mut after = fields(&encode(&build_of(&code), DATE).expect(&label));
        for fields in [&mut before, &mut after] {
            let stats = fields["stats"].as_object_mut().unwrap();
            for key in [
                "name",
                "avatar",
                "title",
                "towerskin",
                "rank",
                "rating",
                "day",
                "month",
                "year",
            ] {
                assert!(stats.remove(key).is_some(), "{label} {key}");
            }
        }
        assert_eq!(before, after, "{label}");
    }
}

fn build_of(code: &str) -> Build {
    decode(code).unwrap().build
}

#[test]
fn boards_survive_a_round_trip() {
    let items = catalog();
    for (label, code) in codes() {
        let build = build_of(&code);
        let mut back = Build::from_board(&build.to_board(&items, 9, 1), &items).expect(&label);
        back.run = build.run.clone();
        assert_eq!(back, build, "{label}");
    }
}

#[test]
fn the_profile_is_dropped() {
    let secrets = ["SecretName", "4711", "4712", "4713", "4714", "4715"];
    let code = edited("10[2]", |fields| {
        let stats = fields["stats"].as_object_mut().unwrap();
        let keys = ["name", "avatar", "title", "towerskin", "rank", "rating"];
        for (key, secret) in keys.iter().zip(secrets) {
            stats.insert((*key).to_owned(), secret.into());
        }
    });
    let decoded = decode(&code).unwrap();
    let mut texts = vec![format!("{decoded:?}")];
    texts.push(format!("{:?}", decoded.build.to_board(&catalog(), 9, 1)));
    texts.push(fields(&encode(&decoded.build, DATE).unwrap()).to_string());
    for text in texts {
        for secret in secrets {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}

#[test]
fn slots_stars_and_choices_use_the_numbers_of_the_simulator() {
    let build = build("14[2]");
    assert_eq!(build.level, Some(11));
    assert_eq!(build.max_hp, 28234.0);
    assert_eq!(build.shock_damage, Some(20.0));
    assert_eq!(
        build.items.keys().copied().collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5]
    );
    assert_eq!(build.slots[1], SlotKind::Night);
    let choices: Vec<_> = build.choices.values().map(String::as_str).collect();
    assert_eq!(
        choices,
        [
            "perk8",
            "priest1",
            "blacksmith1",
            "enchanter1",
            "cleric2",
            "carmen2",
            "bishop1"
        ]
    );
}

fn recorded_players() -> &'static [(String, InitialState)] {
    static FIGHTS: std::sync::OnceLock<Vec<(String, InitialState)>> = std::sync::OnceLock::new();
    FIGHTS.get_or_init(|| {
        let items = catalog();
        let dir = resolve_data_dir().unwrap().unwrap().join("data/fixtures");
        let mut fights = Vec::new();
        for group in ["combat", "oak"] {
            for entry in std::fs::read_dir(dir.join(group)).unwrap() {
                let path = entry.unwrap().path();
                let observation = FightObservation::from_path(&path).unwrap();
                let record = observation_to_fight_record(&observation, Some(&items)).unwrap();
                let name = path.file_stem().unwrap().to_string_lossy().into_owned();
                fights.push((name, record.initial));
            }
        }
        fights.sort_by(|a, b| a.0.cmp(&b.0));
        fights
    })
}

/// Whether both boards describe the same tower. Values that were not recorded do not count.
fn same_tower(recorded: &BoardSnapshot, board: &BoardSnapshot) -> bool {
    fn agrees<T: PartialEq>(recorded: &Observed<T>, value: &Observed<T>) -> bool {
        recorded.is_unavailable() || recorded == value
    }
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    recorded.hp == board.hp
        && recorded.shield == board.shield
        && agrees(&recorded.level, &board.level)
        && agrees(&recorded.shock_damage, &board.shock_damage)
        && recorded.slots.iter().all(|slot| {
            let other = &board.slots[usize::from(slot.index)];
            agrees(&slot.slot_kind, &other.slot_kind)
        })
        && recorded.items.len() == board.items.len()
        // Match by slot index instead of cloning and sorting both lists on every pair.
        && board.items.iter().all(|b| {
            let Some(a) = recorded
                .items
                .iter()
                .find(|a| a.slot_index == b.slot_index)
            else {
                return false;
            };
            (&a.slug, a.slot_index, a.tier) == (&b.slug, b.slot_index, b.tier)
                && close(a.cooldown, b.cooldown)
                && close(a.damage, b.damage)
                && close(a.crit_percent, b.crit_percent)
                && agrees(&a.rotation, &b.rotation)
                && RecordedStats::KEYS.iter().all(|key| {
                    // Codes do not contain these.
                    ["haste", "slow", "ranged", "max_charges", "stacks"].contains(key)
                        || agrees(&a.stat(key), &b.stat(key))
                })
        })
}

/// Fills in what a code does not contain but can decide a fight.
fn complete(board: &mut BoardSnapshot, recorded: &BoardSnapshot) {
    for item in &mut board.items {
        let mut same = recorded.items.iter();
        let same = same.find(|other| other.slot_index == item.slot_index);
        let same = same.unwrap();
        // The oldest of several equal items can act first.
        item.instance_id = same.instance_id;
        // Codes have two decimals. The game counts with 2.8999999999999995 instead of 2.9, which
        // can be one tick less.
        item.cooldown = same.cooldown;
        item.base_cooldown = same.base_cooldown;
    }
    // The Poison Slot of the Toxic perk grows one day before the others.
    for slot in &mut board.slots {
        let mut same = recorded.slots.iter();
        let same = same.find(|other| other.index == slot.index);
        if let Some(same) = same.filter(|same| !same.stat.is_unavailable()) {
            slot.stat = same.stat;
        }
    }
}

/// Recorded fights whose tower was also copied from the game as a code. The board from the code
/// is the recorded one, and the fight ends the same once the values that codes lack are known.
#[test]
fn boards_from_copied_codes_match_recorded_fights() {
    let items = catalog();
    let fights = recorded_players();

    // `Build::to_board` only depends on the recorded day. Group the fights by day so
    // each copied code builds one board per day instead of one board per fight.
    let mut by_day = std::collections::BTreeMap::new();
    for (index, (_, recorded)) in fights.iter().enumerate() {
        by_day
            .entry(recorded.day.unwrap_or(1))
            .or_insert_with(Vec::new)
            .push(index);
    }

    let mut matches = Vec::new();
    for (label, code) in codes().into_iter().filter(|(_, code)| is_copied(code)) {
        let build = build_of(&code);
        for (day, indices) in &by_day {
            let board = build.to_board(&items, *day, 1);
            for &index in indices {
                let (name, recorded) = &fights[index];
                if !same_tower(&recorded.player, &board) {
                    continue;
                }
                let mut from_code = InitialState {
                    player: board.clone(),
                    ..recorded.clone()
                };
                complete(&mut from_code.player, &recorded.player);
                assert_eq!(
                    outcome(&from_code, &items),
                    outcome(recorded, &items),
                    "{label} {name}"
                );
                matches.push(format!("{label} {name}"));
            }
        }
    }
    assert!(matches.len() >= 141, "{matches:?}");
}

fn outcome(fight: &InitialState, items: &TypedItemCatalog) -> (f64, f64) {
    let config = SimConfig {
        record_events: false,
        ..SimConfig::default()
    };
    let mut engine = CombatEngine::from_initial(fight, Some(items), config).unwrap();
    assert!((1..=config.max_ticks).any(|tick| engine.step_tick(tick)));
    (
        engine.state.player.health.hp,
        engine.state.opponent.health.hp,
    )
}

/// Poison and Multicast slots add their bonus in the fight. The codes hold the plain stats, so
/// it counts once. The reduction of a Time slot is already in the cooldown. It comes with the next
/// day, so an item that was just put there still has the cooldown of the catalog.
#[test]
fn slot_bonuses_count_once() {
    let items = catalog();
    // The opponent is the same for every copied code, so build it once.
    let opponent = build("10[2]").to_board(&items, 12, 7);
    let player_state = |player: BoardSnapshot| {
        let fight = InitialState {
            room_speed: 60,
            speedup: 1,
            day: Observed::Observed(12),
            player,
            opponent: opponent.clone(),
            ..InitialState::default()
        };
        let engine = CombatEngine::from_initial(&fight, Some(&items), SimConfig::default());
        engine.unwrap().state.player
    };
    let (mut poison, mut reduced) = (0, 0);
    for (label, code) in codes().into_iter().filter(|(_, code)| is_copied(code)) {
        let build = build_of(&code);
        for item in player_state(build.to_board(&items, 12, 1)).items {
            let stats = &build.items[&item.slot_index].stats;
            assert_eq!(Some(item.base_cooldown), stats.cooldown);
            assert_eq!(Some(item.base_poison), stats.poison);
            let base = &items.get(&item.slug).unwrap().star_stats[usize::from(item.tier)];
            match item.slot_kind {
                SlotKind::Poison if item.base_poison == base.poison => {
                    assert_eq!(item.poison_bonus, 7.0);
                    poison += 1;
                }
                SlotKind::Time => {
                    assert!(item.base_cooldown <= base.cooldown, "{label}");
                    reduced += usize::from(item.base_cooldown < base.cooldown);
                }
                _ => {}
            }
        }
    }
    assert!(poison >= 88, "{poison}");
    assert!(reduced >= 16, "{reduced}");
}

/// A code holds the stats after all earlier days. Starting a fight on a later day must not replay
/// the daily gains of Time and Hex Slots.
#[test]
fn imported_time_and_hex_gains_are_not_applied_again() {
    let items = catalog();
    let imported = |slug: &str, cooldown: f64, poison: f64| BuildItem {
        slug: slug.to_owned(),
        stats: BuildStats {
            cooldown: Some(cooldown),
            damage: Some(1.0),
            poison: Some(poison),
            burn: Some(0.0),
            bleed: Some(0.0),
            shock: Some(0.0),
            ..BuildStats::default()
        },
        ..BuildItem::default()
    };
    let mut source = build("09[0]");
    source.items.clear();
    source.choices.clear();
    source.slots.fill(SlotKind::Normal);
    source.slots[0] = SlotKind::Time;
    source.slots[3] = SlotKind::Hex;
    source.items.insert(0, imported("bone_club", 9.5, 0.0));
    source.items.insert(3, imported("stake", 4.0, 6.0));
    let build = decode(&encode(&source, DATE).unwrap()).unwrap().build;

    let fight = || {
        let start = InitialState {
            room_speed: 60,
            speedup: 1,
            day: Observed::Observed(12),
            prng: PrngSnapshot {
                saved_seed: Observed::Observed(7),
                ..PrngSnapshot::default()
            },
            player: build.to_board(&items, 12, 1),
            opponent: BoardSnapshot {
                hp: 200.0,
                max_hp: 200.0,
                ..BoardSnapshot::default()
            },
            ..InitialState::default()
        };
        let engine = CombatEngine::from_initial(&start, Some(&items), SimConfig::default());
        let state = engine.unwrap().state;
        let item = |slot| {
            let mut all = state.player.items.iter();
            all.find(|item| item.slot_index == slot).unwrap()
        };
        let time = item(0);
        assert_eq!(time.slot_kind, SlotKind::Time);
        assert_eq!((time.base_cooldown, time.active_cooldown), (9.5, 9.5));
        assert_eq!(time.cooldown_timer, Some(9.5 * 60.0));
        for (slot, kind, poison) in [(0, SlotKind::Time, 0.0), (3, SlotKind::Hex, 6.0)] {
            let item = item(slot);
            assert_eq!(item.slot_kind, kind);
            let base = [
                item.base_poison,
                item.base_burn,
                item.base_bleed,
                item.base_shock,
            ];
            assert_eq!(base, [poison, 0.0, 0.0, 0.0]);
            let bonus = [
                item.poison_bonus,
                item.burn_bonus,
                item.bleed_bonus,
                item.shock_bonus,
            ];
            assert_eq!(bonus, [0.0; 4]);
        }
        outcome(&start, &items)
    };
    assert_eq!(fight(), fight());
}

#[test]
fn heavy_armor_gives_the_recorded_shield() {
    let fights = recorded_players();
    let (_, recorded) = fights.iter().find(|(name, _)| name == "oak_13").unwrap();
    let board = build("14[2]").to_board(&catalog(), 9, 1);
    assert_eq!(board.hp, recorded.player.hp);
    assert_eq!(board.shield, 2824.0);
    assert_eq!(board.shield, recorded.player.shield);
}

/// Every tower fights the one of the next code.
#[test]
fn the_simulator_runs_boards_from_codes() {
    let items = catalog();
    let builds: Vec<_> = codes().iter().map(|(_, code)| build_of(code)).collect();
    for pair in builds.windows(2).step_by(5) {
        let fight = InitialState {
            room_speed: 60,
            speedup: 2,
            day: Observed::Observed(9),
            player: pair[0].to_board(&items, 9, 1),
            opponent: pair[1].to_board(&items, 9, 7),
            ..InitialState::default()
        };
        let (player, opponent) = outcome(&fight, &items);
        assert!(player <= 0.0 || opponent <= 0.0);
    }
}

#[test]
fn turns_count_from_the_default_direction() {
    let items = catalog();
    let mut build = build("13[1]");
    let (slot, item) = build
        .items
        .iter_mut()
        .find(|(_, item)| item.slug == "natures_call")
        .expect("Nature's Call");
    let slot = usize::from(*slot);
    assert_eq!(item.quarter_turns, Some(0));
    item.quarter_turns = Some(3);
    let mut board = build.to_board(&items, 9, 1);
    // It faces down by default.
    assert_eq!(
        board.items[slot].rotation,
        Observed::Observed(Rotation::Right)
    );
    let back = Build::from_board(&board, &items).unwrap();
    assert_eq!(back.items[&(slot as u16)].quarter_turns, Some(3));
    board.items[slot].rotation = Observed::Unavailable;
    let back = Build::from_board(&board, &items).unwrap();
    assert_eq!(back.items[&(slot as u16)].quarter_turns, Some(0));
}

#[test]
fn a_goblet_becomes_midas_goblet_with_the_blessing() {
    let mut build = build("04[4]");
    let slot = *build
        .items
        .iter()
        .find(|(_, item)| item.slug == "goblet")
        .unwrap()
        .0;
    let slug = |code: &str| {
        let decoded = decode(code).unwrap();
        (decoded.build.items[&slot].slug.clone(), decoded.warnings)
    };
    build.choices.insert(9, "kingmidas2".to_owned());
    let unclear = vec![Warning::UnclearGoblet { slot: slot + 1 }];
    assert_eq!(
        slug(&encode(&build, DATE).unwrap()),
        ("goblet".to_owned(), unclear)
    );

    build.items.get_mut(&slot).unwrap().slug = "midas_goblet".to_owned();
    assert_eq!(encode(&build, DATE), Err(ExportError::MissingBlessing));
    build.choices.insert(9, "midasBlessing4".to_owned());
    assert_eq!(
        slug(&encode(&build, DATE).unwrap()),
        ("midas_goblet".to_owned(), vec![])
    );
}

#[test]
fn missing_fields_warn_and_come_from_the_catalog() {
    let code = edited("09[0]", |fields| {
        let item = fields["1"].as_object_mut().unwrap();
        for key in ["cooldown", "lifesteal", "rotation", "slot"] {
            item.remove(key);
        }
        fields["stats"].as_object_mut().unwrap().remove("level");
        fields.as_object_mut().unwrap().remove("slotBuffs");
    });
    let Decoded { build, warnings } = decode(&code).unwrap();
    assert_eq!(warnings[0], Warning::WrongChecksum);
    let mut missing: Vec<_> = warnings[1..]
        .iter()
        .map(|warning| match warning {
            Warning::MissingField { field } => field.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    missing.sort_unstable();
    assert_eq!(
        missing,
        [
            "1.cooldown",
            "1.lifesteal",
            "1.rotation",
            "1.slot",
            "slotBuffs",
            "stats.level"
        ]
    );
    let items = catalog();
    let board = build.to_board(&items, 9, 1);
    let item = &build.items[&0];
    let base = &items.get(&item.slug).unwrap().star_stats[usize::from(item.star)];
    assert!(base.cooldown > 0.0);
    assert_eq!(board.items[0].cooldown, base.cooldown);
    assert!(board.items[0].stats.lifesteal.is_unavailable());
    assert!(board.level.is_unavailable());
    // The gaps stay gaps in an exported code.
    assert_eq!(decode(&encode(&build, DATE).unwrap()).unwrap().build, build);
}

#[test]
fn unknown_parts_are_reported() {
    let code = edited("10[2]", |fields| {
        fields["future"] = json!("x");
        fields["stats"]["guild"] = json!("x");
        fields["1"]["sparkle"] = json!("5");
        fields["1"]["type1"] = json!("mystery");
        fields["encounters"]["4"] = json!("stranger");
        fields["slotBuffs"]["slot4"] = json!("oddity");
    });
    let Decoded { build, warnings } = decode(&code).unwrap();
    let field = |field: &str| Warning::UnknownField {
        field: field.to_owned(),
    };
    let name = |field: &str, name: &str| Warning::UnknownName {
        field: field.to_owned(),
        name: name.to_owned(),
    };
    for warning in [
        field("future"),
        field("stats.guild"),
        field("1.sparkle"),
        name("1.type1", "mystery"),
        name("encounters.4", "stranger"),
        name("slotBuffs.slot4", "oddity"),
    ] {
        assert!(
            warnings.contains(&warning),
            "{warning:?} not in {warnings:?}"
        );
    }
    assert!(warnings.contains(&Warning::WrongChecksum));
    assert_eq!(warnings.len(), 7);
    assert_eq!(build.slots[3], SlotKind::Normal);
}

#[test]
fn only_unclear_names_warn() {
    let mut build = build("09[0]");
    assert_eq!(decode(&encode(&build, DATE).unwrap()).unwrap().warnings, []);
    build.items.get_mut(&0).unwrap().slug = "mug_of_bock".to_owned();
    build.choices.insert(4, "warrior2".to_owned());
    build.slots[2] = SlotKind::Damage;
    build.slots[5] = SlotKind::Shield;
    let decoded = decode(&encode(&build, DATE).unwrap()).unwrap();
    assert_eq!(decoded.build, build);
    let [Warning::UnconfirmedName { field, .. }] = decoded.warnings.as_slice() else {
        panic!("{:?}", decoded.warnings);
    };
    assert_eq!(field, "1.item");
    // The day of the run is enough for the bonus of a slot.
    let board = decoded.build.to_board(&catalog(), 9, 1);
    assert_eq!(board.slots[2].stat, Observed::Observed(17.0));
    assert_eq!(board.slots[5].stat, Observed::Observed(25.0));
}

#[test]
fn an_unknown_item_is_an_error_with_its_name() {
    let error = decode(&edited("10[2]", |f| f["2"]["item"] = json!("new_thing"))).unwrap_err();
    let expected = DecodeError::UnknownItem {
        slot: 2,
        name: "new_thing".to_owned(),
    };
    assert_eq!(error, expected);
    assert_eq!(error.code(), "unknown_item");
}

#[test]
fn values_that_no_build_can_have_are_errors() {
    type Change = fn(&mut Value);
    let cases: [(&str, Change); 10] = [
        ("1.triple", |f| f["1"]["triple"] = json!("4")),
        ("1.rotation", |f| f["1"]["rotation"] = json!("0.5")),
        ("1.slot", |f| f["1"]["slot"] = json!("2")),
        ("1.damage", |f| f["1"]["damage"] = json!("NaN")),
        ("1.cooldown", |f| f["1"]["cooldown"] = json!("-1")),
        ("7", |f| f["7"] = json!({})),
        ("stats", |f| f["stats"] = json!("text")),
        ("stats.maxhp", |f| f["stats"]["maxhp"] = json!("0")),
        ("encounters.0", |f| f["encounters"]["0"] = json!("x")),
        ("slotBuffs.slot9", |f| f["slotBuffs"]["slot9"] = json!("x")),
    ];
    for (field, change) in cases {
        let expected = DecodeError::UnsupportedValue {
            field: field.to_owned(),
        };
        assert_eq!(decode(&edited("10[2]", change)), Err(expected));
    }
    let no_hp = edited("10[2]", |f| {
        f["stats"].as_object_mut().unwrap().remove("maxhp");
    });
    let expected = DecodeError::MissingField {
        field: "stats.maxhp".to_owned(),
    };
    assert_eq!(decode(&no_hp), Err(expected));
}

#[test]
fn text_that_is_no_code_is_rejected() {
    for text in [
        "",
        "  \n",
        "hello",
        "https://example.com/build",
        "=====",
        "ÄÖÜ",
        "abcd1234",
    ] {
        assert_eq!(decode(text), Err(DecodeError::NotACode), "{text:?}");
    }
    let code = code("10[2]");
    let spaced: String = code.chars().flat_map(|c| [c, '\n']).collect();
    assert_eq!(decode(&spaced), decode(&code));
    // The beginning of a code holds the end of its content.
    assert_eq!(decode(&code[40..]), Err(DecodeError::Damaged));
}

/// No cut or changed character makes the decoder panic or accept a wrong build silently.
#[test]
fn damaged_codes_never_pass_unnoticed() {
    let code = code("10[2]");
    let original = decode(&code).unwrap();
    for i in 0..code.len() {
        assert!(decode(&code[..i]).is_err());
        let mut changed = code.clone().into_bytes();
        changed[i] = if changed[i] == b'A' { b'B' } else { b'A' };
        let changed = String::from_utf8(changed).unwrap();
        // The last bits before the padding and some bits of the header carry nothing.
        assert!(
            decode(&changed).is_err() || decode(&changed).unwrap() == original,
            "{i}"
        );
    }
}

#[test]
fn builds_that_have_no_code_are_rejected() {
    let valid = build("10[2]");
    let error = |change: fn(&mut Build)| {
        let mut build = valid.clone();
        change(&mut build);
        encode(&build, DATE).unwrap_err()
    };
    let invalid = |field: &str| ExportError::InvalidValue {
        field: field.to_owned(),
    };
    let no_name = |slug: &str| ExportError::NoName {
        slug: slug.to_owned(),
    };
    assert_eq!(error(|b| b.max_hp = 0.0), invalid("stats.maxhp"));
    assert_eq!(
        error(|b| b.items.get_mut(&0).unwrap().star = 4),
        invalid("1.triple")
    );
    let endless = |b: &mut Build| b.items.get_mut(&0).unwrap().stats.damage = Some(f64::INFINITY);
    assert_eq!(error(endless), invalid("1.damage"));
    let twelve = |b: &mut Build| {
        b.items.get_mut(&0).unwrap().granted_types = vec!["Storm".to_owned(); 12];
    };
    assert_eq!(error(twelve), invalid("1.type12"));
    let seventh = |b: &mut Build| drop(b.items.insert(6, BuildItem::default()));
    assert_eq!(error(seventh), invalid("7"));
    let unknown = |b: &mut Build| b.items.get_mut(&0).unwrap().slug = "no_item".to_owned();
    assert_eq!(error(unknown), no_name("no_item"));
    // No code with this slot is known.
    assert_eq!(error(|b| b.slots[0] = SlotKind::Frog), no_name("frog"));

    let items = catalog();
    let mut board = valid.to_board(&items, 9, 1);
    board.items[1].slot_index = 0;
    let shared = Build::from_board(&board, &items);
    assert_eq!(shared, Err(ExportError::SharedSlot { slot: 0 }));
    let mut board = valid.to_board(&items, 9, 1);
    let Observed::Observed(choices) = &mut board.encounters else {
        panic!("no choices");
    };
    choices[1].day = Observed::Unavailable;
    let slug = choices[1].slug.clone();
    assert_eq!(
        Build::from_board(&board, &items),
        Err(ExportError::UnclearDay { slug })
    );
}
