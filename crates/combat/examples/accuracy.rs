//! Print aggregate results for the current catalog and its fixtures.
use oakentower_catalog::{Catalog, TypedItemCatalog, game_version, resolve_data_dir};
use oakentower_combat::accuracy::{Bands, REPLAY_LIMIT, STOCHASTIC_SEEDS, reproduce};
use oakentower_combat::{Accuracy, SimConfig};
use oakentower_records::FightObservation;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, num::NonZeroU32, path::PathBuf, thread};

fn bands(b: &Bands) -> serde_json::Value {
    json!({"exact": b.exact, "under_five": b.under_five,
        "under_fifty": b.under_fifty, "at_least_fifty": b.at_least_fifty, "wrong_winner": b.wrong_winner})
}

fn counts(b: &Bands) -> serde_json::Value {
    let mut result = bands(b);
    result["count"] = json!(b.count());
    result["points"] = json!(b.points());
    result
}

/// Replay one group on every available core. The order of the fights does not affect the counts.
fn replay_group(
    paths: &[PathBuf],
    oak: bool,
    catalog: &TypedItemCatalog,
) -> Result<serde_json::Value, String> {
    let next = AtomicUsize::new(0);
    let replay = || {
        let mut results = Vec::new();
        while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
            let fail = |error: String| format!("{}: {error}", path.display());
            let observation =
                FightObservation::from_path(path).map_err(|error| fail(error.to_string()))?;
            if observation.meta.game_version != game_version() {
                return Err(fail("unexpected game version".into()));
            }
            if oak != (observation.meta.encounter.as_deref() == Some("the_oak")) {
                return Err(fail("wrong fixture group".into()));
            }
            let evaluation =
                reproduce(&observation, catalog, SimConfig::default()).map_err(fail)?;
            results.push((evaluation.first_decision.is_some(), evaluation.outcome));
        }
        Ok(results)
    };
    let workers = thread::available_parallelism().map_or(1, |n| n.get());
    let results = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers).map(|_| scope.spawn(replay)).collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Result<Vec<_>, String>>()
    })?;
    let (mut deterministic, mut stochastic) = (Bands::default(), Bands::default());
    for (random, outcome) in results.into_iter().flatten() {
        if random {
            stochastic.add(outcome);
        } else {
            deterministic.add(outcome);
        }
    }
    Ok(json!({"deterministic":counts(&deterministic),"stochastic":counts(&stochastic)}))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let totals_only = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--totals" => true,
        _ => return Err("usage: accuracy [--totals]".into()),
    };
    let root = resolve_data_dir()?.ok_or("catalog root not found")?;
    let catalog = TypedItemCatalog::from_catalog(&Catalog::load(&root)?)?;
    let runs = NonZeroU32::new(40).unwrap();
    let mut totals = Accuracy::new(runs);

    let mut published = json!({"game_version":game_version(), "first_seed":0, "max_runs":REPLAY_LIMIT, "weights":bands(&Bands::WEIGHTS)});
    let mut misses = std::collections::BTreeMap::new();
    for group in ["combat", "oak"] {
        let mut paths = fs::read_dir(root.join("data/fixtures").join(group))?
            .map(|entry| entry.map(|file| file.path()))
            .collect::<Result<Vec<_>, _>>()?;
        paths.retain(|path| path.extension().is_some_and(|ext| ext == "json"));
        paths.sort();
        if totals_only {
            published[group] = replay_group(&paths, group == "oak", &catalog)?;
            continue;
        }
        for path in paths {
            let observation = FightObservation::from_path(&path)?;
            if observation.meta.game_version != game_version() {
                return Err(format!("{}: unexpected game version", path.display()).into());
            }
            if let Some(sample) = totals
                .observe_with_check(
                    &observation,
                    &catalog,
                    SimConfig::default(),
                    STOCHASTIC_SEEDS,
                )
                .map_err(|error| format!("{}: {error}", path.display()))?
            {
                misses.insert(
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    json!({
                        "baseline_winner_matches": sample.baseline_matches,
                        "winner_matches": sample.winner_matches,
                        "outcome_matches": sample.outcome_matches,
                        "first_outcome_seed": sample.first_outcome_seed,
                    }),
                );
            }
        }
    }
    if totals_only {
        println!("{}", serde_json::to_string_pretty(&published)?);
    } else {
        let report = json!({
            "runs": runs.get(),
            "combat": {"count": totals.duels.count, "exact": totals.duels.exact, "right": totals.right_winner},
            "oak": {"count": totals.oak.count, "exact": totals.oak.exact},
            "stochastic": {"runs": STOCHASTIC_SEEDS, "winner_misses": misses},
        });
        println!("{report}");
    }
    Ok(())
}
