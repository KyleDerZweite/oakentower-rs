//! Packs the catalog into one JSON file, so that the program works without a `data/` directory.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Same list as in `oakentower-catalog`, which rejects a bundle that lacks one.
const COLLECTIONS: [&str; 14] = [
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
    "shop-pools",
    "lucky-shops",
];

fn main() {
    let root = Path::new("../..");
    let version_path = root.join("GAME_VERSION");
    let game_version = read(&version_path);

    let mut collections = BTreeMap::new();
    for group in COLLECTIONS {
        collections.insert(group, read_collection(&root.join("data").join(group)));
    }

    let bundle = json!({
        "game_version": game_version.trim(),
        "collections": collections,
    });
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let out_path = out_dir.join("catalog_bundle.json");
    fs::write(&out_path, bundle.to_string())
        .unwrap_or_else(|err| panic!("{}: {err}", out_path.display()));
}

fn read_collection(dir: &Path) -> BTreeMap<String, Value> {
    println!("cargo:rerun-if-changed={}", dir.display());
    let fail = |err: std::io::Error| -> ! { panic!("{}: {err}", dir.display()) };
    let mut records = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|err| fail(err)) {
        let entry = entry.unwrap_or_else(|err| fail(err));
        if !entry.file_type().unwrap_or_else(|err| fail(err)).is_dir() {
            continue;
        }
        let path = entry.path().join("data.json");
        let record = serde_json::from_str(&read(&path))
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        records.insert(entry.file_name().to_string_lossy().into_owned(), record);
    }
    records
}

fn read(path: &Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    fs::read_to_string(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}
