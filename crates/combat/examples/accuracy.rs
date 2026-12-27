//! Print aggregate results for the current catalog and its fixtures.
use oakentower_catalog::{Catalog, TypedItemCatalog, game_version, resolve_data_dir};
use oakentower_combat::accuracy::STOCHASTIC_SEEDS;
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

    let mut misses = std::collections::BTreeMap::new();
    for group in ["combat", "oak"] {
        for entry in fs::read_dir(root.join("data/fixtures").join(group))? {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let observation = FightObservation::from_path(&path)?;
            if observation.meta.game_version != game_version() {
                return Err(format!("{}: unexpected game version", path.display()).into());
            }
            if totals_only {
                totals
                    .observe(&observation, &catalog, SimConfig::default())
                    .map_err(|error| format!("{}: {error}", path.display()))?;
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
    }
    let mut report = json!({
        "runs": runs.get(),
        "combat": {"count": totals.duels.count, "exact": totals.duels.exact, "right": totals.right_winner},
        "oak": {"count": totals.oak.count, "exact": totals.oak.exact},
    });
    if totals_only {
        report["game_version"] = json!(game_version());
        report["first_seed"] = json!(0);
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        report["stochastic"] = json!({"runs": STOCHASTIC_SEEDS, "winner_misses": misses});
        println!("{report}");
    }
    Ok(())
}
