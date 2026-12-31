//! Binary and JSON record formats for Oaken Tower captures.
//!
//! Generic wire framing, provenance, board snapshots, and validation/diff primitives live at
//! the crate root and are shared by [`fight`] (`.otfr` fight records and JSON fight
//! observations) and [`run`] (`.otrr` run records).

pub mod board;
pub mod check;
pub mod fight;
pub mod observed;
pub mod provenance;
pub mod run;
pub mod wire;

pub use board::{
    BoardSnapshot, EncounterChoice, ItemSnapshot, NumericTag, PrngSnapshot, RecordedStats,
    SlotSnapshot, validate_board,
};
pub use check::{Divergence, Issue};
pub use fight::{
    CombatEvent, EventKind, EventPhase, FightDivergence, FightLocation, FightObservation,
    FightRecord, FightSection, FinalState, FrameTime, InitialState, ItemResult, ItemSample,
    KnownDifference, OBSERVATION_SCHEMA_VERSION, OTFR_FORMAT_VERSION, OTFR_MAGIC, ObservationMeta,
    ObservationSource, ObservationWinner, ObservedItem, ObservedItemStats, ObservedSide,
    ObservedSlot, OutcomeWinner, ReplayError, ReplayOutput, ReplaySimulator, ReplaySummary,
    ResolvedItemDefaults, Side, TickSample, TowerSample, VitalSnapshot, diff_events, diff_fights,
    diff_outcome, diff_ticks, normalize_game_version, validate_fight, verify_replay,
};
pub use observed::Observed;
pub use provenance::{BuildHeader, CaptureSource};
pub use run::{
    ChoiceKind, ChoiceOption, ChoiceValue, CostKind, DayCoverage, DecisionCandidate, DecisionTrace,
    FightLink, FightLinkReport, FightLinkStatus, FightReference, FreezeTarget, InventoryItem,
    ItemChange, ItemLocation, OTRR_FORMAT_VERSION, OTRR_MAGIC, ProgressSnapshot, RunAction,
    RunCompletenessReport, RunCoverage, RunDay, RunDivergence, RunEffect, RunItem, RunItemKind,
    RunLocation, RunObjective, RunOutcome, RunRecord, RunResult, RunSection, RunStart, RunState,
    RunStep, ShopOffer, ShopSnapshot, TransitionNote, UseTarget, analyze_run_completeness,
    diff_runs, validate_run, verify_fight_links,
};
pub use wire::{
    BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, CHECKSUM_LEN, ENVELOPE_HEADER_LEN,
    EOF_SECTION_TAG, FormatVersion, LEGACY_ENVELOPE_VERSION, MAX_COLLECTION_LEN, MAX_SECTION_LEN,
    MAX_STRING_LEN, Record, SectionReader, SectionWriter, WireError, crc32, decode, encode,
    read_from, read_from_path, write_to, write_to_path,
};

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use oakentower_model::Rotation;

    use super::*;

    pub(crate) fn sample_board(hp: f64, item_id: u64, slug: &str) -> BoardSnapshot {
        BoardSnapshot {
            hp,
            max_hp: hp,
            shield: 5.0,
            level: Observed::Observed(6),
            shock_damage: Observed::Observed(25.0),
            slots: vec![
                SlotSnapshot {
                    index: 0,
                    slot_kind: Observed::Observed("damage".to_owned()),
                    stat: Observed::Observed(11.0),
                    position: Observed::Observed((120.5, 240.0)),
                },
                SlotSnapshot {
                    index: 1,
                    ..SlotSnapshot::default()
                },
            ],
            items: vec![
                ItemSnapshot {
                    instance_id: item_id,
                    slug: slug.to_owned(),
                    slot_index: 0,
                    tier: 2,
                    cooldown: 1.5,
                    base_cooldown: 2.0,
                    damage: 14.0,
                    crit_percent: 25.0,
                    position: Observed::Observed((120.5, 240.0)),
                    rotation: Observed::Observed(Rotation::Left),
                    granted_tags: Observed::Observed(vec!["Sword".to_owned()]),
                    ..ItemSnapshot::default()
                }
                .with_stats([
                    ("multicast", 1.0),
                    ("poison", 3.0),
                    ("projectile_speed", 18.0),
                ]),
            ],
            encounters: Observed::Observed(vec![
                EncounterChoice {
                    day: Observed::Observed(3),
                    slug: "perk4".to_owned(),
                },
                EncounterChoice::new("priest1"),
            ]),
        }
    }

    pub(crate) fn sample_fight() -> FightRecord {
        let prng_words = [
            0x1111_2222,
            0x3333_4444,
            0x5555_6666,
            0x7777_8888,
            0x9999_AAAA,
            0xBBBB_CCCC,
            0xDDDD_EEEE,
            0xFFFF_0000,
            1,
            2,
            3,
            4,
            5,
            6,
            7,
            8,
        ];

        FightRecord {
            header: BuildHeader {
                game_version: "v0.6.5.6".to_owned(),
                build_digest: [0xAB; 32],
                capture_source: CaptureSource::Recorded,
                captured_at_unix_ms: 1_760_000_000_000,
                match_id: "match-001".to_owned(),
                notes: "recorded combat".to_owned(),
            },
            initial: InitialState {
                room_speed: 60,
                speedup: 1,
                day: Observed::Observed(4),
                encounter_kind: Observed::Observed("pvp".to_owned()),
                packs: Observed::Observed(vec!["fairy".to_owned(), "moon".to_owned()]),
                frame_times: vec![
                    FrameTime {
                        tick: 1,
                        fps: 60.0,
                        delta_time_us: 16_667.0,
                    },
                    FrameTime {
                        tick: 3,
                        fps: 58.0,
                        delta_time_us: 17_241.0,
                    },
                ],
                prng: PrngSnapshot {
                    words: Observed::Observed(prng_words),
                    cursor: Observed::Observed(3),
                    saved_seed: Observed::Observed(0xCAFE_BABE),
                },
                player: sample_board(100.0, 1001, "iron_sword"),
                opponent: sample_board(90.0, 2001, "rusty_dagger"),
                particle_carry: Observed::Unavailable,
            },
            events: Observed::Observed(vec![
                CombatEvent {
                    tick: 0,
                    order: 0,
                    phase: EventPhase::StartOfCombat,
                    side: Side::Both,
                    kind: EventKind::PrngCheckpoint {
                        words: Observed::Observed(prng_words),
                        cursor: Observed::Observed(3),
                    },
                    before: VitalSnapshot {
                        player_hp: Observed::Observed(100.0),
                        player_shield: Observed::Observed(5.0),
                        opponent_hp: Observed::Observed(90.0),
                        opponent_shield: Observed::Observed(5.0),
                    },
                    after: VitalSnapshot {
                        player_hp: Observed::Observed(100.0),
                        player_shield: Observed::Observed(5.0),
                        opponent_hp: Observed::Observed(90.0),
                        opponent_shield: Observed::Observed(5.0),
                    },
                    prng_cursor: Observed::Observed(3),
                },
                CombatEvent {
                    tick: 90,
                    order: 0,
                    phase: EventPhase::Trigger,
                    side: Side::Player,
                    kind: EventKind::Trigger {
                        source_instance_id: Observed::Observed(1001),
                        source_slug: Observed::Observed("iron_sword".to_owned()),
                        multicast_index: Observed::Observed(0),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 90,
                    order: 1,
                    phase: EventPhase::Trigger,
                    side: Side::Player,
                    kind: EventKind::ProjectileSpawn {
                        projectile_id: Observed::Observed(5001),
                        source_instance_id: Observed::Observed(1001),
                        target_side: Side::Opponent,
                        damage: Observed::Observed(14.0),
                        is_crit: Observed::Observed(false),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Observed(4),
                },
                CombatEvent {
                    tick: 105,
                    order: 0,
                    phase: EventPhase::ProjectileImpact,
                    side: Side::Opponent,
                    kind: EventKind::ProjectileImpact {
                        projectile_id: Observed::Observed(5001),
                        source_instance_id: Observed::Observed(1001),
                        target_side: Side::Opponent,
                        damage: Observed::Observed(14.0),
                        is_crit: Observed::Observed(false),
                        shield_absorbed: Observed::Observed(5.0),
                    },
                    before: VitalSnapshot {
                        player_hp: Observed::Observed(100.0),
                        player_shield: Observed::Observed(5.0),
                        opponent_hp: Observed::Observed(90.0),
                        opponent_shield: Observed::Observed(5.0),
                    },
                    after: VitalSnapshot {
                        player_hp: Observed::Observed(100.0),
                        player_shield: Observed::Observed(5.0),
                        opponent_hp: Observed::Observed(81.0),
                        opponent_shield: Observed::Observed(0.0),
                    },
                    prng_cursor: Observed::Observed(4),
                },
                CombatEvent {
                    tick: 105,
                    order: 1,
                    phase: EventPhase::StatusTick,
                    side: Side::Opponent,
                    kind: EventKind::StatusApply {
                        source_instance_id: Observed::Observed(1001),
                        target_side: Side::Opponent,
                        status: "poison".to_owned(),
                        stacks: Observed::Observed(3.0),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 120,
                    order: 0,
                    phase: EventPhase::StatusTick,
                    side: Side::Opponent,
                    kind: EventKind::StatusTick {
                        target_side: Side::Opponent,
                        status: "poison".to_owned(),
                        stacks: Observed::Observed(3.0),
                        amount: Observed::Observed(3.0),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot {
                        player_hp: Observed::Unavailable,
                        player_shield: Observed::Unavailable,
                        opponent_hp: Observed::Observed(78.0),
                        opponent_shield: Observed::Observed(0.0),
                    },
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 120,
                    order: 1,
                    phase: EventPhase::Trigger,
                    side: Side::Player,
                    kind: EventKind::DirectDamage {
                        source_instance_id: Observed::Observed(1001),
                        target_side: Side::Opponent,
                        amount: Observed::Observed(10.0),
                        is_crit: Observed::Observed(true),
                        shield_absorbed: Observed::Observed(0.0),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Observed(5),
                },
                CombatEvent {
                    tick: 121,
                    order: 0,
                    phase: EventPhase::Trigger,
                    side: Side::Player,
                    kind: EventKind::Heal {
                        source_instance_id: Observed::Unavailable,
                        target_side: Side::Player,
                        amount: Observed::Observed(4.0),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 121,
                    order: 1,
                    phase: EventPhase::Trigger,
                    side: Side::Player,
                    kind: EventKind::ShieldGain {
                        source_instance_id: Observed::Observed(1001),
                        target_side: Side::Player,
                        amount: Observed::Observed(6.0),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 122,
                    order: 0,
                    phase: EventPhase::StepEnd,
                    side: Side::Opponent,
                    kind: EventKind::Cleanse {
                        source_instance_id: Observed::Unavailable,
                        target_side: Side::Opponent,
                        status: Observed::Observed("poison".to_owned()),
                        stacks_removed: Observed::Observed(1.0),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 122,
                    order: 1,
                    phase: EventPhase::Trigger,
                    side: Side::Player,
                    kind: EventKind::Multicast {
                        source_instance_id: Observed::Observed(1001),
                        count: Observed::Observed(2),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 1800,
                    order: 0,
                    phase: EventPhase::SuddenDeath,
                    side: Side::Environment,
                    kind: EventKind::SuddenDeathTick {
                        target_side: Side::Opponent,
                        damage: Observed::Observed(68.0),
                        tick_index: Observed::Observed(1),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 1800,
                    order: 1,
                    phase: EventPhase::StepEnd,
                    side: Side::Environment,
                    kind: EventKind::Custom {
                        name: "marker".to_owned(),
                        value: Observed::Observed(42.5),
                        note: "extra diagnostic".to_owned(),
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot::default(),
                    prng_cursor: Observed::Unavailable,
                },
                CombatEvent {
                    tick: 1800,
                    order: 2,
                    phase: EventPhase::CombatEnd,
                    side: Side::Opponent,
                    kind: EventKind::Death {
                        target_side: Side::Opponent,
                    },
                    before: VitalSnapshot::default(),
                    after: VitalSnapshot {
                        player_hp: Observed::Observed(100.0),
                        player_shield: Observed::Observed(11.0),
                        opponent_hp: Observed::Observed(0.0),
                        opponent_shield: Observed::Observed(0.0),
                    },
                    prng_cursor: Observed::Observed(5),
                },
            ]),
            outcome: FinalState {
                winner: Observed::Observed(OutcomeWinner::Player),
                final_tick: Observed::Observed(1800),
                tie_breaker_used: Observed::Observed(false),
                player_hp: Observed::Observed(100.0),
                player_shield: Observed::Observed(11.0),
                opponent_hp: Observed::Observed(0.0),
                opponent_shield: Observed::Observed(0.0),
                items: vec![ItemResult {
                    side: Side::Player,
                    instance_id: 1001,
                    triggers: Observed::Observed(3),
                    damage: Observed::Observed(90.0),
                    shield: Observed::Observed(0.0),
                    heal: Observed::Unavailable,
                }],
            },
            ticks: vec![
                sample_tick(0, 90.0, 0.0),
                sample_tick(105, 81.0, 2.0),
                sample_tick(1800, 0.0, 0.0),
            ],
        }
    }

    fn sample_tick(tick: u32, opponent_hp: f64, poison: f64) -> TickSample {
        TickSample {
            tick,
            prng_words: Observed::Observed([tick; 16]),
            prng_cursor: Observed::Observed(5),
            player: TowerSample {
                hp: Observed::Observed(100.0),
                max_hp: Observed::Observed(120.0),
                ..TowerSample::default()
            },
            opponent: TowerSample {
                hp: Observed::Observed(opponent_hp),
                shield: Observed::Observed(1.0),
                bleed: Observed::Observed(3.0),
                burn: Observed::Observed(4.0),
                poison: Observed::Observed(poison),
                shock: Observed::Observed(5.0),
                ..TowerSample::default()
            },
            items: vec![ItemSample {
                instance_id: 1001,
                cooldown_ticks: Observed::Observed(30.0),
                freeze_ticks: Observed::Observed(0.0),
                charges: Observed::Unavailable,
                damage: Observed::Observed(15.0),
            }],
        }
    }

    fn events_mut(record: &mut FightRecord) -> &mut Vec<CombatEvent> {
        record.events.as_mut().into_option().expect("events")
    }

    #[test]
    fn records_serialize_to_json_with_null_for_missing() {
        let fight = sample_fight();
        let value = serde_json::to_value(&fight).expect("fight record serializes");
        assert!(value.is_object());
        assert_eq!(
            serde_json::to_value(Observed::<u32>::Unavailable).unwrap(),
            serde_json::Value::Null
        );
        assert_eq!(
            serde_json::to_value(Observed::<u32>::Observed(7)).unwrap(),
            serde_json::json!(7)
        );
    }

    #[test]
    fn binary_round_trip_buffer_stream_and_file() {
        let record = sample_fight();
        assert_eq!(record.validate(), Ok(()));

        let encoded = encode(&record).expect("encode fight record");
        assert_eq!(&encoded[..4], &OTFR_MAGIC);
        assert_eq!(
            u16::from_le_bytes([encoded[4], encoded[5]]),
            OTFR_FORMAT_VERSION.major
        );
        assert_eq!(
            u16::from_le_bytes([encoded[6], encoded[7]]),
            OTFR_FORMAT_VERSION.minor
        );
        assert_eq!(
            u16::from_le_bytes([encoded[8], encoded[9]]),
            OTFR_FORMAT_VERSION.patch
        );

        let decoded: FightRecord = decode(&encoded).expect("decode fight record");
        assert_eq!(decoded, record);

        let mut stream_buf = Vec::new();
        write_to(&record, &mut stream_buf).expect("write fight record");
        assert_eq!(stream_buf, encoded);

        let from_stream: FightRecord = read_from(Cursor::new(&stream_buf)).expect("read record");
        assert_eq!(from_stream, record);

        let mut tmp_path = std::env::temp_dir();
        tmp_path.push(format!(
            "oakentower_records_test_{}.otfr",
            std::process::id()
        ));
        write_to_path(&record, &tmp_path).expect("write to path");
        let from_file: FightRecord = read_from_path(&tmp_path).expect("read from path");
        let _ = std::fs::remove_file(&tmp_path);
        assert_eq!(from_file, record);
    }

    #[test]
    fn particle_carry_is_optional_and_leaves_older_files_unchanged() {
        let mut fight = sample_fight();
        let without = encode(&fight).unwrap();
        assert_eq!(
            decode::<FightRecord>(&without).unwrap().initial,
            fight.initial
        );

        fight.initial.particle_carry = Observed::Observed(0.25);
        let with = encode(&fight).unwrap();
        // One tag byte and an f64.
        assert_eq!(with.len(), without.len() + 9);
        let decoded: FightRecord = decode(&with).unwrap();
        assert_eq!(decoded.initial.particle_carry, Observed::Observed(0.25));

        for carry in [-0.1, 1.0, f64::NAN] {
            fight.initial.particle_carry = Observed::Observed(carry);
            let issues = validate_fight(&fight).unwrap_err();
            assert_eq!(issues[0].field, "initial.particle_carry");
        }
    }

    #[test]
    fn stats_use_their_field_and_other_keys_an_extra_tag() {
        let mut item = ItemSnapshot::default();
        for key in RecordedStats::KEYS {
            assert_eq!(item.stat(key), Observed::Unavailable, "{key}");
            item.set_stat(key, 0.0);
            assert_eq!(item.stat(key), Observed::Observed(0.0), "{key}");
        }
        assert!(item.extra_tags.is_empty());

        item.set_stat("projectile_speed", 18.0);
        item.set_stat("projectile_speed", 20.0);
        assert_eq!(item.stat("projectile_speed"), Observed::Observed(20.0));
        assert_eq!(item.extra_tags.len(), 1);
        assert_eq!(item.stat("projectile_scale"), Observed::Unavailable);
    }

    #[test]
    fn perks_are_the_numbered_encounter_choices() {
        let mut board = sample_board(100.0, 1, "iron_sword");
        assert_eq!(board.perks().collect::<Vec<_>>(), ["perk4"]);
        assert!(board.has_encounter("Perk4"));
        assert!(board.has_encounter("priest1"));
        assert!(!board.has_encounter("perk"));

        board.encounters = Observed::Unavailable;
        assert_eq!(board.perks().count(), 0);
        assert!(!board.has_encounter("perk4"));
    }

    #[test]
    fn rejects_corruption_and_checksum_mismatch() {
        let record = sample_fight();
        let encoded = encode(&record).expect("encode");

        // Bad magic
        let mut bad_magic = encoded.clone();
        bad_magic[0] = b'X';
        assert!(matches!(
            decode::<FightRecord>(&bad_magic),
            Err(WireError::InvalidMagic { .. })
        ));

        // Unsupported major version.
        let mut bad_version = encoded.clone();
        bad_version[4..6].copy_from_slice(&99u16.to_le_bytes());
        assert!(matches!(
            decode::<FightRecord>(&bad_version),
            Err(WireError::UnsupportedVersion { found, .. }) if found.major == 99
        ));

        // Unsupported flags. The flags u16 starts after magic and three version u16s.
        let mut bad_flags = encoded.clone();
        bad_flags[10..12].copy_from_slice(&1u16.to_le_bytes());
        assert!(matches!(
            decode::<FightRecord>(&bad_flags),
            Err(WireError::UnsupportedFlags(1))
        ));

        // Flipped payload bit triggers checksum mismatch
        let mut flipped = encoded.clone();
        let mid = flipped.len() / 2;
        flipped[mid] ^= 0x01;
        assert!(matches!(
            decode::<FightRecord>(&flipped),
            Err(WireError::ChecksumMismatch { .. })
        ));

        // Truncated payload
        let truncated = &encoded[..encoded.len() - 10];
        assert!(matches!(
            decode::<FightRecord>(truncated),
            Err(WireError::UnexpectedEof { .. })
        ));

        // Trailing bytes
        let mut trailing = encoded.clone();
        trailing.push(0x42);
        assert!(matches!(
            decode::<FightRecord>(&trailing),
            Err(WireError::TrailingBytes { remaining: 1 })
        ));

        // Too short for envelope
        assert!(matches!(
            decode::<FightRecord>(&[0u8; 8]),
            Err(WireError::UnexpectedEof { .. })
        ));
    }

    #[test]
    fn validation_catches_structural_and_domain_violations() {
        let mut record = sample_fight();
        record.header.game_version = "   ".to_owned();
        record.initial.room_speed = 0;
        record.initial.speedup = 3;
        record.initial.prng.cursor = Observed::Observed(16);
        record.initial.player.slots.push(SlotSnapshot {
            index: 0,
            stat: Observed::Observed(f64::INFINITY),
            ..SlotSnapshot::default()
        });
        record.initial.player.items[0].set_stat("heal", f64::NAN);
        record.initial.player.shock_damage = Observed::Observed(-1.0);
        let events = events_mut(&mut record);
        events[2].tick = events[1].tick;
        events[2].order = events[1].order; // duplicate (tick, order)
        events[3].prng_cursor = Observed::Observed(20);
        record.outcome.final_tick = Observed::Observed(10); // < last event tick 1800
        record.outcome.player_hp = Observed::Observed(f64::NAN);

        let issues = validate_fight(&record).expect_err("expected validation errors");
        let fields: Vec<&str> = issues.iter().map(|i| i.field.as_str()).collect();
        assert!(fields.contains(&"header.game_version"));
        assert!(fields.contains(&"initial.room_speed"));
        assert!(fields.contains(&"initial.speedup"));
        assert!(fields.contains(&"initial.prng.cursor"));
        assert!(fields.contains(&"initial.player.slots[2].index"));
        assert!(fields.contains(&"initial.player.slots[2].stat"));
        assert!(fields.contains(&"initial.player.items[0].stats.heal"));
        assert!(fields.contains(&"initial.player.shock_damage"));
        assert!(fields.contains(&"events[2]"));
        assert!(fields.contains(&"events[3].prng_cursor"));
        assert!(fields.contains(&"outcome.final_tick"));
        assert!(fields.contains(&"outcome.player_hp"));
    }

    #[test]
    fn unavailable_expected_fields_are_skipped_in_diff() {
        let mut expected = sample_fight();
        let actual = sample_fight();

        events_mut(&mut expected)[0].before.player_hp = Observed::Unavailable;
        events_mut(&mut expected)[0].prng_cursor = Observed::Unavailable;
        expected.outcome.player_shield = Observed::Unavailable;
        expected.outcome.tie_breaker_used = Observed::Unavailable;

        assert_eq!(diff_fights(&expected, &actual, 1e-6), None);

        let mut actual_missing = sample_fight();
        actual_missing.outcome.winner = Observed::Unavailable;
        let div = diff_fights(&expected, &actual_missing, 1e-6).expect("expected divergence");
        assert_eq!(div.location.phase, EventPhase::CombatEnd);
        assert_eq!(div.field, "outcome.winner");
        assert_eq!(div.actual, "Unavailable");
    }

    #[test]
    fn first_divergence_reports_earliest_mismatch_and_respects_tolerance() {
        let expected = sample_fight();
        let mut actual = sample_fight();

        // Within float tolerance -> no divergence
        events_mut(&mut actual)[3].after.opponent_hp = Observed::Observed(81.0 + 1e-7);
        assert_eq!(diff_fights(&expected, &actual, 1e-6), None);

        // Introduce two mismatches: one at events[3] and one at outcome.player_hp
        events_mut(&mut actual)[3].after.opponent_hp = Observed::Observed(79.5);
        actual.outcome.player_hp = Observed::Observed(50.0);

        let div = diff_fights(&expected, &actual, 1e-6).expect("expected divergence");
        assert_eq!(div.location.phase, EventPhase::ProjectileImpact);
        assert_eq!(div.location.tick, 105);
        assert_eq!(div.location.order, 0);
        assert_eq!(div.field, "events[3].after.opponent_hp");
        assert_eq!(div.expected, "81");
        assert_eq!(div.actual, "79.5");

        // Length mismatch
        let mut shorter = sample_fight();
        events_mut(&mut shorter).pop();
        let len_div = diff_events(expected.events(), shorter.events(), 1e-6).expect("len mismatch");
        assert_eq!(len_div.field, "events.len");
        assert_eq!(len_div.location.tick, 1800);
        assert_eq!(len_div.location.order, 2);
    }

    #[test]
    fn diff_outcome_compares_negative_overkill_hp_directly() {
        let expected = FinalState {
            opponent_hp: Observed::Observed(-25.0),
            ..FinalState::default()
        };
        let matching = FinalState {
            opponent_hp: Observed::Observed(-25.0),
            ..FinalState::default()
        };
        let clamped = FinalState {
            opponent_hp: Observed::Observed(0.0),
            ..FinalState::default()
        };
        assert_eq!(diff_outcome(&expected, &matching, 1e-6), None);
        let div = diff_outcome(&expected, &clamped, 1e-6).expect("clamped 0 must diverge from -25");
        assert_eq!(div.field, "outcome.opponent_hp");
        assert_eq!(div.expected, "-25");
        assert_eq!(div.actual, "0");
    }

    struct MockSimulator {
        damage_offset: f64,
        fail_with: Option<&'static str>,
        saw_initial_room_speed: u32,
    }

    impl ReplaySimulator for MockSimulator {
        type Error = &'static str;

        fn simulate(&mut self, initial: &InitialState) -> Result<ReplayOutput, Self::Error> {
            if let Some(err) = self.fail_with {
                return Err(err);
            }
            self.saw_initial_room_speed = initial.room_speed;
            let base = sample_fight();
            let mut events = base.events().to_vec();
            if self.damage_offset != 0.0
                && let EventKind::ProjectileImpact {
                    damage: Observed::Observed(ref mut dmg),
                    ..
                } = events[3].kind
            {
                *dmg += self.damage_offset;
            }
            Ok(ReplayOutput {
                events,
                ticks: base.ticks,
                outcome: base.outcome,
            })
        }
    }

    #[test]
    fn verify_replay_handles_match_divergence_and_simulator_error() {
        let record = sample_fight();

        let mut matching_sim = MockSimulator {
            damage_offset: 0.0,
            fail_with: None,
            saw_initial_room_speed: 0,
        };
        let summary = verify_replay(&record, &mut matching_sim, 1e-6).expect("replay should match");
        assert_eq!(matching_sim.saw_initial_room_speed, 60);
        assert_eq!(summary.events_compared, record.events().len());
        assert_eq!(summary.final_tick, Observed::Observed(1800));
        assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));

        let mut diverging_sim = MockSimulator {
            damage_offset: 2.0,
            fail_with: None,
            saw_initial_room_speed: 0,
        };
        let err =
            verify_replay(&record, &mut diverging_sim, 1e-6).expect_err("replay should diverge");
        let ReplayError::Divergence(div) = err else {
            panic!("expected divergence, got {err:?}");
        };
        assert_eq!(div.location.phase, EventPhase::ProjectileImpact);
        assert_eq!(div.location.tick, 105);
        assert_eq!(div.location.order, 0);
        assert_eq!(div.field, "events[3].kind.damage");
        assert_eq!(div.expected, "14");
        assert_eq!(div.actual, "16");

        let mut failing_sim = MockSimulator {
            damage_offset: 0.0,
            fail_with: Some("bad setup"),
            saw_initial_room_speed: 0,
        };
        let sim_err =
            verify_replay(&record, &mut failing_sim, 1e-6).expect_err("replay should fail");
        assert_eq!(sim_err, ReplayError::Simulator("bad setup"));
    }

    #[test]
    fn validation_rejects_slot_indices_above_5() {
        let mut record = sample_fight();
        record.initial.opponent.slots[0].index = 7;
        record.initial.opponent.items[0].slot_index = 7;
        let issues = validate_fight(&record).expect_err("expected validation errors");
        let fields: Vec<&str> = issues.iter().map(|issue| issue.field.as_str()).collect();
        assert_eq!(
            fields,
            [
                "initial.opponent.slots[0].index",
                "initial.opponent.items[0].slot_index"
            ]
        );
    }

    #[test]
    fn a_record_without_events_is_compared_by_its_ticks() {
        let mut expected = sample_fight();
        expected.events = Observed::Unavailable;
        let decoded: FightRecord = decode(&encode(&expected).unwrap()).unwrap();
        assert_eq!(decoded, expected);

        let mut actual = sample_fight();
        // A tick that was not observed does not count as a difference.
        actual.ticks.insert(1, sample_tick(50, 90.0, 7.0));
        assert_eq!(diff_fights(&expected, &actual, 1e-6), None);

        actual.ticks[2].opponent.poison = Observed::Observed(3.0);
        let div = diff_fights(&expected, &actual, 1e-6).expect("poison differs");
        assert_eq!(div.location.tick, 105);
        assert_eq!(div.field, "tick.opponent.poison");
        assert_eq!((div.expected.as_str(), div.actual.as_str()), ("2", "3"));

        actual.ticks.truncate(2);
        let div = diff_fights(&expected, &actual, 1e-6).expect("tick is missing");
        assert_eq!(div.location.tick, 105);
        assert_eq!(div.field, "tick");

        // An observed but empty stream differs from one that was not observed.
        expected.events = Observed::Observed(Vec::new());
        let div = diff_fights(&expected, &sample_fight(), 1e-6).expect("events differ");
        assert_eq!(div.field, "events.len");
    }

    #[test]
    fn item_samples_name_the_item_that_differs() {
        let expected = sample_fight();
        let mut actual = sample_fight();
        actual.ticks[1].items[0].cooldown_ticks = Observed::Observed(29.0);
        let div = diff_fights(&expected, &actual, 1e-6).unwrap();
        assert_eq!(div.location.tick, 105);
        assert_eq!(div.field, "tick.items[id=1001].cooldown_ticks");

        actual.ticks[0].items.clear();
        let div = diff_fights(&expected, &actual, 1e-6).unwrap();
        assert_eq!(div.location.tick, 0);
        assert_eq!(div.field, "tick.items[id=1001]");
    }

    #[test]
    fn an_extra_event_is_located_where_it_happened() {
        let expected = sample_fight();
        let mut actual = sample_fight();
        let mut extra = events_mut(&mut actual)[3].clone();
        extra.order += 1;
        events_mut(&mut actual).insert(4, extra);
        let div = diff_fights(&expected, &actual, 1e-6).unwrap();
        assert_eq!((div.location.tick, div.location.order), (105, 1));
    }

    #[test]
    fn the_earlier_of_an_event_and_a_tick_divergence_is_reported() {
        let expected = sample_fight();
        let mut actual = sample_fight();
        actual.ticks[0].opponent.burn = Observed::Observed(0.0);
        events_mut(&mut actual)[3].after.opponent_hp = Observed::Observed(79.5);
        let div = diff_fights(&expected, &actual, 1e-6).unwrap();
        assert_eq!(div.field, "tick.opponent.burn");

        actual.ticks = sample_fight().ticks;
        actual.ticks[1].opponent.hp = Observed::Observed(79.5);
        let div = diff_fights(&expected, &actual, 1e-6).unwrap();
        assert_eq!(div.field, "events[3].after.opponent_hp");
    }

    #[test]
    fn validation_rejects_ambiguous_and_unread_values() {
        let mut record = sample_fight();
        record.initial.day = Observed::Observed(0);
        record.initial.frame_times[1].tick = 1;
        record.initial.frame_times[1].fps = 0.0;
        record.initial.player.hp = 0.0;
        record.initial.player.items[0].tier = 0;
        record.initial.player.items[0].cooldown = -1.0;
        record.initial.player.items[0].extra_tags = vec![
            NumericTag {
                key: "heal".to_owned(),
                value: 1.0,
            },
            NumericTag {
                key: "projectile_speed".to_owned(),
                value: 1.0,
            },
            NumericTag {
                key: "projectile_speed".to_owned(),
                value: 2.0,
            },
        ];
        record.initial.opponent.items[0].instance_id = 1001;
        record.ticks[1].tick = 0;
        record.ticks[2].tick = 1801;
        record.ticks[2].prng_cursor = Observed::Observed(16);
        record.ticks[2].player.shield = Observed::Observed(-1.0);
        record.ticks[2].items[0].instance_id = 7;
        record.outcome.items[0].side = Side::Both;

        let issues = validate_fight(&record).expect_err("expected validation errors");
        let fields: Vec<&str> = issues.iter().map(|issue| issue.field.as_str()).collect();
        assert_eq!(
            fields,
            [
                "initial.day",
                "initial.frame_times[1].tick",
                "initial.frame_times[1].fps",
                "initial.player.hp",
                "initial.player.items[0].tier",
                "initial.player.items[0].cooldown",
                "initial.player.items[0].extra_tags[0].key",
                "initial.player.items[0].extra_tags[2].key",
                "initial.opponent.items[0].instance_id",
                "ticks[1].tick",
                "ticks[2].prng_cursor",
                "ticks[2].player.shield",
                "ticks[2].items[0].instance_id",
                "outcome.final_tick",
                "outcome.items[0].instance_id",
            ]
        );
    }
}
