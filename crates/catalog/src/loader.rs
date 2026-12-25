use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Locate a catalog root (`GAME_VERSION` + `data/`) in priority order:
/// 1. `OAKEN_DATA_DIR` (returns an error if set to a path that is not a valid catalog root)
/// 2. Workspace root (relative to `CARGO_MANIFEST_DIR`)
/// 3. Current working directory
pub fn resolve_data_dir() -> Result<Option<PathBuf>, String> {
    let env_val = std::env::var("OAKEN_DATA_DIR").ok();
    resolve_data_dir_with_env(env_val.as_deref())
}

fn is_catalog_root(path: &Path) -> bool {
    path.join("GAME_VERSION").is_file() && path.join("data/items").is_dir()
}

fn resolve_data_dir_with_env(env_path: Option<&str>) -> Result<Option<PathBuf>, String> {
    if let Some(env_path) = env_path {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            if is_catalog_root(&candidate) {
                return Ok(Some(candidate));
            }
            return Err(format!(
                "OAKEN_DATA_DIR='{}' is not a valid catalog root (expected GAME_VERSION and data/items)",
                candidate.display()
            ));
        }
    }

    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if is_catalog_root(&workspace_root) {
        return Ok(Some(workspace_root));
    }

    let cwd = PathBuf::from(".");
    if is_catalog_root(&cwd) {
        return Ok(Some(cwd));
    }

    Ok(None)
}

#[derive(Default)]
pub struct Catalog {
    records: BTreeMap<String, BTreeMap<String, Value>>,
}

impl Catalog {
    /// Read a local game data snapshot without requiring Git or network access.
    pub fn load(root: &Path) -> Result<Self, String> {
        let version =
            std::fs::read_to_string(root.join("GAME_VERSION")).map_err(|e| e.to_string())?;
        let expected = include_str!("../../../GAME_VERSION").trim();
        if version.trim() != expected {
            return Err(format!(
                "expected game {expected}, found {}",
                version.trim()
            ));
        }
        let mut catalog = Self::default();
        for group in [
            "items",
            "potions",
            "presents",
            "chest",
            "slots",
            "candy",
            "packs",
            "perks",
            "encounters",
            "status-effects",
            "tags",
            "rarities",
        ] {
            let path = root.join("data").join(group);
            let dirs = std::fs::read_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            for dir in dirs {
                let dir = dir.map_err(|e| e.to_string())?;
                if !dir.file_type().map_err(|e| e.to_string())?.is_dir() {
                    continue;
                }
                let file = dir.path().join("data.json");
                let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                catalog
                    .insert(group, &dir.file_name().to_string_lossy(), &bytes)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
            }
            if !catalog.records.contains_key(group) {
                return Err(format!("empty collection: {group}"));
            }
        }
        Ok(catalog)
    }

    /// Load `Catalog` from `OAKEN_DATA_DIR` or the repository's `data/` directory.
    pub fn load_from_env_or_sibling() -> Result<Self, String> {
        let root = resolve_data_dir()?.ok_or_else(|| {
            "could not locate catalog root (set OAKEN_DATA_DIR or run from workspace with data/)"
                .to_owned()
        })?;
        Self::load(&root)
    }

    fn insert(&mut self, group: &str, id: &str, bytes: &[u8]) -> Result<(), String> {
        let record: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if record["id"].as_str() != Some(id) {
            return Err("record ID differs from directory".into());
        }
        if group == "items" {
            let stars = record["star_stats"]
                .as_object()
                .ok_or("missing star_stats")?;
            for star in ["0", "1", "2", "3"] {
                let stats = stars
                    .get(star)
                    .and_then(Value::as_object)
                    .ok_or_else(|| format!("missing star {star}"))?;
                if stats.is_empty() || !stats.values().all(Value::is_number) {
                    return Err(format!("invalid stats for star {star}"));
                }
            }
        }
        self.records
            .entry(group.into())
            .or_default()
            .insert(id.into(), record);
        Ok(())
    }

    pub fn collection(&self, group: &str) -> Option<&BTreeMap<String, Value>> {
        self.records.get(group)
    }

    pub fn item_stat(&self, id: &str, star: u8, stat: &str) -> Option<f64> {
        self.collection("items")?.get(id)?["star_stats"][star.to_string()][stat].as_f64()
    }
}

#[test]
fn missing_stats_are_distinct_from_zero() {
    let mut c = Catalog::default();
    let data = br#"{"id":"test","star_stats":{"0":{"damage":0},"1":{"damage":1},"2":{"damage":2},"3":{"damage":3}}}"#;
    assert!(c.insert("items", "other", data).is_err());
    assert!(
        c.insert("items", "test", br#"{"id":"test","star_stats":{}}"#)
            .is_err()
    );
    c.insert("items", "test", data).unwrap();
    assert_eq!(c.item_stat("test", 0, "damage"), Some(0.0));
    assert_eq!(c.item_stat("test", 1, "crit"), None);
    assert_eq!(c.item_stat("test", 4, "damage"), None);
}

#[test]
fn invalid_oaken_data_dir_fails_instead_of_falling_back() {
    let err = resolve_data_dir_with_env(Some("/nonexistent/oakentower-data-path"))
        .expect_err("invalid OAKEN_DATA_DIR must fail loudly");
    assert!(
        err.contains("OAKEN_DATA_DIR"),
        "expected error mentioning OAKEN_DATA_DIR, got: {err}"
    );
}
