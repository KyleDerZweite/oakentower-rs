//! Print aggregate results for the current catalog and its fixtures.
use oakentower_catalog::{Catalog, TypedItemCatalog, game_version, resolve_data_dir};
use oakentower_combat::{Accuracy, SimConfig};
use oakentower_records::FightObservation;
use serde_json::json;
use std::{fs, num::NonZeroU32};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = resolve_data_dir()?.ok_or("catalog root not found")?;
    let catalog = TypedItemCatalog::from_catalog(&Catalog::load(&root)?)?;
    let runs = NonZeroU32::new(40).unwrap();
    let mut totals = Accuracy::new(runs);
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
            totals
                .observe(&observation, &catalog, SimConfig::default())
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }
    let report = json!({
        "runs": runs.get(),
        "combat": {"count": totals.duels.count, "exact": totals.duels.exact, "right": totals.right_winner},
        "oak": {"count": totals.oak.count, "exact": totals.oak.exact},
    });
    println!("{report}");
    Ok(())
}
