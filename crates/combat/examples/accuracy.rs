//! Print aggregate results for the current catalog and its fixtures.
use oakentower_catalog::{Catalog, TypedItemCatalog, game_version, resolve_data_dir};
use oakentower_combat::accuracy::{Reproduction, STOCHASTIC_SEEDS, reproduce};
use oakentower_combat::{Accuracy, SimConfig};
use oakentower_records::FightObservation;
use serde_json::json;
use std::{fs, num::NonZeroU32};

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

    let mut published =
        json!({"game_version":game_version(), "first_seed":0, "runs":STOCHASTIC_SEEDS});
    let mut misses = std::collections::BTreeMap::new();
    for group in ["combat", "oak"] {
        let mut exact = 0usize;
        let mut missed = 0usize;
        let mut differences = Vec::new();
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
                match reproduce(&observation, &catalog, SimConfig::default())
                    .map_err(|error| format!("{}: {error}", path.display()))?
                {
                    Reproduction::Exact { .. } => exact += 1,
                    Reproduction::DifferentOutcome { hp_error, .. } => differences.push(hp_error),
                    Reproduction::WrongWinner | Reproduction::OutsideTolerance { .. } => {
                        missed += 1
                    }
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
            let different = differences.len();
            let mean = (different > 0).then(|| differences.iter().sum::<f64>() / different as f64);
            published[group] = json!({
                "count": exact + different + missed,
                "exact": exact,
                "different_outcome": different,
                (if group == "oak" { "outside_tolerance" } else { "wrong_winner" }): missed,
                "mean_hp_error": mean,
            });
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
