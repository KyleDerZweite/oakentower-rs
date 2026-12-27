//! Without events, the engine skips ticks on which nothing happens. The state must not show it.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, QuirkSet, SimConfig};
use oakentower_records::{
    BoardSnapshot, InitialState, ItemSnapshot, Observed, PrngSnapshot, SlotSnapshot,
};

const SLOTS: [&str; 6] = [
    "normal",
    "night",
    "time",
    "artillery",
    "multicast",
    "vitality",
];

fn tower(catalog: &TypedItemCatalog, first_id: u64, slugs: &[&str], star: u8) -> BoardSnapshot {
    let items = (0..).zip(slugs).map(|(slot_index, slug)| {
        let stats = catalog.get(slug).unwrap().star_stats[usize::from(star)];
        ItemSnapshot {
            instance_id: first_id + u64::from(slot_index),
            slug: (*slug).to_owned(),
            slot_index,
            tier: star + 1,
            cooldown: stats.cooldown,
            base_cooldown: stats.cooldown,
            damage: stats.damage,
            crit_percent: stats.crit,
            ..ItemSnapshot::default()
        }
    });
    let slots = (0..).zip(SLOTS).map(|(index, kind)| SlotSnapshot {
        index,
        slot_kind: Observed::Observed(kind.to_owned()),
        ..SlotSnapshot::default()
    });
    BoardSnapshot {
        hp: 3000.0,
        max_hp: 3000.0,
        slots: slots.collect(),
        items: items.collect(),
        ..BoardSnapshot::default()
    }
}

/// Fights between neighboring groups of six items, so that every catalog item takes part.
fn fights(catalog: &TypedItemCatalog, speedup: u8, star: u8) -> Vec<InitialState> {
    let mut slugs: Vec<&str> = catalog.iter().map(|(slug, _)| slug).collect();
    slugs.sort_unstable();
    // Moves items with similar names apart.
    let count = slugs.len();
    let step = (count / 7..).find(|step| gcd(*step, count) == 1).unwrap();
    let slugs: Vec<&str> = (0..count).map(|i| slugs[i * step % count]).collect();
    let groups: Vec<&[&str]> = slugs.chunks(6).collect();
    let pairs = groups.iter().zip(groups.iter().cycle().skip(1)).zip(0..);
    pairs
        .map(|((player, opponent), seed)| InitialState {
            room_speed: 60,
            speedup,
            day: Observed::Observed(6),
            encounter_kind: Observed::Unavailable,
            packs: Observed::Unavailable,
            frame_times: Vec::new(),
            prng: PrngSnapshot {
                saved_seed: Observed::Observed(seed),
                ..PrngSnapshot::default()
            },
            player: tower(catalog, 1, player, star),
            opponent: tower(catalog, 11, opponent, star),
        })
        .collect()
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn assert_same_states(speedup: u8, quirks: QuirkSet) {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let config = SimConfig {
        record_events: false,
        quirks,
        ..SimConfig::default()
    };
    for star in [0, 3] {
        for fight in fights(&catalog, speedup, star) {
            let engine = || CombatEngine::from_initial(&fight, Some(&catalog), config).unwrap();
            let (mut fast, mut slow) = (engine(), engine());
            for last in (1..90).map(|stop| stop * 23) {
                let ended = fast.step_to(last);
                let slow_ended = (slow.state.tick + 1..=last).any(|tick| slow.step_tick(tick));
                let slugs: Vec<&str> = fight.player.items.iter().map(|i| &*i.slug).collect();
                assert_eq!(ended, slow_ended, "{slugs:?}");
                assert_eq!(
                    format!("{:?}", fast.state),
                    format!("{:?}", slow.state),
                    "tick {last}, {slugs:?}"
                );
                if ended {
                    break;
                }
            }
        }
    }
}

#[test]
fn skipped_ticks_leave_the_same_state_at_1x() {
    assert_same_states(1, QuirkSet::default());
}

#[test]
fn skipped_ticks_leave_the_same_state_at_2x() {
    assert_same_states(2, QuirkSet::default());
}

#[test]
fn skipped_ticks_leave_the_same_state_without_quirks() {
    assert_same_states(2, QuirkSet::NONE);
}
