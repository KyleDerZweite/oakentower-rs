//! Measures recorded fights on one core:
//! `cargo run --release -p oakentower-combat --example fixture_speed`.
//!
//! - Without arguments, prints fights and ticks per second for a fixed set of fights.
//! - `digest <seeds> [step]` prints one line per fixture that covers every bit of the end state,
//!   the gains, the outcome and the random stream. The first seed also covers all events. The
//!   lines stay the same as long as a change only makes fights faster.
//! - `rank` prints the length and the time of every fixture.

use std::fmt::{self, Debug, Write};
use std::fs;
use std::hint::black_box;
use std::time::Instant;

use oakentower_catalog::{TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{CombatEngine, SimConfig, observation_to_fight_record, simulate_seeds};
use oakentower_records::{FightObservation, InitialState, Observed, PrngSnapshot};

const REPEATS: usize = 5;
const REPEAT_MILLIS: u128 = 250;
const BATCH_SEEDS: u32 = 1000;

/// Short, typical and long fights.
const FIGHTS: [(&str, [&str; 3]); 3] = [("light", LIGHT), ("typical", TYPICAL), ("heavy", HEAVY)];
const LIGHT: [&str; 3] = ["fight_1125", "fight_1193", "fight_401"];
const TYPICAL: [&str; 3] = ["fight_361", "fight_3962", "fight_4097"];
const HEAVY: [&str; 3] = ["fight_5309", "fight_4278", "fight_2585"];

/// FNV-1a, the same on every machine and toolchain.
struct Digest(u64);

impl Digest {
    fn add(&mut self, value: &impl Debug) {
        write!(self, "{value:?};").expect("hash");
    }
}

impl Write for Digest {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        Ok(())
    }
}

struct Fixture {
    name: String,
    initial: InitialState,
}

fn fixtures(catalog: &TypedItemCatalog) -> Vec<Fixture> {
    let root = resolve_data_dir().expect("data").expect("data directory");
    let mut paths: Vec<_> = ["combat", "oak"]
        .into_iter()
        .flat_map(|group| fs::read_dir(root.join("data/fixtures").join(group)).expect("fixtures"))
        .map(|entry| entry.expect("entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    paths.sort();
    let load = |path: &std::path::PathBuf| {
        let fight = FightObservation::from_path(path).expect("fixture");
        let record = observation_to_fight_record(&fight, Some(catalog)).expect("record");
        Fixture {
            name: path.file_stem().expect("name").to_string_lossy().into(),
            initial: record.initial,
        }
    };
    paths.iter().map(load).collect()
}

fn seeded(initial: &InitialState, seed: u32) -> InitialState {
    let mut initial = initial.clone();
    initial.prng = PrngSnapshot {
        saved_seed: Observed::Observed(seed),
        ..PrngSnapshot::default()
    };
    initial
}

fn config(record_events: bool) -> SimConfig {
    SimConfig {
        record_events,
        ..SimConfig::default()
    }
}

/// Runs one fight and returns its last tick.
fn fight(initial: &InitialState, catalog: &TypedItemCatalog) -> u32 {
    let engine = CombatEngine::from_recorded(initial, Some(catalog), config(false));
    let (result, summary) = engine.expect("valid fight").run_with_summary();
    black_box(summary);
    black_box(result).outcome.final_tick.unwrap_or(0)
}

fn digest(fixtures: &[Fixture], catalog: &TypedItemCatalog, seeds: u32) {
    for fixture in fixtures {
        let mut digest = Digest(0xcbf2_9ce4_8422_2325);
        for seed in 0..seeds {
            let initial = seeded(&fixture.initial, seed);
            let engine = |events| {
                CombatEngine::from_recorded(&initial, Some(catalog), config(events))
                    .expect("valid fight")
            };
            let mut quick = engine(false);
            digest.add(&quick.step_to(quick.config.max_ticks));
            digest.add(&quick.state);
            digest.add(&engine(false).run_with_summary());
            if seed == 0 {
                digest.add(&engine(true).run_with_summary());
            }
        }
        println!("{} {:016x}", fixture.name, digest.0);
    }
}

/// Median, lowest and highest calls per second of `work`.
fn measure(mut work: impl FnMut()) -> [f64; 3] {
    work();
    let mut rates = [0.0; REPEATS];
    for rate in &mut rates {
        let start = Instant::now();
        let mut calls = 0;
        while start.elapsed().as_millis() < REPEAT_MILLIS {
            work();
            calls += 1;
        }
        *rate = f64::from(calls) / start.elapsed().as_secs_f64();
    }
    rates.sort_by(f64::total_cmp);
    [rates[REPEATS / 2], rates[0], rates[REPEATS - 1]]
}

fn print(name: &str, fights: f64, ticks: f64, [median, low, high]: [f64; 3]) {
    println!(
        "{name:<22} {:>9.0} fights/s ({:>9.0} to {:>9.0}), {:>6.2} M ticks/s",
        median * fights,
        low * fights,
        high * fights,
        median * ticks / 1e6,
    );
}

fn main() {
    let catalog = TypedItemCatalog::load_default().expect("load catalog");
    let mut fixtures = fixtures(&catalog);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |index: usize| args.get(index).and_then(|text| text.parse::<u32>().ok());
    match args.first().map(String::as_str) {
        Some("digest") => {
            let step = number(2).unwrap_or(1) as usize;
            let mut index = 0;
            fixtures.retain(|_| {
                index += 1;
                (index - 1) % step == 0
            });
            return digest(&fixtures, &catalog, number(1).unwrap_or(5));
        }
        Some("rank") => {
            for fixture in &fixtures {
                let initial = seeded(&fixture.initial, 0);
                let start = Instant::now();
                let ticks = (0..20).map(|_| fight(&initial, &catalog)).max();
                let micros = start.elapsed().as_secs_f64() * 1e6 / 20.0;
                println!("{micros:.1} {} {}", ticks.unwrap_or(0), fixture.name);
            }
            return;
        }
        _ => {}
    }
    let mut batch = None;
    for (group, names) in FIGHTS {
        let fights: Vec<_> = names
            .iter()
            .map(|name| {
                let found = fixtures.iter().find(|fixture| fixture.name == *name);
                &found.expect("fixture").initial
            })
            .collect();
        for (name, initial) in names.iter().zip(&fights) {
            let ticks: u32 = (0..16)
                .map(|seed| fight(&seeded(initial, seed), &catalog))
                .sum();
            let seeds: Vec<_> = (0..16).map(|seed| seeded(initial, seed)).collect();
            let rates = measure(|| {
                for initial in &seeds {
                    fight(initial, &catalog);
                }
            });
            print(&format!("{group} {name}"), 16.0, f64::from(ticks), rates);
        }
        if group == "typical" {
            batch = Some(fights[0]);
        }
    }

    let initial = batch.expect("typical fight");
    let run = || simulate_seeds(initial, Some(&catalog), config(false), 0, BATCH_SEEDS);
    let ticks = run().expect("valid fight").seconds.mean * f64::from(initial.room_speed);
    let rates = measure(|| {
        black_box(run().expect("valid fight"));
    });
    let count = f64::from(BATCH_SEEDS);
    print("batch of 1000 seeds", count, count * ticks, rates);

    let all: Vec<_> = fixtures.iter().map(|f| seeded(&f.initial, 0)).collect();
    let ticks: u32 = all.iter().map(|initial| fight(initial, &catalog)).sum();
    let rates = measure(|| {
        for initial in &all {
            fight(initial, &catalog);
        }
    });
    print("all fixtures", all.len() as f64, f64::from(ticks), rates);
}
