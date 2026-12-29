//! Finds the catalog: a given directory, the usual places, or the copy inside this program.

use std::path::Path;

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};

/// The catalog at build time, written by `build.rs`.
pub const EMBEDDED_CATALOG_BUNDLE: &str =
    include_str!(concat!(env!("OUT_DIR"), "/catalog_bundle.json"));

pub fn load_embedded_catalog() -> Result<Catalog, String> {
    Catalog::from_bundle(EMBEDDED_CATALOG_BUNDLE)
        .map_err(|err| format!("failed to load the embedded catalog: {err}"))
}

/// Uses the embedded catalog only if no directory is given or found. An invalid `OAKEN_DATA_DIR`
/// is an error.
pub fn load_catalog(data_dir: Option<&Path>) -> Result<Catalog, String> {
    if let Some(dir) = data_dir {
        return load_dir(dir);
    }
    match resolve_data_dir().map_err(|err| err.to_string())? {
        Some(dir) => load_dir(&dir),
        None => load_embedded_catalog(),
    }
}

pub fn load_item_catalog(data_dir: Option<&Path>) -> Result<TypedItemCatalog, String> {
    let catalog = load_catalog(data_dir)?;
    TypedItemCatalog::from_catalog(&catalog).map_err(|err| err.to_string())
}

fn load_dir(dir: &Path) -> Result<Catalog, String> {
    Catalog::load(dir)
        .map_err(|err| format!("failed to load catalog from '{}': {err}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_catalog_equals_the_files() {
        let embedded = load_embedded_catalog().unwrap();
        assert!(
            embedded == Catalog::load_default().unwrap(),
            "the embedded catalog differs from data/"
        );
    }

    #[test]
    fn a_missing_data_dir_is_an_error() {
        let err = load_catalog(Some(Path::new("/nonexistent/catalog"))).unwrap_err();
        assert!(err.contains("/nonexistent/catalog"), "{err}");
    }
}
