use oakentower_model::Rotation;

use super::*;
use crate::board::NumericTag;
use crate::tests::{sample_board, sample_fight};
use crate::wire::{ENVELOPE_HEADER_LEN, crc32};
use crate::{
    BuildHeader, CaptureSource, EncounterChoice, FightRecord, ItemResult, Observed, PrngSnapshot,
    Record, SectionReader, SectionWriter, Side, SlotSnapshot, WireError, decode, encode,
    read_from_path, write_to_path,
};

fn seen<T>(value: T) -> Observed<T> {
    Observed::Observed(value)
}

fn slugs(slugs: &[&str]) -> Observed<Vec<String>> {
    seen(slugs.iter().map(|&slug| slug.to_owned()).collect())
}

fn item(slug: &str, instance_id: u64) -> RunItem {
    RunItem {
        instance_id: seen(instance_id),
        tier: seen(1),
        ..RunItem::new(RunItemKind::Item, slug)
    }
}

fn offer(index: u16, item: RunItem, price: f64) -> ShopOffer {
    ShopOffer {
        index,
        item,
        price: seen(price),
        on_sale: seen(false),
        frozen: seen(false),
        deep_frozen: seen(true),
    }
}

fn option(value: ChoiceValue, picked: bool) -> ChoiceOption {
    ChoiceOption {
        value,
        picked: seen(picked),
    }
}

fn named(slug: &str, picked: bool) -> ChoiceOption {
    let slug = slug.to_owned();
    option(ChoiceValue::Named { slug }, picked)
}

fn inventory(index: u16) -> ItemLocation {
    ItemLocation::Inventory { index: seen(index) }
}

fn progress(gold: f64, lives: u16, trophies: u16) -> ProgressSnapshot {
    ProgressSnapshot {
        gold: seen(gold),
        xp: seen(4.0),
        level: seen(2),
        lives: seen(lives),
        trophies: seen(trophies),
        luck: seen(1.0),
        reroll_cost: seen(2.0),
        free_rerolls: seen(3),
        cheap_rerolls: seen(1),
        lucky_rerolls: seen(0),
        income: seen(5.0),
        max_hp: seen(300.0),
        pass_cost: seen(2.0),
        free_passes: seen(0),
        cheap_passes: seen(1),
        extra: seen(vec![NumericTag {
            key: "candy_level".to_owned(),
            value: 2.0,
        }]),
    }
}

