//! Print aggregate results for the current catalog and its fixtures.
use oakentower_catalog::{Catalog, TypedItemCatalog, game_version, resolve_data_dir};
use oakentower_combat::accuracy::{Bands, REPLAY_LIMIT, Reproduction, STOCHASTIC_SEEDS, reproduce};
use oakentower_combat::{Accuracy, SimConfig};
use oakentower_records::FightObservation;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, num::NonZeroU32, path::Path, path::PathBuf, thread};

const CACHE_SCHEMA: u64 = 1;

fn fnv1a_update(state: &mut u128, bytes: &[u8]) {
    for &b in bytes {
        *state ^= u128::from(b);
        *state = state.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut state: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    fnv1a_update(&mut state, bytes);
    format!("{state:032x}")
}

fn collect_data_files(dir: &Path, skip: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path == skip {
            continue;
        }
        if path.is_dir() {
            collect_data_files(&path, skip, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn compute_sim_fingerprint(root: &Path) -> Result<String, String> {
    let mut state: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    if let Ok(exe) = std::env::current_exe()
        && let Ok(bytes) = fs::read(exe)
    {
        fnv1a_update(&mut state, &bytes);
    }
    let data_dir = root.join("data");
    let fixtures_dir = data_dir.join("fixtures");
    let mut files = Vec::new();
    collect_data_files(&data_dir, &fixtures_dir, &mut files)?;
    files.sort();
    for file in files {
        let rel = file.strip_prefix(&data_dir).unwrap_or(&file);
        fnv1a_update(&mut state, rel.to_string_lossy().as_bytes());
        let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        fnv1a_update(&mut state, &bytes);
    }
    Ok(format!("{state:032x}"))
}

fn bucket_name(result: Reproduction) -> &'static str {
    match result {
        Reproduction::Exact { .. } => "exact",
        Reproduction::WrongWinner => "wrong_winner",
        Reproduction::DifferentOutcome { relative_error, .. } if relative_error < 0.05 => {
            "under_five"
        }
        Reproduction::DifferentOutcome { relative_error, .. } if relative_error < 0.50 => {
            "under_fifty"
        }
        Reproduction::DifferentOutcome { .. } => "at_least_fifty",
    }
}

fn add_bucket(bands: &mut Bands, bucket: &str) {
    match bucket {
        "exact" => bands.exact += 1,
        "under_five" => bands.under_five += 1,
        "under_fifty" => bands.under_fifty += 1,
        "at_least_fifty" => bands.at_least_fifty += 1,
        "wrong_winner" => bands.wrong_winner += 1,
        _ => {}
    }
}

#[derive(Clone)]
struct CachedFixture {
    hash: String,
    random: bool,
    bucket: String,
}

fn load_cache(path: &Path, fingerprint: &str) -> BTreeMap<String, CachedFixture> {
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return BTreeMap::new();
    };
    if value.get("schema_version").and_then(Value::as_u64) != Some(CACHE_SCHEMA) {
        return BTreeMap::new();
    }
    if value.get("sim_fingerprint").and_then(Value::as_str) != Some(fingerprint) {
        return BTreeMap::new();
    }
    let Some(entries) = value.get("fixtures").and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for (key, item) in entries {
        if let (Some(hash), Some(random), Some(bucket)) = (
            item.get("hash").and_then(Value::as_str),
            item.get("random").and_then(Value::as_bool),
            item.get("bucket").and_then(Value::as_str),
        ) {
            map.insert(
                key.clone(),
                CachedFixture {
                    hash: hash.to_owned(),
                    random,
                    bucket: bucket.to_owned(),
                },
            );
        }
    }
    map
}

fn save_cache(
    path: &Path,
    fingerprint: &str,
    entries: &BTreeMap<String, CachedFixture>,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut fixtures = Map::new();
    for (key, entry) in entries {
        fixtures.insert(
            key.clone(),
            json!({
                "hash": entry.hash,
                "random": entry.random,
                "bucket": entry.bucket,
            }),
        );
    }
    let payload = json!({
        "schema_version": CACHE_SCHEMA,
        "sim_fingerprint": fingerprint,
        "fixtures": fixtures,
    });
    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn bands(b: &Bands) -> Value {
    json!({"exact": b.exact, "under_five": b.under_five,
        "under_fifty": b.under_fifty, "at_least_fifty": b.at_least_fifty, "wrong_winner": b.wrong_winner})
}

fn counts(b: &Bands) -> Value {
    let mut result = bands(b);
    result["count"] = json!(b.count());
    result["points"] = json!(b.points());
    result
}

/// Replay one group on every available core. The order of the fights does not affect the counts.
fn replay_group(
    group: &str,
    paths: &[PathBuf],
    oak: bool,
    catalog: &TypedItemCatalog,
    cache: Option<&BTreeMap<String, CachedFixture>>,
) -> Result<(Value, BTreeMap<String, CachedFixture>), String> {
    let next = AtomicUsize::new(0);
    let replay = || {
        let mut results = Vec::new();
        while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
            let fail = |error: String| format!("{}: {error}", path.display());
            let file_name = path.file_name().unwrap().to_string_lossy();
            let cache_key = format!("{group}/{file_name}");
            let bytes = fs::read(path).map_err(|e| fail(e.to_string()))?;
            let file_hash = hash_bytes(&bytes);
            if let Some(cached) = cache.and_then(|map| map.get(&cache_key))
                && cached.hash == file_hash
            {
                results.push((cache_key, cached.clone()));
                continue;
            }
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
            results.push((
                cache_key,
                CachedFixture {
                    hash: file_hash,
                    random: evaluation.first_decision.is_some(),
                    bucket: bucket_name(evaluation.outcome).to_owned(),
                },
            ));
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
    let mut updated = BTreeMap::new();
    for (key, entry) in results.into_iter().flatten() {
        if entry.random {
            add_bucket(&mut stochastic, &entry.bucket);
        } else {
            add_bucket(&mut deterministic, &entry.bucket);
        }
        updated.insert(key, entry);
    }
    Ok((
        json!({"deterministic":counts(&deterministic),"stochastic":counts(&stochastic)}),
        updated,
    ))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (totals_only, cache_path) = match args.as_slice() {
        [] => (false, None),
        [flag] if flag == "--totals" => (true, None),
        [flag, cache_flag, path] if flag == "--totals" && cache_flag == "--cache" => {
            (true, Some(PathBuf::from(path)))
        }
        _ => return Err("usage: accuracy [--totals [--cache <path>]]".into()),
    };
    let root = resolve_data_dir()?.ok_or("catalog root not found")?;
    let catalog = TypedItemCatalog::from_catalog(&Catalog::load(&root)?)?;
    let runs = NonZeroU32::new(40).unwrap();
    let mut totals = Accuracy::new(runs);

    let (fingerprint, existing_cache) = if let Some(path) = cache_path.as_deref() {
        let fp = compute_sim_fingerprint(&root)?;
        let loaded = load_cache(path, &fp);
        (Some(fp), Some(loaded))
    } else {
        (None, None)
    };
    let mut next_cache = BTreeMap::new();

    let mut published = json!({"game_version":game_version(), "first_seed":0, "max_runs":REPLAY_LIMIT, "weights":bands(&Bands::WEIGHTS)});
    let mut misses = BTreeMap::new();
    for group in ["combat", "oak"] {
        let mut paths = fs::read_dir(root.join("data/fixtures").join(group))?
            .map(|entry| entry.map(|file| file.path()))
            .collect::<Result<Vec<_>, _>>()?;
        paths.retain(|path| path.extension().is_some_and(|ext| ext == "json"));
        paths.sort();
        if totals_only {
            let (group_json, group_cache) = replay_group(
                group,
                &paths,
                group == "oak",
                &catalog,
                existing_cache.as_ref(),
            )?;
            published[group] = group_json;
            next_cache.extend(group_cache);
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
        if let (Some(path), Some(fp)) = (cache_path.as_deref(), fingerprint.as_deref()) {
            save_cache(path, fp, &next_cache)?;
        }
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
