//! Without events, the engine skips ticks on which nothing happens. The state must not show it.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, QuirkSet, SimConfig};
use oakentower_model::Rotation;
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

/// Random fights. Enough to notice each item of [`TRICKY`] that is skipped by mistake.
const FIGHTS: u64 = 600;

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
            particle_carry: Observed::Unavailable,
        })
        .collect()
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Repeatable random numbers below `max`.
struct Dice(u64);

impl Dice {
    fn below(&mut self, max: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % max as u64) as usize
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// Items that act without a cast, use Charges, freeze others or fly in curves. Few random towers
/// would have two of them that affect each other.
const TRICKY: [&str; 16] = [
    "arson_bomb",
    "bat_wing",
    "cannon",
    "coldshot",
    "diamond_axe",
    "executioner",
    "frostbound",
    "frozen_orb",
    "glacier",
    "goobert",
    "ice_spear",
    "icicle",
    "lucky_clover",
    "recharge_rod",
    "wasps",
    "wildfire",
];

/// Towers of random items, half of them [`TRICKY`], with random stars and rotations.
fn random_fight(catalog: &TypedItemCatalog, slugs: &[&str], dice: &mut Dice) -> InitialState {
    let mut fight = fights(catalog, 1 + dice.below(2) as u8, 0).swap_remove(0);
    fight.prng.saved_seed = Observed::Observed(dice.below(1 << 30) as u32);
    for (board, first_id) in [(&mut fight.player, 1), (&mut fight.opponent, 11)] {
        let picked: Vec<&str> = (0..6)
            .map(|_| match dice.below(2) {
                0 => dice.pick(slugs),
                _ => dice.pick(&TRICKY),
            })
            .collect();
        *board = tower(catalog, first_id, &picked, 0);
        for item in &mut board.items {
            let star = dice.pick(&[0, 1, 3]);
            let stats = catalog.get(&item.slug).unwrap().star_stats[star];
            item.tier = star as u8 + 1;
            (item.cooldown, item.base_cooldown) = (stats.cooldown, stats.cooldown);
            (item.damage, item.crit_percent) = (stats.damage, stats.crit);
            item.rotation = Observed::Observed(dice.pick(&Rotation::ALL));
        }
    }
    fight
}

/// Runs `fight` with skipped and with full ticks, and compares both at every stop.
fn assert_same_fight(
    catalog: &TypedItemCatalog,
    fight: &InitialState,
    config: SimConfig,
    stops: impl Iterator<Item = u32>,
) {
    let engine = || CombatEngine::from_initial(fight, Some(catalog), config).unwrap();
    let (mut fast, mut slow) = (engine(), engine());
    let slugs: Vec<&str> = fight.player.items.iter().map(|i| &*i.slug).collect();
    for last in stops {
        let ended = fast.step_to(last);
        let slow_ended = (slow.state.tick + 1..=last).any(|tick| slow.step_tick(tick));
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

fn assert_same_states(speedup: u8, quirks: QuirkSet) {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let config = SimConfig {
        record_events: false,
        quirks,
        ..SimConfig::default()
    };
    for star in [0, 3] {
        for fight in fights(&catalog, speedup, star) {
            assert_same_fight(&catalog, &fight, config, (1..90).map(|stop| stop * 23));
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

#[test]
fn skipped_ticks_leave_the_same_state_in_random_fights() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let mut slugs: Vec<&str> = catalog.iter().map(|(slug, _)| slug).collect();
    slugs.sort_unstable();
    let config = SimConfig {
        record_events: false,
        ..SimConfig::default()
    };
    for seed in 0..FIGHTS {
        let mut dice = Dice(seed);
        let fight = random_fight(&catalog, &slugs, &mut dice);
        let stops = (0..60).scan(0, |last, _| {
            *last += 1 + dice.below(60) as u32;
            Some(*last)
        });
        assert_same_fight(&catalog, &fight, config, stops);
    }
}

/// The refill shows only until the next full tick, so random stops rarely see it.
#[test]
fn a_recharge_rod_refills_the_item_it_faces_at_once() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let config = SimConfig {
        record_events: false,
        ..SimConfig::default()
    };
    let mut fight = fights(&catalog, 2, 3).swap_remove(0);
    fight.opponent = tower(&catalog, 11, &["bulwark"], 0);
    // Only items that act after the rod wait for the next tick.
    let charged = catalog
        .iter()
        .filter(|(_, item)| item.star_stats[3].charges.is_some());
    for (faced, _) in charged {
        let slugs = [faced, faced, "recharge_rod", faced, faced];
        fight.player = tower(&catalog, 1, &slugs, 3);
        for rotation in Rotation::ALL {
            fight.player.items[2].rotation = Observed::Observed(rotation);
            assert_same_fight(&catalog, &fight, config, 1..900);
        }
    }
}

#[test]
fn skipped_ticks_match_full_ticks_for_spinning_outlines() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let base = fights(&catalog, 2, 0).swap_remove(0);
    for quirks in [
        QuirkSet::default(),
        QuirkSet::default().without(oakentower_combat::GameQuirk::SpinChangesHitDistance),
    ] {
        let config = SimConfig {
            record_events: false,
            quirks,
            ..SimConfig::default()
        };
        for slug in ["snowflakes", "bio_bomb"] {
            for seed in 0..20 {
                let mut fight = base.clone();
                fight.prng.saved_seed = Observed::Observed(seed);
                fight.player = tower(&catalog, 1, &[slug], 0);
                fight.opponent = tower(&catalog, 11, &[slug], 0);
                assert_same_fight(&catalog, &fight, config, (1..=20).map(|n| n * 25));
            }
        }
    }
}

#[test]
fn skipped_ticks_match_full_ticks_at_2x_double_step_projectiles() {
    let quirks =
        QuirkSet::default().without(oakentower_combat::GameQuirk::ProjectileSpeedIgnores2x);
    assert_same_states(2, quirks);

    let catalog = TypedItemCatalog::load_default().unwrap();
    let mut slugs: Vec<&str> = catalog.iter().map(|(slug, _)| slug).collect();
    slugs.sort_unstable();
    let config = SimConfig {
        record_events: false,
        quirks,
        ..SimConfig::default()
    };
    for seed in 0..200 {
        let mut dice = Dice(seed + 10_000);
        let mut fight = random_fight(&catalog, &slugs, &mut dice);
        fight.speedup = 2;
        let stops = (0..60).scan(0, |last, _| {
            *last += 1 + dice.below(60) as u32;
            Some(*last)
        });
        assert_same_fight(&catalog, &fight, config, stops);
    }
}