/// Two days that use every action once or more.
fn sample_run() -> RunRecord {
    let potion = RunItem::new(RunItemKind::Potion, "damage_vial");
    let prng = PrngSnapshot {
        words: seen([7; 16]),
        cursor: seen(5),
        saved_seed: seen(42),
    };
    let first_shop = ShopSnapshot {
        lucky: seen(false),
        lucky_roll: Observed::Unavailable,
        complete: true,
        offers: vec![
            offer(0, RunItem::new(RunItemKind::Item, "iron_sword"), 5.0),
            offer(2, potion.clone(), 3.0),
        ],
    };
    let second_shop = ShopSnapshot {
        lucky: seen(true),
        lucky_roll: seen("roll19".to_owned()),
        complete: true,
        offers: vec![offer(1, RunItem::new(RunItemKind::Chest, "rare"), 10.0)],
    };

    let day_1 = [
        RunAction::Choose {
            kind: ChoiceKind::Perk,
            source: Observed::Unavailable,
            source_instance_id: Observed::Unavailable,
            options: vec![named("perk4", true), named("perk14", false)],
            complete: true,
            cost: Observed::Unavailable,
            target: Observed::Unavailable,
        },
        RunAction::ShowShop {
            source: Observed::Unavailable,
            shop: first_shop,
        },
        RunAction::Buy {
            offer: seen(0),
            item: item("iron_sword", 11),
            price: seen(5.0),
            to: seen(inventory(0)),
        },
        RunAction::Freeze {
            target: FreezeTarget::Offer { index: 2 },
            deep: true,
            frozen: true,
        },
        RunAction::Move {
            item: item("iron_sword", 11),
            from: seen(inventory(0)),
            to: ItemLocation::Board { slot: 3 },
        },
        RunAction::Rotate {
            item: item("iron_sword", 11),
            to: Rotation::Left,
        },
        RunAction::Reroll {
            kind: seen(CostKind::Free),
            guaranteed_lucky: seen(true),
            cost: seen(0.0),
            shop: seen(second_shop),
        },
        RunAction::Fight {
            fight: FightReference::from_fight(&sample_fight()).expect("link fight"),
        },
    ];
    let day_2 = [
        RunAction::Reroll {
            kind: seen(CostKind::Normal),
            guaranteed_lucky: seen(false),
            cost: seen(2.0),
            shop: Observed::Unavailable,
        },
        RunAction::Buy {
            offer: seen(4),
            item: item("iron_sword", 12),
            price: Observed::Unavailable,
            to: seen(ItemLocation::Inventory {
                index: Observed::Unavailable,
            }),
        },
        RunAction::Merge {
            sources: seen(vec![11, 12]),
            result: RunItem {
                tier: seen(2),
                rotation: seen(Rotation::Up),
                granted_tags: slugs(&["Frosty"]),
                stats: seen(vec![NumericTag {
                    key: "damage".to_owned(),
                    value: 9.0,
                }]),
                ..item("iron_sword", 11)
            },
            to: seen(ItemLocation::Board { slot: 3 }),
        },
        RunAction::Use {
            item: potion.clone(),
            target: seen(UseTarget::Item { instance_id: 11 }),
        },
        RunAction::Use {
            item: RunItem::new(RunItemKind::Slot, "damage"),
            target: seen(UseTarget::Slot { index: 3 }),
        },
        RunAction::Use {
            item: RunItem::new(RunItemKind::Potion, "gold_vial"),
            target: seen(UseTarget::Player),
        },
        RunAction::Train {
            cost: seen(4.0),
            xp: seen(4.0),
        },
        RunAction::Use {
            item: RunItem::new(RunItemKind::Potion, "royal_drops"),
            target: seen(UseTarget::Offer { index: 1 }),
        },
        RunAction::Choose {
            kind: ChoiceKind::Discover,
            source: seen("blue_present".to_owned()),
            source_instance_id: seen(20),
            options: vec![
                option(
                    ChoiceValue::Reward {
                        item: item("icy_axe", 21),
                    },
                    true,
                ),
                option(
                    ChoiceValue::Reward {
                        item: RunItem::new(RunItemKind::Candy, "candy_caramel"),
                    },
                    false,
                ),
            ],
            complete: false,
            cost: seen(8.0),
            target: seen(UseTarget::Item { instance_id: 11 }),
        },
        RunAction::Effect {
            source: seen("potion_belt".to_owned()),
        },
        RunAction::Pass {
            item: item("blue_shard", 22),
            kind: seen(CostKind::Cheap),
            cost: seen(1.0),
            from: seen(inventory(2)),
        },
        RunAction::Remove { item: potion },
        RunAction::Freeze {
            target: FreezeTarget::Shop,
            deep: false,
            frozen: true,
        },
        RunAction::Sell {
            item: item("iron_sword", 11),
            price: seen(5.0),
            from: seen(ItemLocation::Board { slot: 3 }),
        },
        RunAction::Custom {
            name: "marker".to_owned(),
            value: seen(1.5),
            note: "extra diagnostic".to_owned(),
        },
        RunAction::Fight {
            fight: FightReference {
                fight_id: "match-002".to_owned(),
                ..FightReference::default()
            },
        },
    ];

    // Only the first step of a day is fully observed. That keeps the record small.
    let steps = |actions: Vec<RunAction>| -> Vec<RunStep> {
        let mut steps: Vec<RunStep> = actions.into_iter().map(RunStep::new).collect();
        steps[0] = RunStep {
            prng: prng.clone(),
            changes: seen(vec![
                ItemChange::Added {
                    item: RunItem::new(RunItemKind::Potion, "crit_vial"),
                    to: seen(inventory(1)),
                },
                ItemChange::Updated {
                    item: item("icy_axe", 11),
                },
                ItemChange::Removed {
                    item: item("bomb", 30),
                },
                ItemChange::Slot {
                    slot: SlotSnapshot {
                        index: 3,
                        slot_kind: seen("damage".to_owned()),
                        ..SlotSnapshot::default()
                    },
                },
            ]),
            after: progress(10.0, 5, 1),
            ..steps[0].clone()
        };
        steps
    };

    RunRecord {
        header: BuildHeader {
            game_version: "v0.6.5.6".to_owned(),
            build_digest: [0xAB; 32],
            capture_source: CaptureSource::Synthetic,
            captured_at_unix_ms: 1_760_000_000_000,
            match_id: "run-001".to_owned(),
            notes: String::new(),
        },
        start: RunStart {
            mode: seen("duos".to_owned()),
            teammate_run_id: seen("run-002".to_owned()),
            packs: slugs(&["fairy", "moon"]),
            choices: seen(vec![EncounterChoice::new("perk14")]),
            prng: prng.clone(),
            state: RunState {
                progress: progress(15.0, 5, 0),
                ..RunState::default()
            },
        },
        days: vec![
            RunDay {
                day: 1,
                start: RunState::default(),
                teammate: Observed::Unavailable,
                steps: steps(day_1.into()),
            },
            RunDay {
                day: 2,
                start: RunState {
                    progress: progress(12.0, 5, 1),
                    board: seen(sample_board(100.0, 11, "iron_sword")),
                    inventory: seen(vec![InventoryItem {
                        index: seen(0),
                        item: item("rusty_dagger", 13),
                    }]),
                    effects: seen(vec![RunEffect {
                        source: "celestia2".to_owned(),
                        due_day: seen(4),
                        instance_id: seen(11),
                        value: seen(1.0),
                    }]),
                },
                teammate: seen(RunState {
                    progress: progress(3.0, 5, 1),
                    ..RunState::default()
                }),
                steps: steps(day_2.into()),
            },
        ],
        outcome: RunOutcome {
            result: seen(RunResult::Abandoned),
            final_day: seen(2),
            state: RunState::default(),
        },
    }
}

