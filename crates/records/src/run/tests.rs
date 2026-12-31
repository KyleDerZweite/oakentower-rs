use std::path::{Path, PathBuf};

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

fn gap(reason: &str) -> RunAction {
    RunAction::Gap {
        reason: reason.to_owned(),
        details: "no confirmation".to_owned(),
    }
}

fn sample_decision() -> DecisionTrace {
    DecisionTrace {
        context: "shop".to_owned(),
        chosen: "buy iron_sword".to_owned(),
        reason: "objective".to_owned(),
        budget_gold: seen(15.0),
        constraints: vec!["objective_max_tier:iron_sword:3".to_owned()],
        candidates: vec![
            DecisionCandidate {
                kind: "buy_offer".to_owned(),
                slug: "iron_sword".to_owned(),
                tier: seen(1),
                offer_index: seen(0),
                price: seen(5.0),
                score: seen(-1.5),
                owned_board_copies: seen(1),
                owned_bench_copies: seen(0),
                selected: true,
                rejection_reason: Observed::Unavailable,
            },
            DecisionCandidate {
                kind: "reroll".to_owned(),
                rejection_reason: seen("lower_score".to_owned()),
                ..DecisionCandidate::default()
            },
        ],
        retries: seen(1),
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
        gap("lost_input"),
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
            timestamp_ms: seen(1_760_000_001_000),
            decision: seen(sample_decision()),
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
            started_at_ms: seen(1_760_000_000_000),
            custom_opponents: seen(true),
            cohort: seen("objective_capture".to_owned()),
            recorder_revision: seen("abc1234".to_owned()),
            objectives: seen(vec![RunObjective {
                kind: "item_tier".to_owned(),
                slug: "iron_sword".to_owned(),
                target_tier: seen(3),
                exact_tier: seen(true),
            }]),
            attached_mid_run: seen(false),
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
            ended_at_ms: seen(1_760_000_900_000),
            incomplete_reason: seen("abandoned_before_end".to_owned()),
            post_run_fight: seen(FightReference {
                fight_id: "oak-001".to_owned(),
                otfr_crc32: seen(7),
                ..FightReference::default()
            }),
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
    // Envelope header: major.minor.patch = 0.2.0 as little-endian u16.
    assert_eq!(bytes[4..6], [0, 0]);
    assert_eq!(bytes[6..8], [2, 0]);
    assert_eq!(bytes[8..10], [0, 0]);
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
    assert_eq!(tags, (0..=16).collect::<Vec<u8>>());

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

    // Structured major.minor.patch version gates.
    let mut newer_major = run.clone();
    newer_major[4..6].copy_from_slice(&99u16.to_le_bytes());
    assert!(matches!(
        decode::<RunRecord>(&newer_major),
        Err(WireError::UnsupportedVersion { .. })
    ));

    let mut newer_minor = run.clone();
    newer_minor[6..8].copy_from_slice(&99u16.to_le_bytes());
    assert!(matches!(
        decode::<RunRecord>(&newer_minor),
        Err(WireError::UnsupportedVersion { .. })
    ));

    let mut newer_patch = run.clone();
    newer_patch[8..10].copy_from_slice(&99u16.to_le_bytes());
    assert!(matches!(
        decode::<RunRecord>(&newer_patch),
        Err(WireError::UnsupportedVersion { .. })
    ));

    // A real pre-0.2 envelope uses the 12-byte header, flags zero and a length that
    // matches the whole file. It is reported as legacy.
    let legacy_payload = [0xFF, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00];
    let mut legacy = Vec::new();
    legacy.extend_from_slice(b"OTRR");
    legacy.extend_from_slice(&1u16.to_le_bytes()); // old monotonic version
    legacy.extend_from_slice(&0u16.to_le_bytes()); // flags
    legacy.extend_from_slice(&(legacy_payload.len() as u32).to_le_bytes());
    legacy.extend_from_slice(&legacy_payload);
    legacy.extend_from_slice(&[0u8; 4]); // CRC placeholder, checked after the legacy gate
    assert_eq!(legacy.len(), 12 + legacy_payload.len() + 4);
    assert!(matches!(
        decode::<RunRecord>(&legacy),
        Err(WireError::LegacyEnvelopeVersion { version: 1 })
    ));

    // A structured 1.0.0 file also starts with major 1, but uses the 16-byte header.
    // It must be an unsupported newer format, not the legacy-layout error.
    let mut future_v1 = Vec::new();
    future_v1.extend_from_slice(b"OTRR");
    future_v1.extend_from_slice(&1u16.to_le_bytes()); // major
    future_v1.extend_from_slice(&0u16.to_le_bytes()); // minor
    future_v1.extend_from_slice(&0u16.to_le_bytes()); // patch
    future_v1.extend_from_slice(&0u16.to_le_bytes()); // flags
    future_v1.extend_from_slice(&0u32.to_le_bytes()); // payload length
    future_v1.extend_from_slice(&[0u8; 4]); // CRC placeholder
    assert!(matches!(
        decode::<RunRecord>(&future_v1),
        Err(WireError::UnsupportedVersion { .. })
    ));
    assert!(!matches!(
        decode::<RunRecord>(&future_v1),
        Err(WireError::LegacyEnvelopeVersion { .. })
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

    // Envelope header is 16 bytes. The Header section tag is at 16 and its u32 length
    // at 17..21. Skip Header and Start to reach the Days section tag.
    let days_section = {
        let header_len = u32::from_le_bytes(bytes[17..21].try_into().unwrap()) as usize;
        let start = 21 + header_len;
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
    unknown[action_tag] = 17;
    assert!(matches!(
        decode::<RunRecord>(&with_valid_checksum(unknown)),
        Err(WireError::InvalidEnumTag {
            kind: "RunAction",
            tag: 17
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
    assert_eq!(div.location, RunLocation::Step { day: 2, step: 16 });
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

#[test]
fn validation_tracks_purchases_in_partly_observed_shops() {
    let buy = |index| RunAction::Buy {
        offer: seen(index),
        item: RunItem::new(RunItemKind::Item, "iron_sword"),
        price: Observed::Unavailable,
        to: Observed::Unavailable,
    };
    let partial = || ShopSnapshot {
        offers: vec![offer(0, RunItem::new(RunItemKind::Item, "iron_sword"), 5.0)],
        ..ShopSnapshot::default()
    };
    let show = || RunAction::ShowShop {
        source: Observed::Unavailable,
        shop: partial(),
    };
    let reroll = |shop| RunAction::Reroll {
        kind: Observed::Unavailable,
        guaranteed_lucky: Observed::Unavailable,
        cost: Observed::Unavailable,
        shop,
    };
    let with_actions = |actions: Vec<RunAction>| {
        let mut record = sample_run();
        record.days[0].steps = actions.into_iter().map(RunStep::new).collect();
        record
    };

    // Index 0 was observed, index 4 was not.
    let record = with_actions(vec![show(), buy(0), buy(4)]);
    assert_eq!(record.validate(), Ok(()));
    let record = with_actions(vec![show(), buy(0), buy(4), buy(4), buy(0)]);
    let issues = validate_run(&record).expect_err("bought twice");
    let issues: Vec<String> = issues.iter().map(ToString::to_string).collect();
    assert_eq!(
        issues,
        [
            "days[0].steps[3].action.offer: offer 4 was already purchased in this shop",
            "days[0].steps[4].action.offer: offer 0 was already purchased in this shop",
        ]
    );

    // Also without any observed shop.
    let record = with_actions(vec![buy(4), buy(4)]);
    assert_eq!(issue_fields(&record), ["days[0].steps[1].action.offer"]);

    for refresh in [
        show(),
        reroll(seen(partial())),
        reroll(Observed::Unavailable),
        gap("lost_observation"),
    ] {
        let record = with_actions(vec![show(), buy(0), buy(4), refresh, buy(0), buy(4)]);
        assert_eq!(record.validate(), Ok(()));
    }

    let target = seen(UseTarget::Offer { index: 4 });
    let record = with_actions(vec![
        show(),
        buy(4),
        RunAction::Freeze {
            target: FreezeTarget::Offer { index: 4 },
            deep: false,
            frozen: true,
        },
        RunAction::Use {
            item: RunItem::new(RunItemKind::Potion, "royal_drops"),
            target,
        },
        RunAction::Choose {
            kind: ChoiceKind::Encounter,
            source: Observed::Unavailable,
            source_instance_id: Observed::Unavailable,
            options: vec![],
            complete: false,
            cost: Observed::Unavailable,
            target,
        },
        // Not known to be empty.
        RunAction::Freeze {
            target: FreezeTarget::Offer { index: 5 },
            deep: false,
            frozen: true,
        },
    ]);
    assert_eq!(
        issue_fields(&record),
        [
            "days[0].steps[2].action.target.index",
            "days[0].steps[3].action.target.index",
            "days[0].steps[4].action.target.index",
        ]
    );
}

#[test]
fn validation_covers_merges_gaps_decisions_and_objectives() {
    let mut record = sample_run();
    if let RunAction::Merge { result, .. } = action(&mut record, 1, 2) {
        // The game can give the result a new ID.
        result.instance_id = seen(99);
    }
    assert_eq!(record.validate(), Ok(()));

    if let RunAction::Merge {
        sources, result, ..
    } = action(&mut record, 1, 2)
    {
        *sources = seen(vec![11, 0]);
        result.instance_id = seen(0);
    }
    *action(&mut record, 1, 16) = gap(" ");
    if let Observed::Observed(objectives) = &mut record.start.objectives {
        objectives[0].target_tier = seen(5);
        objectives.push(RunObjective::default());
    }
    if let Observed::Observed(decision) = &mut record.days[0].steps[0].decision {
        decision.context.clear();
        decision.budget_gold = seen(-1.0);
        decision.candidates[0].tier = seen(0);
        decision.candidates[0].price = seen(f64::INFINITY);
        decision.candidates[0].score = seen(f64::NAN);
        decision.candidates[1].kind.clear();
    }
    if let Observed::Observed(fight) = &mut record.outcome.post_run_fight {
        fight.fight_id = "match-001".to_owned();
        fight.outcome.player_hp = seen(f64::NAN);
    }
    assert_eq!(
        issue_fields(&record),
        [
            "start.objectives[0].target_tier",
            "start.objectives[1].kind",
            "start.objectives[1].slug",
            "days[0].steps[0].decision.context",
            "days[0].steps[0].decision.budget_gold",
            "days[0].steps[0].decision.candidates[0].tier",
            "days[0].steps[0].decision.candidates[0].price",
            "days[0].steps[0].decision.candidates[0].score",
            "days[0].steps[0].decision.candidates[1].kind",
            "days[1].steps[2].action.sources[1]",
            "days[1].steps[2].action.result.instance_id",
            "days[1].steps[16].action.reason",
            "outcome.post_run_fight.outcome.player_hp",
            "outcome.post_run_fight.fight_id",
        ]
    );
}

#[test]
fn diff_reports_recorded_stats_that_disappear() {
    let with_poison = |poison| {
        let mut record = sample_run();
        if let Observed::Observed(board) = &mut record.days[1].start.board {
            board.items[0].stats.poison = poison;
        }
        record
    };
    let recorded = with_poison(seen(3.0));
    let missing = with_poison(Observed::Unavailable);

    let div = diff_runs(&recorded, &missing, 0.0).expect("missing stat");
    assert_eq!(div.location, RunLocation::Day { day: 2 });
    assert_eq!(div.field, "days[1].start.board.items[0].stats.poison");
    assert_eq!((&*div.expected, &*div.actual), ("3.0", "Unavailable"));
    assert_eq!(diff_runs(&missing, &recorded, 0.0), None);
}

#[test]
fn diff_covers_metadata_decisions_and_gaps() {
    let expected = sample_run();
    // Capture-session timestamps and recorder revision do not mask gameplay diffs.
    let mut different_session = sample_run();
    different_session.start.started_at_ms = seen(999);
    different_session.start.recorder_revision = seen("other-rev".to_owned());
    different_session.days[0].steps[0].timestamp_ms = seen(1);
    different_session.outcome.ended_at_ms = seen(9_999);
    assert_eq!(diff_runs(&expected, &different_session, 0.0), None);

    let field_after = |change: fn(&mut RunRecord)| {
        let mut actual = sample_run();
        change(&mut actual);
        diff_runs(&expected, &actual, 0.0).expect("change").field
    };
    assert_eq!(
        field_after(|run| {
            if let Observed::Observed(objectives) = &mut run.start.objectives {
                objectives[0].exact_tier = seen(false);
            }
        }),
        "start.objectives[0].exact_tier"
    );
    assert_eq!(
        field_after(|run| {
            if let Observed::Observed(decision) = &mut run.days[0].steps[0].decision {
                decision.candidates[0].selected = false;
            }
        }),
        "days[0].steps[0].decision.candidates[0].selected"
    );
    assert_eq!(
        field_after(|run| run.days[1].steps[16].action = gap("other")),
        "days[1].steps[16].action.reason"
    );
    assert_eq!(
        field_after(|run| {
            if let Observed::Observed(fight) = &mut run.outcome.post_run_fight {
                fight.fight_id = "oak-002".to_owned();
            }
        }),
        "outcome.post_run_fight.fight_id"
    );
}

/// The sample run without its gap and with a regular end.
fn complete_run() -> RunRecord {
    let mut record = sample_run();
    record.days[1].steps.pop();
    record.outcome.result = seen(RunResult::Defeat);
    record.outcome.incomplete_reason = Observed::Unavailable;
    record
}

#[test]
fn completeness_of_a_whole_run() {
    let report = analyze_run_completeness(&complete_run());
    assert!(report.is_complete);
    assert!(report.has_outcome);
    assert_eq!(report.total_days, 2);
    assert_eq!(report.expected_final_day, Some(2));
    assert_eq!(report.missing_days, Vec::<u16>::new());
    assert_eq!(report.transitions, []);
    assert_eq!(
        report.coverage,
        RunCoverage {
            steps: 24,
            steps_with_timestamp: 2,
            steps_with_decision: 2,
            steps_with_progress: 2,
            complete_shops: 2,
            unobserved_shops: 1,
            // Two days, the start and the outcome.
            states: 4,
            states_with_board: 1,
            states_with_inventory: 1,
            states_with_progress: 2,
            fights: 2,
            ..RunCoverage::default()
        }
    );
    assert_eq!(report.days[0].day, 1);
    assert_eq!(report.days[0].coverage.steps, 8);
    assert_eq!(report.days[0].coverage.states, 1);
}

#[test]
fn completeness_needs_every_day_without_gaps() {
    let mut record = complete_run();
    record.days[0].steps.push(RunStep::new(gap("lost_input")));
    record.days[1].steps.push(RunStep::new(gap("lost_input")));
    record.days[1].steps.push(RunStep::new(gap("lost_fight")));
    if let RunAction::ShowShop { shop, .. } = action(&mut record, 0, 1) {
        shop.complete = false;
    }
    let report = analyze_run_completeness(&record);
    assert!(!report.is_complete);
    assert_eq!(report.coverage.gaps, 3);
    assert_eq!(report.coverage.gap_reasons["lost_input"], 2);
    assert_eq!(report.coverage.gap_reasons["lost_fight"], 1);
    assert_eq!(report.days[1].coverage.gaps, 2);
    assert_eq!(report.coverage.complete_shops, 1);
    assert_eq!(report.coverage.partial_shops, 1);

    let is_complete = |change: fn(&mut RunRecord)| {
        let mut record = complete_run();
        change(&mut record);
        analyze_run_completeness(&record).is_complete
    };
    assert!(is_complete(|_| {}));
    assert!(!is_complete(|run| run.start.attached_mid_run = seen(true)));
    assert!(!is_complete(
        |run| run.outcome.result = Observed::Unavailable
    ));
    assert!(!is_complete(
        |run| run.outcome.final_day = Observed::Unavailable
    ));
    assert!(!is_complete(|run| {
        run.outcome.incomplete_reason = seen("interrupted_recovered".to_owned());
    }));

    // Attached on day 2, with day 3 missing and the run ending on day 5.
    let mut record = complete_run();
    record.start.attached_mid_run = seen(true);
    record.days.remove(0);
    record.days.push(RunDay {
        day: 4,
        ..RunDay::default()
    });
    record.outcome.final_day = seen(5);
    let report = analyze_run_completeness(&record);
    assert!(report.attached_mid_run);
    assert!(!report.is_complete);
    assert_eq!(report.missing_days, [1, 3, 5]);
    record.outcome.final_day = Observed::Unavailable;
    let report = analyze_run_completeness(&record);
    assert_eq!(report.expected_final_day, None);
    assert_eq!(report.missing_days, [1, 3]);
}

/// Fields and steps of the notes for a day that starts with `start` and the given steps.
fn transition_fields(start: &RunState, steps: Vec<RunStep>) -> Vec<(usize, String)> {
    let mut record = complete_run();
    record.days = vec![RunDay {
        day: 1,
        start: start.clone(),
        teammate: Observed::Unavailable,
        steps,
    }];
    let notes = analyze_run_completeness(&record).transitions;
    notes.into_iter().map(|n| (n.step, n.field)).collect()
}

#[test]
fn transitions_compare_counters_with_the_action() {
    let start = RunState {
        progress: progress(10.0, 5, 1),
        ..RunState::default()
    };
    let step = |action, after| RunStep {
        after,
        ..RunStep::new(action)
    };
    let buy = || RunAction::Buy {
        offer: Observed::Unavailable,
        item: item("iron_sword", 11),
        price: seen(4.0),
        to: Observed::Unavailable,
    };
    let fight = || RunAction::Fight {
        fight: FightReference::default(),
    };
    let fields = |steps| transition_fields(&start, steps);
    let note = |step, field: &str| (step, field.to_owned());

    let ok = vec![
        step(buy(), progress(6.0, 5, 1)),
        step(fight(), progress(11.0, 4, 1)),
    ];
    assert_eq!(fields(ok), []);
    assert_eq!(
        fields(vec![step(buy(), progress(7.0, 5, 1))]),
        [note(0, "gold")]
    );
    assert_eq!(
        fields(vec![step(fight(), progress(9.0, 5, 0))]),
        [note(0, "gold"), note(0, "trophies")]
    );
    assert_eq!(
        fields(vec![step(buy(), progress(6.0, 4, 1))]),
        [note(0, "lives")]
    );

    // XP restarts with a new level.
    let trained = |xp, level| {
        let after = ProgressSnapshot {
            xp: seen(xp),
            level: seen(level),
            ..progress(6.0, 5, 1)
        };
        let train = RunAction::Train {
            cost: seen(4.0),
            xp: seen(4.0),
        };
        vec![step(train, after)]
    };
    assert_eq!(fields(trained(8.0, 2)), []);
    assert_eq!(fields(trained(0.0, 3)), []);
    assert_eq!(fields(trained(3.0, 2)), [note(0, "xp")]);

    // Neither a gap nor a missing value connects the counters around it.
    let after_gap = vec![
        step(gap("lost_input"), progress(50.0, 2, 0)),
        step(buy(), progress(46.0, 2, 0)),
    ];
    assert_eq!(fields(after_gap), []);
    let after_missing = vec![
        RunStep::new(buy()),
        step(buy(), progress(50.0, 5, 1)),
        step(buy(), progress(50.0, 5, 1)),
    ];
    assert_eq!(fields(after_missing), [note(2, "gold")]);
}

#[test]
fn acquisition_xp_checks_the_item_and_immediate_merge() {
    let start = RunState {
        progress: progress(40.0, 5, 1),
        ..RunState::default()
    };
    let fields = |slug, tier, gain, merge| {
        let after = ProgressSnapshot {
            xp: seen(4.0 + gain),
            ..progress(10.0, 5, 1)
        };
        let mut bought = item(slug, 1);
        bought.tier = tier;
        let mut steps = vec![RunStep {
            after: after.clone(),
            ..RunStep::new(RunAction::Buy {
                item: bought,
                price: seen(30.0),
                offer: Observed::Unavailable,
                to: Observed::Unavailable,
            })
        }];
        if merge {
            let mut result = item("moon_knife", 2);
            result.tier = seen(2);
            steps.push(RunStep {
                after,
                ..RunStep::new(RunAction::Merge {
                    sources: Observed::Unavailable,
                    result,
                    to: Observed::Unavailable,
                })
            });
        }
        transition_fields(&start, steps)
    };
    for (tier, gain) in [(1, 16.0), (2, 24.0), (3, 32.0)] {
        assert_eq!(fields("moon_knife", seen(tier), gain, false), []);
    }
    assert_eq!(fields("moon_knife", Observed::Unavailable, 24.0, true), []);
    let note = [(0, "xp".to_owned())];
    assert_eq!(
        fields("moon_knife", Observed::Unavailable, 17.0, true),
        note
    );
    assert_eq!(fields("moon_knife", Observed::Unavailable, 16.0, false), []);
    assert_eq!(
        fields("moon_knife", Observed::Unavailable, 17.0, false),
        note
    );
    assert_eq!(fields("moon_knife", seen(4), 16.0, false), note);
    assert_eq!(fields("moon_knife", seen(1), 23.0, false), note);
    assert_eq!(fields("iron_sword", seen(1), 16.0, false), note);
}

#[test]
fn daily_income_can_settle_with_an_automatic_merge() {
    let notes = |day, gold, gain, decision| {
        let mut record = complete_run();
        record.days = vec![RunDay {
            day,
            start: RunState {
                progress: progress(10.0, 5, 1),
                ..RunState::default()
            },
            steps: vec![RunStep {
                after: ProgressSnapshot {
                    xp: seen(4.0 + gain),
                    ..progress(gold, 5, 1)
                },
                decision,
                ..RunStep::new(RunAction::Merge {
                    sources: Observed::Unavailable,
                    result: item("iron_sword", 4),
                    to: Observed::Unavailable,
                })
            }],
            ..RunDay::default()
        }];
        analyze_run_completeness(&record).transitions.len()
    };
    for gain in [0.0, 8.0, 12.0, 24.0, 28.0] {
        assert_eq!(notes(2, 15.0, gain, Observed::Unavailable), 0);
    }
    assert_eq!(notes(1, 15.0, 8.0, Observed::Unavailable), 1);
    assert_eq!(notes(2, 14.0, 8.0, Observed::Unavailable), 1);
    assert_eq!(notes(2, 15.0, 9.0, Observed::Unavailable), 1);
    assert_eq!(notes(2, 15.0, 8.0, seen(sample_decision())), 1);
}

#[test]
fn a_recorded_day_start_explains_only_the_daily_payout() {
    let fields = |source: Observed<String>, gold, gain| {
        let start = RunState {
            progress: progress(10.0, 5, 1),
            ..RunState::default()
        };
        let step = RunStep {
            after: ProgressSnapshot {
                xp: seen(4.0 + gain),
                ..progress(gold, 5, 1)
            },
            ..RunStep::new(RunAction::Effect { source })
        };
        transition_fields(&start, vec![step])
    };
    let day_start = || seen("day_start".to_owned());
    for gain in [8.0, 12.0, 24.0, 28.0] {
        assert_eq!(fields(day_start(), 15.0, gain), []);
    }
    assert_eq!(fields(day_start(), 15.0, 9.0), [(0, "xp".to_owned())]);
    assert_eq!(fields(day_start(), 14.0, 8.0), [(0, "gold".to_owned())]);
    assert_eq!(fields(Observed::Unavailable, 14.0, 9.0), []);
}

#[test]
fn transitions_track_owned_items() {
    let start = RunState {
        board: seen(sample_board(100.0, 11, "iron_sword")),
        inventory: seen(vec![InventoryItem {
            index: seen(0),
            item: item("rusty_dagger", 13),
        }]),
        ..RunState::default()
    };
    let sell = |id| {
        RunStep::new(RunAction::Sell {
            item: item("iron_sword", id),
            price: Observed::Unavailable,
            from: Observed::Unavailable,
        })
    };
    let merge = |sources, result| {
        RunStep::new(RunAction::Merge {
            sources: seen(sources),
            result: item("iron_sword", result),
            to: Observed::Unavailable,
        })
    };
    let effect = |changes| RunStep {
        changes,
        ..RunStep::new(RunAction::Effect {
            source: Observed::Unavailable,
        })
    };
    let note = |step, field: &str| (step, field.to_owned());

    let steps = vec![merge(vec![11, 13], 50), sell(50)];
    assert_eq!(transition_fields(&start, steps), []);
    let steps = vec![sell(11), sell(11), merge(vec![13, 70], 13)];
    assert_eq!(
        transition_fields(&start, steps),
        [note(1, "item.instance_id"), note(2, "sources[1]")]
    );
    let added = seen(vec![ItemChange::Added {
        item: item("bomb", 60),
        to: Observed::Unavailable,
    }]);
    let steps = vec![effect(added), sell(60), sell(61)];
    assert_eq!(
        transition_fields(&start, steps),
        [note(2, "item.instance_id")]
    );

    // Items can have been added unseen.
    for unknown in [
        effect(Observed::Unavailable),
        RunStep::new(gap("lost_input")),
    ] {
        assert_eq!(transition_fields(&start, vec![unknown, sell(99)]), []);
    }
    let no_inventory = RunState {
        inventory: Observed::Unavailable,
        ..start
    };
    assert_eq!(transition_fields(&no_inventory, vec![sell(99)]), []);
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = format!("oakentower_records_{name}_{}", std::process::id());
        let path = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("the_oak")).expect("create temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fight_links_are_compared_with_their_files() {
    let dir = TempDir::new("links");
    let fight_on = |id: &str, day| {
        let mut fight = sample_fight();
        fight.header.match_id = id.to_owned();
        fight.initial.day = seen(day);
        fight
    };
    let save = |fight: &FightRecord, folder: &Path| {
        let path = folder.join(format!("{}.otfr", fight.header.match_id));
        write_to_path(fight, path).expect("write fight");
    };
    let link = |fight: &FightRecord| FightReference::from_fight(fight).expect("link fight");
    // Links all fights on day 1.
    let status_of = |fights: Vec<FightReference>, post_run: Observed<FightReference>| {
        let mut record = complete_run();
        record.days.truncate(1);
        record.days[0].steps = fights
            .into_iter()
            .map(|fight| RunStep::new(RunAction::Fight { fight }))
            .collect();
        record.outcome.post_run_fight = post_run;
        verify_fight_links(&record, &dir.0)
    };
    let status = |fight| {
        status_of(vec![fight], Observed::Unavailable)
            .links
            .remove(0)
            .status
    };
    let mismatched_fields = |fight| match status(fight) {
        FightLinkStatus::Mismatched(issues) => {
            issues.into_iter().map(|issue| issue.field).collect()
        }
        other => panic!("expected a mismatch, found {other:?}"),
    };

    let good = fight_on("good", 1);
    save(&good, &dir.0);
    let oak = fight_on("oak", 2);
    save(&oak, &dir.0.join("the_oak"));
    let absent = fight_on("absent", 1);
    let report = status_of(vec![link(&good), link(&absent)], seen(link(&oak)));
    let found: Vec<_> = report.links.iter().map(|l| (l.day, &l.status)).collect();
    assert_eq!(
        found,
        [
            (Some(1), &FightLinkStatus::Matched),
            (Some(1), &FightLinkStatus::Missing),
            (None, &FightLinkStatus::Matched),
        ]
    );
    assert_eq!((report.matched(), report.missing()), (2, 1));
    assert_eq!((report.mismatched(), report.unavailable()), (0, 0));
    assert!(!report.is_ok());
    // Only the post-run fight can be in the subfolder.
    assert_eq!(status(link(&oak)), FightLinkStatus::Missing);

    let other_checksum = FightReference {
        otfr_crc32: seen(1),
        ..link(&good)
    };
    let fields: Vec<String> = mismatched_fields(other_checksum);
    assert_eq!(fields, ["otfr_crc32"]);

    let mut other = fight_on("other", 3);
    other.header.game_version = "v0.0.1".to_owned();
    other.header.build_digest = [1; 32];
    save(&other, &dir.0);
    let fields: Vec<String> = mismatched_fields(link(&other));
    assert_eq!(
        fields,
        ["header.game_version", "header.build_digest", "initial.day"]
    );

    // An unknown build or day is not compared.
    let mut unknown = fight_on("unknown", 1);
    unknown.header.build_digest = [0; 32];
    unknown.initial.day = Observed::Unavailable;
    save(&unknown, &dir.0);
    assert_eq!(status(link(&unknown)), FightLinkStatus::Matched);

    // The post-run fight cannot be earlier than the final day.
    let early = fight_on("early", 1);
    save(&early, &dir.0);
    let report = status_of(vec![], seen(link(&early)));
    assert_eq!(report.mismatched(), 1);

    std::fs::write(dir.0.join("broken.otfr"), b"OTFR").expect("write broken file");
    let no_checksum = |fight_id: &str| FightReference {
        fight_id: fight_id.to_owned(),
        ..FightReference::default()
    };
    for (reference, reason) in [
        (link(&fight_on("broken", 1)), "decode failed"),
        (no_checksum("good"), "no checksum"),
        (no_checksum("absent"), "not recorded"),
        (link(&fight_on("../good", 1)), "not a valid file name"),
        (link(&fight_on("/good", 1)), "not a valid file name"),
    ] {
        match status(reference) {
            FightLinkStatus::Unavailable(found) => assert!(found.contains(reason), "{found}"),
            other => panic!("expected {reason:?}, found {other:?}"),
        }
    }
}

#[test]
fn run_record_serializes_to_json() {
    let json = serde_json::to_string(&sample_run()).expect("run record serializes");
    assert!(json.contains("\"days\""));
    assert!(json.contains("\"steps\""));
}
