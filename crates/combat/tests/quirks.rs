//! One test per game quirk, each with the quirk on and off.

use oakentower_combat::{CombatEngine, GameQuirk, QuirkSet, SimConfig};
use oakentower_otfr::{
    BoardSnapshot, EventKind, InitialState, ItemSnapshot, NumericTag, Observed, PrngSnapshot,
    SlotSnapshot,
};

fn tower(items: Vec<ItemSnapshot>) -> BoardSnapshot {
    let slot = |index| SlotSnapshot {
        index,
        slot_kind: "normal".to_owned(),
        position: Observed::Unavailable,
    };
    BoardSnapshot {
        hp: 100_000.0,
        max_hp: 100_000.0,
        shield: 0.0,
        slots: (0..6).map(slot).collect(),
        items,
        perks: vec![],
        potions: vec![],
    }
}

/// Ticks of all casts or hits of one item, with only `quirk` on or off.
fn ticks(
    item: (&str, f64, &[(&str, f64)]),
    speedup: u8,
    quirk: (GameQuirk, bool),
    is_event: fn(&EventKind) -> bool,
) -> Vec<u32> {
    fight_ticks([vec![snapshot(1, item)], vec![]], speedup, quirk, is_event)
}

fn snapshot(
    instance_id: u64,
    (slug, cooldown, stats): (&str, f64, &[(&str, f64)]),
) -> ItemSnapshot {
    ItemSnapshot {
        instance_id,
        slug: slug.to_owned(),
        slot_index: instance_id as u16 % 6,
        tier: 1,
        cooldown,
        base_cooldown: cooldown,
        damage: 1.0,
        crit_percent: 0.0,
        position: Observed::Unavailable,
        extra_tags: stats
            .iter()
            .map(|&(key, value)| NumericTag {
                key: key.to_owned(),
                value,
            })
            .collect(),
    }
}

/// Like [`ticks`], for the boards of the player and the opponent.
fn fight_ticks(
    [player, opponent]: [Vec<ItemSnapshot>; 2],
    speedup: u8,
    (quirk, on): (GameQuirk, bool),
    is_event: fn(&EventKind) -> bool,
) -> Vec<u32> {
    let initial = InitialState {
        room_speed: 60,
        speedup,
        day: Observed::Observed(1),
        encounter_kind: Observed::Unavailable,
        prng: PrngSnapshot::default(),
        player: tower(player),
        opponent: tower(opponent),
    };
    let all = QuirkSet::default();
    let config = SimConfig {
        max_ticks: 600,
        quirks: if on { all } else { all.without(quirk) },
        ..SimConfig::default()
    };
    let engine = CombatEngine::from_initial(&initial, None, config).unwrap();
    let events = engine.run().events.into_iter();
    events
        .filter(|event| is_event(&event.kind))
        .map(|event| event.tick)
        .collect()
}

#[test]
fn projectile_speed_ignores_2x() {
    let quirk = GameQuirk::ProjectileSpeedIgnores2x;
    for slug in ["regular_bow", "dread", "launcher"] {
        let flight = |speedup, on| {
            let bow = (slug, 4.0, &[("ranged", 1.0)][..]);
            let launch = |kind: &EventKind| matches!(kind, EventKind::ProjectileSpawn { .. });
            let hit = |kind: &EventKind| matches!(kind, EventKind::ProjectileImpact { .. });
            ticks(bow, speedup, (quirk, on), hit)[0] - ticks(bow, speedup, (quirk, on), launch)[0]
        };
        let normal = flight(1, true);
        assert!(normal > 10, "{slug}: {normal}");
        assert_eq!(flight(1, false), normal, "{slug} at 1x");
        assert_eq!(flight(2, true), normal, "{slug} at 2x as in the game");
        assert_eq!(flight(2, false), normal.div_ceil(2), "{slug} at 2x");
    }
}

#[test]
fn timers_truncate_to_frames() {
    let quirk = GameQuirk::TimersTruncateToFrames;
    let casts = |cooldown, speedup, on| {
        let club = ("test_club", cooldown, &[][..]);
        let hit = |kind: &EventKind| matches!(kind, EventKind::DirectDamage { .. });
        ticks(club, speedup, (quirk, on), hit)[..4].to_vec()
    };
    // 4.15 s at 2x are 124.5 frames. Cut off, every cast is half a frame early.
    assert_eq!(casts(4.15, 2, true), [124, 248, 372, 496]);
    // Kept, casts fall on the first frame after 124.5, 249, 373.5 and 498.
    assert_eq!(casts(4.15, 2, false), [125, 249, 374, 498]);
    // 1.1 s are 66 frames at 1x and 33 at 2x, so nothing is lost.
    assert_eq!(casts(1.1, 1, false), [66, 132, 198, 264]);
    assert_eq!(casts(1.1, 2, false), [33, 66, 99, 132]);
}

#[test]
fn first_burn_interval_uses_target_staff() {
    let quirk = GameQuirk::FirstBurnIntervalUsesTargetStaff;
    let staff = || snapshot(2, ("staff_of_zeus", 0.0, &[]));
    let club = || snapshot(1, ("bone_club", 2.0, &[("burn", 9.0), ("charges", 1.0)]));
    let burn = |kind: &EventKind| matches!(kind, EventKind::StatusTick { .. });
    let first =
        |player, opponent, on| fight_ticks([player, opponent], 2, (quirk, on), burn)[..3].to_vec();
    // The cast lands on tick 60. At 2x, Burn ticks every 15 frames, or 12 with a plain Staff.
    assert_eq!(first(vec![club(), staff()], vec![], true), [75, 87, 99]);
    assert_eq!(first(vec![club(), staff()], vec![], false), [72, 84, 96]);
    assert_eq!(first(vec![club()], vec![staff()], true), [72, 87, 102]);
    assert_eq!(first(vec![club()], vec![staff()], false), [75, 90, 105]);
    // The same holds for Burn on the player.
    assert_eq!(first(vec![], vec![club(), staff()], true), [75, 87, 99]);
    assert_eq!(first(vec![], vec![club(), staff()], false), [72, 84, 96]);
}