fn action(record: &mut RunRecord, day: usize, step: usize) -> &mut RunAction {
    &mut record.days[day].steps[step].action
}

fn issue_fields(record: &RunRecord) -> Vec<String> {
    let issues = validate_run(record).expect_err("expected validation errors");
    issues.into_iter().map(|issue| issue.field).collect()
}

/// Replaces the trailing checksum so that damaged payloads reach the section decoder.
fn with_valid_checksum(mut bytes: Vec<u8>) -> Vec<u8> {
    let end = bytes.len() - 4;
    let checksum = crc32(&bytes[..end]);
    bytes[end..].copy_from_slice(&checksum.to_le_bytes());
    bytes
}

#[test]
fn round_trip_covers_every_action() {
    let record = sample_run();
    assert_eq!(record.validate(), Ok(()));

    let bytes = encode(&record).expect("encode run");
    assert_eq!(&bytes[..4], b"OTRR");
    assert_eq!(bytes[4..6], [1, 0]);
    assert_eq!(decode::<RunRecord>(&bytes).expect("decode run"), record);

    let mut tags: Vec<u8> = record
        .days
        .iter()
        .flat_map(|day| &day.steps)
        .map(|step| {
            let mut writer = crate::BinaryWriter::new();
            crate::BinaryEncode::encode(&step.action, &mut writer).expect("encode action");
            writer.as_slice()[0]
        })
        .collect();
    tags.sort_unstable();
    tags.dedup();
    assert_eq!(tags, (0..=15).collect::<Vec<u8>>());

    let path = std::env::temp_dir().join(format!(
        "oakentower_records_test_{}.otrr",
        std::process::id()
    ));
    write_to_path(&record, &path).expect("write run");
    let from_file = read_from_path::<RunRecord>(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(from_file.expect("read run"), record);
}

#[test]
fn sections_are_stored_in_order() {
    let bytes = encode(&sample_run()).expect("encode run");
    let mut pos = ENVELOPE_HEADER_LEN;
    let mut tags = Vec::new();
    while pos < bytes.len() - 4 {
        tags.push(bytes[pos]);
        let len = u32::from_le_bytes(bytes[pos + 1..pos + 5].try_into().unwrap());
        pos += 5 + len as usize;
    }
    assert_eq!(tags, [0x01, 0x02, 0x03, 0x04, 0xFF]);
    for &tag in &tags[..4] {
        assert_eq!(RunSection::from_u8(tag).expect("section").to_u8(), tag);
    }
    assert!(matches!(
        RunSection::from_u8(0xFF),
        Err(WireError::InvalidSectionTag(0xFF))
    ));
}

#[test]
fn rejects_other_formats_and_damaged_files() {
    let run = encode(&sample_run()).expect("encode run");
    let fight = encode(&sample_fight()).expect("encode fight");
    assert!(matches!(
        decode::<RunRecord>(&fight),
        Err(WireError::InvalidMagic { .. })
    ));
    assert!(matches!(
        decode::<FightRecord>(&run),
        Err(WireError::InvalidMagic { .. })
    ));

    let mut newer = run.clone();
    newer[4] = 2;
    assert!(matches!(
        decode::<RunRecord>(&newer),
        Err(WireError::UnsupportedVersion {
            found: 2,
            supported: 1
        })
    ));

    for len in 0..run.len() {
        assert!(decode::<RunRecord>(&run[..len]).is_err(), "length {len}");
    }

    let mut flipped = run.clone();
    flipped[run.len() / 2] ^= 1;
    assert!(matches!(
        decode::<RunRecord>(&flipped),
        Err(WireError::ChecksumMismatch { .. })
    ));
}

#[test]
fn damaged_payload_never_panics() {
    // Skips the envelope, whose checksum would reject the damage first.
    let run = encode(&sample_run()).expect("encode run");
    let payload = &run[ENVELOPE_HEADER_LEN..run.len() - 4];
    for pos in 0..payload.len() {
        for value in [0x00, 0x7F, 0xFF] {
            let mut damaged = payload.to_vec();
            damaged[pos] = value;
            // Some bytes only change a value. The result must then still encode.
            if let Ok(record) = RunRecord::read_sections(&mut SectionReader::new(&damaged)) {
                let _ = record.validate();
                record
                    .write_sections(&mut SectionWriter::new())
                    .expect("encode decoded run");
            }
        }
    }
}

#[test]
fn rejects_unknown_tags_and_oversized_counts() {
    let mut record = sample_run();
    record.days.truncate(1);
    record.days[0].steps = vec![RunStep::new(RunAction::Remove {
        item: RunItem::new(RunItemKind::Item, "iron_sword"),
    })];
    let bytes = encode(&record).expect("encode run");

    // The step holds an unavailable random state (3 bytes) followed by the action tag.
    let days_section = {
        let header_len = u32::from_le_bytes(bytes[13..17].try_into().unwrap()) as usize;
        let start = 17 + header_len;
        let start_len = u32::from_le_bytes(bytes[start + 1..start + 5].try_into().unwrap());
        start + 5 + start_len as usize
    };
    assert_eq!(bytes[days_section], RunSection::Days.to_u8());
    let day_count = days_section + 5;

    let mut too_many = bytes.clone();
    too_many[day_count..day_count + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        decode::<RunRecord>(&with_valid_checksum(too_many)),
        Err(WireError::LengthLimitExceeded {
            kind: "collection",
            ..
        })
    ));

    let mut missing = bytes.clone();
    missing[day_count..day_count + 4].copy_from_slice(&1_000_000u32.to_le_bytes());
    assert!(matches!(
        decode::<RunRecord>(&with_valid_checksum(missing)),
        Err(WireError::UnexpectedEof { .. })
    ));

    // Day (2), empty state (16 counters, board, inventory, effects), teammate (1), step count (4),
    // random state (3).
    let action_tag = day_count + 4 + 2 + 19 + 1 + 4 + 3;
    assert_eq!(bytes[action_tag], 13);
    let mut unknown = bytes.clone();
    unknown[action_tag] = 16;
    assert!(matches!(
        decode::<RunRecord>(&with_valid_checksum(unknown)),
        Err(WireError::InvalidEnumTag {
            kind: "RunAction",
            tag: 16
        })
    ));

    let mut wrong_section = bytes;
    wrong_section[days_section] = RunSection::Outcome.to_u8();
    assert!(matches!(
        decode::<RunRecord>(&with_valid_checksum(wrong_section)),
        Err(WireError::UnexpectedSection {
            expected: 0x03,
            found: 0x04
        })
    ));
}

