//! Measures the placement search on one core:
//! `cargo run --release -p oakentower-search --example search_speed`.
//!
//! The digest covers the whole report. It stays the same as long as a change only makes it faster.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use oakentower_catalog::{TypedItemCatalog, resolve_data_dir};
use oakentower_combat::observation_to_fight_record;
use oakentower_records::FightObservation;
use oakentower_search::{Board, SearchConfig, optimize};

const FIXTURE: &str = "fight_361";
const REPEATS: usize = 5;

fn main() {
    let catalog = TypedItemCatalog::load_default().expect("load catalog");
    let root = resolve_data_dir().expect("data").expect("data directory");
    let path = root.join(format!("data/fixtures/combat/{FIXTURE}.json"));
    let fight = FightObservation::from_path(&path).expect("fixture");
    let record = observation_to_fight_record(&fight, Some(&catalog)).expect("record");
    let board = Board::from_initial(&record.initial, &catalog);
    for (name, rival) in [
        ("passive target", None),
        ("rival", Some(record.initial.opponent)),
    ] {
        let config = SearchConfig {
            rival,
            speed: 2,
            ..SearchConfig::default()
        };
        let mut seconds = Vec::new();
        let mut hasher = DefaultHasher::new();
        for _ in 0..REPEATS {
            let start = Instant::now();
            let report = optimize(&board, &catalog, &config).expect("search");
            seconds.push(start.elapsed().as_secs_f64());
            hasher = DefaultHasher::new();
            format!("{report:?}").hash(&mut hasher);
        }
        seconds.sort_by(f64::total_cmp);
        println!(
            "{name:<16} {:.3} s ({:.3} to {:.3}), digest {:016x}",
            seconds[REPEATS / 2],
            seconds[0],
            seconds[REPEATS - 1],
            hasher.finish(),
        );
    }
}
