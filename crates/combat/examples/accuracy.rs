//! Print aggregate results for the current catalog and its fixtures.
use oakentower_catalog::{Catalog, TypedItemCatalog, game_version, resolve_data_dir};
use oakentower_combat::accuracy::{Bands, REPLAY_LIMIT, STOCHASTIC_SEEDS, reproduce};
use oakentower_combat::{Accuracy, SimConfig};
use oakentower_records::FightObservation;
use serde_json::json;
use std::{fs, num::NonZeroU32};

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
        let mut deterministic = Bands::default();
        let mut stochastic = Bands::default();
        let mut paths = fs::read_dir(root.join("data/fixtures").join(group))?
            .map(|entry| entry.map(|file| file.path()))
            .collect::<Result<Vec<_>, _>>()?;
        paths.sort();
        for path in paths {
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let observation = FightObservation::from_path(&path)?;
            if observation.meta.game_version != game_version() {
                return Err(format!("{}: unexpected game version", path.display()).into());
            }
            if totals_only {
                if (group == "oak") != (observation.meta.encounter.as_deref() == Some("the_oak")) {
                    return Err(format!("{}: wrong fixture group", path.display()).into());
                }
                let evaluation = reproduce(&observation, &catalog, SimConfig::default())
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                if evaluation.first_decision.is_some() {
                    stochastic.add(evaluation.outcome);
                } else {
                    deterministic.add(evaluation.outcome);
                }
                continue;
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
        if totals_only {
            published[group] =
                json!({"deterministic":counts(&deterministic),"stochastic":counts(&stochastic)});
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