#[test]
fn fight_reference_identifies_its_fight() {
    let mut fight = sample_fight();
    let reference = FightReference::from_fight(&fight).expect("link fight");
    assert_eq!(reference.fight_id, "match-001");
    assert_eq!(reference.outcome, fight.outcome);
    assert_eq!(reference.check_fight(&fight), Ok(()));

    let bytes = encode(&fight).expect("encode fight");
    let stored = u32::from_le_bytes(bytes[bytes.len() - 4..].try_into().unwrap());
    assert_eq!(reference.otfr_crc32, seen(stored));

    fight.header.match_id = "match-009".to_owned();
    fight.outcome.player_hp = seen(1.0);
    let issues = reference.check_fight(&fight).expect_err("other fight");
    let fields: Vec<&str> = issues.iter().map(|issue| issue.field.as_str()).collect();
    assert_eq!(fields, ["fight_id", "otfr_crc32", "outcome.player_hp"]);

    fight.header.match_id.clear();
    let issue = FightReference::from_fight(&fight).expect_err("fight without ID");
    assert_eq!(issue.field, "header.match_id");
    fight.header.match_id = "match-009".to_owned();

    let id_only = FightReference {
        fight_id: "match-009".to_owned(),
        ..FightReference::default()
    };
    assert_eq!(id_only.check_fight(&fight), Ok(()));
    assert_eq!(sample_run().fights().count(), 2);
}

