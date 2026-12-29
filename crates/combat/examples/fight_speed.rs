//! Measures fights per second on one core: `cargo run --release -p oakentower-combat --example fight_speed`.
//!
//! The digest covers every event, tick and total of the fights. It stays the same as long as a
//! change only makes them faster.

use std::fmt::{self, Write};
use std::hash::{DefaultHasher, Hasher};
use std::hint::black_box;
use std::time::Instant;

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, SimConfig, simulate_seeds};
use oakentower_records::{
    BoardSnapshot, InitialState, ItemSnapshot, Observed, PrngSnapshot, SlotSnapshot,
};

const SEEDS: u32 = 20;

/// Hashes everything that is written to it.
struct Digest(DefaultHasher);

impl Write for Digest {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.write(text.as_bytes());
        Ok(())
    }
}

/// A tower with `slugs` from the top left slot on, all with 2 stars.
fn tower(catalog: &TypedItemCatalog, first_id: u64, slugs: [&str; 6]) -> BoardSnapshot {
    let items = (0..).zip(slugs).map(|(slot_index, slug)| {
        let stats = catalog.get(slug).expect("item in catalog").star_stats[1];
        ItemSnapshot {
            instance_id: first_id + u64::from(slot_index),
            slug: slug.to_owned(),
            slot_index,
            tier: 2,
            cooldown: stats.cooldown,
            base_cooldown: stats.cooldown,
            damage: stats.damage,
            crit_percent: stats.crit,
            ..ItemSnapshot::default()
        }
    });
    let slots = (0..6).map(|index| SlotSnapshot {
        index,
        ..SlotSnapshot::default()
    });
    BoardSnapshot {
        hp: 4000.0,
        max_hp: 4000.0,
        slots: slots.collect(),
        items: items.collect(),
        ..BoardSnapshot::default()
    }
}

fn main() {
    let catalog = TypedItemCatalog::load_default().expect("load catalog");
    let melee = [
        "hook",
        "opal_knife",
        "chopper",
        "lightblade",
        "shardfang",
        "bulwark",
    ];
    let ranged = [
        "war_bow",
        "regular_bow",
        "skybolt",
        "razorleaf",
        "wasps",
        "banana",
    ];
    let debuffs = [
        "fire_orb",
        "poison_dagger",
        "venomstrike",
        "coldshot",
        "wildfire",
        "goobert",
    ];
    let fights = [
        ("melee against melee", melee, melee),
        ("ranged against ranged", ranged, ranged),
        ("ranged against debuffs", ranged, debuffs),
        ("melee against debuffs", melee, debuffs),
    ];
    for (name, player, opponent) in fights {
        let fight = InitialState {
            room_speed: 60,
            speedup: 2,
            day: Observed::Observed(5),
            encounter_kind: Observed::Unavailable,
            packs: Observed::Unavailable,
            frame_times: Vec::new(),
            prng: PrngSnapshot::default(),
            player: tower(&catalog, 1, player),
            opponent: tower(&catalog, 11, opponent),
            particle_carry: Observed::Unavailable,
        };
        let mut digest = Digest(DefaultHasher::new());
        for seed in 0..SEEDS {
            let mut fight = fight.clone();
            fight.prng.saved_seed = Observed::Observed(seed);
            let engine = CombatEngine::from_initial(&fight, Some(&catalog), SimConfig::default());
            let result = engine.expect("valid fight").run_with_summary();
            write!(digest, "{result:?}").expect("hash");
        }
        let run = || simulate_seeds(&fight, Some(&catalog), SimConfig::default(), 0, SEEDS);
        let seconds = run().expect("valid fight").seconds.mean;
        let start = Instant::now();
        let mut count = 0;
        while start.elapsed().as_millis() < 500 {
            black_box(run().expect("valid fight"));
            count += SEEDS;
        }
        println!(
            "{name:<24} {:>8.0} fights/s of {seconds:>4.1} s, digest {:016x}",
            f64::from(count) / start.elapsed().as_secs_f64(),
            digest.0.finish(),
        );
    }
}
