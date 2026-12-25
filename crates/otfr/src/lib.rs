pub mod board;
pub mod diff;
pub mod format;
pub mod metadata;
pub mod reader;
pub mod record;
pub mod replay;
pub mod validation;

pub use board::{
    BoardSnapshot, EncounterChoice, ItemSnapshot, NumericTag, RecordedStats, SlotSnapshot,
};
pub use diff::{Divergence, diff_events, diff_fixtures, diff_outcome};
pub use format::{
    BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, MAX_COLLECTION_LEN, MAX_SECTION_LEN,
    MAX_STRING_LEN, OTFR_CHECKSUM_LEN, OTFR_ENVELOPE_HEADER_LEN, OTFR_FORMAT_VERSION, OTFR_MAGIC,
    OtfrError, SectionTag, crc32,
};
pub use metadata::{BuildHeader, CaptureSource, Observed};
pub use reader::{decode_fixture, read_fixture, read_fixture_from_path};
pub use record::{
    CombatEvent, CombatFixture, EventKind, EventPhase, FinalState, InitialState, OutcomeWinner,
    PrngSnapshot, Side, VitalSnapshot, encode_fixture, write_fixture, write_fixture_to_path,
};
pub use replay::{ReplayOutput, ReplaySimulator, ReplaySummary, verify_replay};
pub use validation::{ValidationIssue, validate_fixture};

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use oakentower_model::Rotation;

    use super::*;

    fn sample_board(hp: f64, item_id: u64, slug: &str) -> BoardSnapshot {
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

    fn sample_fixture() -> CombatFixture {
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

        CombatFixture {
            header: BuildHeader {
                format_version: OTFR_FORMAT_VERSION,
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
                prng: PrngSnapshot {
                    words: Observed::Observed(prng_words),
                    cursor: Observed::Observed(3),
                    saved_seed: Observed::Observed(0xCAFE_BABE),
                },
                player: sample_board(100.0, 1001, "iron_sword"),
                opponent: sample_board(90.0, 2001, "rusty_dagger"),
            },
            events: vec![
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
            ],
            outcome: FinalState {
                winner: Observed::Observed(OutcomeWinner::Player),
                final_tick: Observed::Observed(1800),
                tie_breaker_used: Observed::Observed(false),
                player_hp: Observed::Observed(100.0),
                player_shield: Observed::Observed(11.0),
                opponent_hp: Observed::Observed(0.0),
                opponent_shield: Observed::Observed(0.0),
            },
        }
    }

    #[test]
    fn binary_round_trip_buffer_stream_and_file() {
        let fixture = sample_fixture();
        assert_eq!(validate_fixture(&fixture), Ok(()));

        let encoded = encode_fixture(&fixture).expect("encode fixture");
        assert_eq!(&encoded[..4], &OTFR_MAGIC);

        let decoded = decode_fixture(&encoded).expect("decode fixture");
        assert_eq!(decoded, fixture);

        let mut stream_buf = Vec::new();
        write_fixture(&fixture, &mut stream_buf).expect("write fixture");
        assert_eq!(stream_buf, encoded);

        let from_stream = read_fixture(Cursor::new(&stream_buf)).expect("read fixture");
        assert_eq!(from_stream, fixture);

        let mut tmp_path = std::env::temp_dir();
        tmp_path.push(format!("oakentower_otfr_test_{}.otfr", std::process::id()));
        write_fixture_to_path(&fixture, &tmp_path).expect("write to path");
        let from_file = read_fixture_from_path(&tmp_path).expect("read from path");
        let _ = std::fs::remove_file(&tmp_path);
        assert_eq!(from_file, fixture);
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
        let fixture = sample_fixture();
        let encoded = encode_fixture(&fixture).expect("encode");

        // Bad magic
        let mut bad_magic = encoded.clone();
        bad_magic[0] = b'X';
        assert!(matches!(
            decode_fixture(&bad_magic),
            Err(OtfrError::InvalidMagic(_))
        ));

        // Unsupported version
        let mut bad_version = encoded.clone();
        bad_version[4..6].copy_from_slice(&99u16.to_le_bytes());
        assert!(matches!(
            decode_fixture(&bad_version),
            Err(OtfrError::UnsupportedVersion {
                found: 99,
                supported: OTFR_FORMAT_VERSION
            })
        ));

        // Unsupported flags
        let mut bad_flags = encoded.clone();
        bad_flags[6..8].copy_from_slice(&1u16.to_le_bytes());
        assert!(matches!(
            decode_fixture(&bad_flags),
            Err(OtfrError::UnsupportedFlags(1))
        ));

        // Flipped payload bit triggers checksum mismatch
        let mut flipped = encoded.clone();
        let mid = flipped.len() / 2;
        flipped[mid] ^= 0x01;
        assert!(matches!(
            decode_fixture(&flipped),
            Err(OtfrError::ChecksumMismatch { .. })
        ));

        // Truncated payload
        let truncated = &encoded[..encoded.len() - 10];
        assert!(matches!(
            decode_fixture(truncated),
            Err(OtfrError::UnexpectedEof { .. })
        ));

        // Trailing bytes
        let mut trailing = encoded.clone();
        trailing.push(0x42);
        assert!(matches!(
            decode_fixture(&trailing),
            Err(OtfrError::TrailingBytes { remaining: 1 })
        ));

        // Too short for envelope
        assert!(matches!(
            decode_fixture(&[0u8; 8]),
            Err(OtfrError::UnexpectedEof { .. })
        ));
    }

    #[test]
    fn validation_catches_structural_and_domain_violations() {
        let mut fixture = sample_fixture();
        fixture.header.game_version = "   ".to_owned();
        fixture.initial.room_speed = 0;
        fixture.initial.speedup = 3;
        fixture.initial.prng.cursor = Observed::Observed(16);
        fixture.initial.player.slots.push(SlotSnapshot {
            index: 0,
            stat: Observed::Observed(f64::INFINITY),
            ..SlotSnapshot::default()
        });
        fixture.initial.player.items[0].set_stat("heal", f64::NAN);
        fixture.initial.player.shock_damage = Observed::Observed(-1.0);
        fixture.events[2].tick = fixture.events[1].tick;
        fixture.events[2].order = fixture.events[1].order; // duplicate (tick, order)
        fixture.events[3].prng_cursor = Observed::Observed(20);
        fixture.outcome.final_tick = Observed::Observed(10); // < last event tick 1800
        fixture.outcome.player_hp = Observed::Observed(f64::NAN);

        let issues = validate_fixture(&fixture).expect_err("expected validation errors");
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
        let mut expected = sample_fixture();
        let actual = sample_fixture();

        // Mark several expected fields as Unavailable while actual keeps concrete observed values.
        expected.events[0].before.player_hp = Observed::Unavailable;
        expected.events[0].prng_cursor = Observed::Unavailable;
        expected.outcome.player_shield = Observed::Unavailable;
        expected.outcome.tie_breaker_used = Observed::Unavailable;

        assert_eq!(diff_fixtures(&expected, &actual, 1e-6), None);

        // Conversely, if expected is Observed and actual is Unavailable, that IS a divergence.
        let mut actual_missing = sample_fixture();
        actual_missing.outcome.winner = Observed::Unavailable;
        let div = diff_fixtures(&expected, &actual_missing, 1e-6).expect("expected divergence");
        assert_eq!(div.phase, EventPhase::CombatEnd);
        assert_eq!(div.field, "outcome.winner");
        assert_eq!(div.actual, "Unavailable");
    }

    #[test]
    fn first_divergence_reports_earliest_mismatch_and_respects_tolerance() {
        let expected = sample_fixture();
        let mut actual = sample_fixture();

        // Within float tolerance -> no divergence
        actual.events[3].after.opponent_hp = Observed::Observed(81.0 + 1e-7);
        assert_eq!(diff_fixtures(&expected, &actual, 1e-6), None);

        // Introduce two mismatches: one at events[3] and one at outcome.player_hp
        actual.events[3].after.opponent_hp = Observed::Observed(79.5);
        actual.outcome.player_hp = Observed::Observed(50.0);

        let div = diff_fixtures(&expected, &actual, 1e-6).expect("expected divergence");
        assert_eq!(div.phase, EventPhase::ProjectileImpact);
        assert_eq!(div.tick, 105);
        assert_eq!(div.order, 0);
        assert_eq!(div.field, "events[3].after.opponent_hp");
        assert_eq!(div.expected, "81");
        assert_eq!(div.actual, "79.5");

        // Length mismatch
        let mut shorter = sample_fixture();
        shorter.events.pop();
        let len_div = diff_events(&expected.events, &shorter.events, 1e-6).expect("len mismatch");
        assert_eq!(len_div.field, "events.len");
        assert_eq!(len_div.tick, 1800);
        assert_eq!(len_div.order, 2);
    }

    struct MockSimulator {
        damage_offset: f64,
        saw_initial_room_speed: u32,
    }

    impl ReplaySimulator for MockSimulator {
        fn simulate(&mut self, initial: &InitialState) -> ReplayOutput {
            self.saw_initial_room_speed = initial.room_speed;
            let base = sample_fixture();
            let mut events = base.events;
            if self.damage_offset != 0.0
                && let EventKind::ProjectileImpact {
                    damage: Observed::Observed(ref mut dmg),
                    ..
                } = events[3].kind
            {
                *dmg += self.damage_offset;
            }
            ReplayOutput {
                events,
                outcome: base.outcome,
            }
        }
    }

    #[test]
    fn verify_replay_passes_on_match_and_fails_on_divergence() {
        let fixture = sample_fixture();

        let mut matching_sim = MockSimulator {
            damage_offset: 0.0,
            saw_initial_room_speed: 0,
        };
        let summary =
            verify_replay(&fixture, &mut matching_sim, 1e-6).expect("replay should match");
        assert_eq!(matching_sim.saw_initial_room_speed, 60);
        assert_eq!(summary.events_compared, fixture.events.len());
        assert_eq!(summary.final_tick, Observed::Observed(1800));
        assert_eq!(summary.winner, Observed::Observed(OutcomeWinner::Player));

        let mut diverging_sim = MockSimulator {
            damage_offset: 2.0,
            saw_initial_room_speed: 0,
        };
        let div =
            verify_replay(&fixture, &mut diverging_sim, 1e-6).expect_err("replay should diverge");
        assert_eq!(div.phase, EventPhase::ProjectileImpact);
        assert_eq!(div.tick, 105);
        assert_eq!(div.order, 0);
        assert_eq!(div.field, "events[3].kind.damage");
        assert_eq!(div.expected, "14");
        assert_eq!(div.actual, "16");
    }

    #[test]
    fn validation_rejects_slot_indices_above_5() {
        let mut fixture = sample_fixture();
        fixture.initial.opponent.slots[0].index = 7;
        fixture.initial.opponent.items[0].slot_index = 7;
        let issues = validate_fixture(&fixture).expect_err("expected validation errors");
        let fields: Vec<&str> = issues.iter().map(|issue| issue.field.as_str()).collect();
        assert_eq!(
            fields,
            [
                "initial.opponent.slots[0].index",
                "initial.opponent.items[0].slot_index"
            ]
        );
    }
}