#[test]
fn validation_checks_purchases_against_the_current_shop() {
    // The rerolled shop of day 1 only has a chest at index 1.
    let mut record = sample_run();
    let mut buy = action(&mut record, 0, 2).clone();
    record.days[0].steps.push(RunStep::new(buy.clone()));
    assert_eq!(issue_fields(&record), ["days[0].steps[8].action.offer"]);

    if let RunAction::Buy { offer, .. } = &mut buy {
        *offer = seen(1);
    }
    record.days[0].steps[8].action = buy;
    assert_eq!(
        issue_fields(&record),
        [
            "days[0].steps[8].action.item",
            "days[0].steps[8].action.price"
        ]
    );

    // Other price and star level than offered.
    let mut record = sample_run();
    if let RunAction::ShowShop { shop, .. } = action(&mut record, 0, 1) {
        shop.offers[0].item.tier = seen(2);
        shop.offers[0].price = seen(7.0);
    }
    assert_eq!(
        issue_fields(&record),
        [
            "days[0].steps[2].action.item.tier",
            "days[0].steps[2].action.price"
        ]
    );

    // Buying the same offer twice.
    let mut record = sample_run();
    let again = record.days[0].steps[2].clone();
    record.days[0].steps.insert(3, again);
    assert_eq!(issue_fields(&record), ["days[0].steps[3].action.offer"]);

    // Freezing an offer that was bought.
    let mut record = sample_run();
    *action(&mut record, 0, 3) = RunAction::Freeze {
        target: FreezeTarget::Offer { index: 0 },
        deep: false,
        frozen: true,
    };
    assert_eq!(
        issue_fields(&record),
        ["days[0].steps[3].action.target.index"]
    );
}

#[test]
fn validation_accepts_purchases_from_partly_observed_shops() {
    let mut record = sample_run();
    if let RunAction::ShowShop { shop, .. } = action(&mut record, 0, 1) {
        shop.offers.remove(0);
    }
    assert_eq!(issue_fields(&record), ["days[0].steps[2].action.offer"]);
    if let RunAction::ShowShop { shop, .. } = action(&mut record, 0, 1) {
        shop.complete = false;
    }
    assert_eq!(record.validate(), Ok(()));
}

