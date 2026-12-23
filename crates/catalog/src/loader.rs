use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Locate an `oakentower-data` snapshot in priority order:
/// 1. `OAKEN_DATA_DIR`
/// 2. `data/.local` (relative to workspace root)
/// 3. `../oakentower-data` (local sibling repo)
pub fn resolve_data_dir() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("OAKEN_DATA_DIR") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            if candidate.join("GAME_VERSION").is_file() {
                return Some(candidate);
            }
        }
    }

    let workspace_local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/.local");
    if workspace_local.join("GAME_VERSION").is_file() {
        return Some(workspace_local);
    }

    let manifest_sibling = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../oakentower-data");
    if manifest_sibling.join("GAME_VERSION").is_file() {
        return Some(manifest_sibling);
    }

    let rel_sibling = PathBuf::from("../oakentower-data");
    if rel_sibling.join("GAME_VERSION").is_file() {
        return Some(rel_sibling);
    }

    None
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

    /// Load `Catalog` from `OAKEN_DATA_DIR` or a sibling `../oakentower-data` directory.
    pub fn load_from_env_or_sibling() -> Result<Self, String> {
        let root = resolve_data_dir().ok_or_else(|| {
            "could not locate oakentower-data (set OAKEN_DATA_DIR or place ../oakentower-data)"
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