#[test]
fn validation_covers_changes_effects_and_counters() {
    let mut record = sample_run();
    let day = &mut record.days[1];
    if let Observed::Observed(effects) = &mut day.start.effects {
        effects[0].source.clear();
    }
    if let Observed::Observed(teammate) = &mut day.teammate {
        teammate.progress.income = seen(f64::NAN);
    }
    let step = &mut day.steps[0];
    if let Observed::Observed(changes) = &mut step.changes {
        changes[0] = ItemChange::Added {
            item: item("icy_axe", 40),
            to: seen(ItemLocation::Board { slot: 6 }),
        };
        changes[1] = ItemChange::Updated {
            item: RunItem {
                tier: seen(5),
                ..item("icy_axe", 11)
            },
        };
        changes[3] = ItemChange::Slot {
            slot: SlotSnapshot {
                index: 6,
                ..SlotSnapshot::default()
            },
        };
    }
    if let Observed::Observed(extra) = &mut step.after.extra {
        extra.push(extra[0].clone());
    }
    assert_eq!(
        issue_fields(&record),
        [
            "days[1].start.effects[0].source",
            "days[1].teammate.progress.income",
            "days[1].steps[0].changes[0].to.slot",
            "days[1].steps[0].changes[1].item.tier",
            "days[1].steps[0].changes[3].slot.index",
            "days[1].steps[0].after.extra[1].key",
        ]
    );
}

#[test]
fn validation_reports_every_violation() {
    let mut record = sample_run();
    record.header.game_version = " ".to_owned();
    record.start.packs = slugs(&["fairy", ""]);
    record.start.prng.cursor = seen(16);
    record.start.state.progress.gold = seen(f64::NAN);
    record.start.state.progress.luck = seen(-1.0);
    record.days[1].day = 1;
    let state = &mut record.days[1].start;
    if let Observed::Observed(board) = &mut state.board {
        let mut copy = board.items[0].clone();
        copy.instance_id = 14;
        board.items.push(copy);
    }
    if let Observed::Observed(inventory) = &mut state.inventory {
        let mut copy = inventory[0].clone();
        copy.item = item("", 11);
        copy.item.tier = seen(0);
        inventory.push(copy);
    }
    if let RunAction::Choose { options, .. } = action(&mut record, 0, 0) {
        options[1] = named("", false);
    }
    if let RunAction::Move { to, .. } = action(&mut record, 0, 4) {
        *to = ItemLocation::Board { slot: 6 };
    }
    if let RunAction::Merge { sources, .. } = action(&mut record, 1, 2) {
        *sources = seen(vec![11, 11]);
    }
    if let RunAction::Choose { target, .. } = action(&mut record, 1, 8) {
        *target = seen(UseTarget::Slot { index: 6 });
    }
    if let RunAction::Sell { price, .. } = action(&mut record, 1, 13) {
        *price = seen(f64::INFINITY);
    }
    if let RunAction::Fight { fight } = action(&mut record, 1, 15) {
        fight.fight_id = "match-001".to_owned();
        fight.outcome.player_hp = seen(f64::NAN);
    }
    record.outcome.final_day = seen(0);

    assert_eq!(
        issue_fields(&record),
        [
            "header.game_version",
            "start.packs[1]",
            "start.prng.cursor",
            "start.state.progress.gold",
            "start.state.progress.luck",
            "days[0].steps[0].action.options[1].value.slug",
            "days[0].steps[4].action.to.slot",
            "days[1].day",
            "days[1].start.board.items[1].slot_index",
            "days[1].start.inventory[1].index",
            "days[1].start.inventory[1].item.slug",
            "days[1].start.inventory[1].item.tier",
            "days[1].start.inventory[1].item.instance_id",
            "days[1].steps[2].action.sources[1]",
            "days[1].steps[8].action.target.index",
            "days[1].steps[13].action.price",
            "days[1].steps[15].action.fight.outcome.player_hp",
            "days[1].steps[15].action.fight.fight_id",
            "outcome.final_day",
        ]
    );
}

#[test]
fn diff_skips_unavailable_values_at_every_depth() {
    let actual = sample_run();
    let mut expected = sample_run();
    assert_eq!(diff_runs(&expected, &actual, 0.0), None);

    expected.start.state.progress.gold = Observed::Unavailable;
    if let Observed::Observed(board) = &mut expected.days[1].start.board {
        board.level = Observed::Unavailable;
        board.items[0].stats.poison = Observed::Unavailable;
    }
    if let RunAction::ShowShop { shop, .. } = action(&mut expected, 0, 1) {
        shop.offers[0].price = Observed::Unavailable;
    }
    assert_eq!(diff_runs(&expected, &actual, 0.0), None);

    // The other way round, the actual run lacks a value that was recorded.
    let div = diff_runs(&actual, &expected, 0.0).expect("missing gold");
    assert_eq!(div.location, RunLocation::Start);
    assert_eq!(div.field, "start.state.progress.gold");
    assert_eq!((&*div.expected, &*div.actual), ("15.0", "Unavailable"));
}

#[test]
fn item_results_are_compared_by_id_and_validated() {
    let result = |instance_id, damage| ItemResult {
        side: Side::Player,
        instance_id,
        triggers: seen(3),
        damage: seen(damage),
        shield: Observed::Unavailable,
        heal: Observed::Unavailable,
    };
    let with_items = |items: Vec<ItemResult>| {
        let mut record = sample_run();
        if let RunAction::Fight { fight } = action(&mut record, 0, 7) {
            fight.outcome.items = items;
        }
        record
    };
    let expected = with_items(vec![result(11, 40.0)]);

    // The order and items that were not observed in the expected run do not matter.
    let actual = with_items(vec![result(12, 5.0), result(11, 40.0)]);
    assert_eq!(diff_runs(&expected, &actual, 0.0), None);

    let actual = with_items(vec![result(11, 41.0)]);
    let div = diff_runs(&expected, &actual, 0.0).expect("other damage");
    assert_eq!(
        div.field,
        "days[0].steps[7].action.fight.outcome.items[id=11].damage"
    );
    let div = diff_runs(&expected, &with_items(vec![]), 0.0).expect("missing item");
    assert_eq!(div.actual, "no result");

    let invalid = with_items(vec![result(11, 40.0), result(11, f64::NAN)]);
    assert_eq!(
        issue_fields(&invalid),
        [
            "days[0].steps[7].action.fight.outcome.items[1].instance_id",
            "days[0].steps[7].action.fight.outcome.items[1].damage"
        ]
    );
}

#[test]
fn diff_reports_the_first_divergence_with_its_location() {
    let expected = sample_run();

    let mut actual = sample_run();
    actual.outcome.result = seen(RunResult::Victory);
    let div = diff_runs(&expected, &actual, 0.0).expect("other result");
    assert_eq!(div.location, RunLocation::Outcome);
    assert_eq!(div.field, "outcome.result");

    actual.days[1].steps.pop();
    let div = diff_runs(&expected, &actual, 0.0).expect("missing step");
    assert_eq!(div.location, RunLocation::Step { day: 2, step: 15 });
    assert_eq!(div.field, "days[1].steps.len");

    actual.days[1].start.progress.lives = seen(4);
    let div = diff_runs(&expected, &actual, 0.0).expect("other lives");
    assert_eq!(div.location, RunLocation::Day { day: 2 });

    if let RunAction::Buy { price, .. } = action(&mut actual, 0, 2) {
        *price = seen(5.25);
    }
    assert_ne!(
        diff_runs(&expected, &actual, 0.5).expect("day 2").location,
        RunLocation::Step { day: 1, step: 2 }
    );
    let div = diff_runs(&expected, &actual, 0.0).expect("other price");
    assert_eq!(
        div.to_string(),
        "divergence at day 1 step 2 on days[0].steps[2].action.price: expected 5, actual 5.25"
    );

    *action(&mut actual, 0, 1) = RunAction::Freeze {
        target: FreezeTarget::Shop,
        deep: false,
        frozen: false,
    };
    let div = diff_runs(&expected, &actual, 0.0).expect("other action");
    assert_eq!(div.field, "days[0].steps[1].action");
    assert_eq!((&*div.expected, &*div.actual), ("ShowShop", "Freeze"));

    let mut shorter = sample_run();
    shorter.days.pop();
    let div = diff_runs(&expected, &shorter, 0.0).expect("missing day");
    assert_eq!(div.location, RunLocation::Day { day: 2 });
    assert_eq!(div.field, "days.len");
}
