use crate::error::CatalogError;
use crate::loader::Catalog;
use serde_json::Value;
use std::collections::BTreeMap;

/// Typed definition of a perk loaded from `data/perks/*/data.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerkDef {
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    pub details: Option<String>,
}

/// Typed catalog of perks parsed from `data/perks/*/data.json`.
#[derive(Debug, Clone, Default)]
pub struct TypedPerkCatalog {
    perks: BTreeMap<String, PerkDef>,
}

impl TypedPerkCatalog {
    /// Parse all perk definitions from an untyped [`Catalog`].
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let raw_perks = catalog
            .collection("perks")
            .ok_or_else(|| CatalogError::missing_collection("perks"))?;
        let mut perks = BTreeMap::new();
        for (id, value) in raw_perks {
            let def = parse_perk_def(id, value)
                .map_err(|msg| CatalogError::invalid_record(format!("perk '{id}'"), msg))?;
            perks.insert(id.clone(), def);
        }
        Ok(Self { perks })
    }

    /// Load `Catalog` from the default data directory and build a [`TypedPerkCatalog`].
    pub fn load_default() -> Result<Self, CatalogError> {
        let catalog = Catalog::load_default()?;
        Self::from_catalog(&catalog)
    }

    pub fn get(&self, id: &str) -> Option<&PerkDef> {
        self.perks.get(id)
    }

    pub fn len(&self) -> usize {
        self.perks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.perks.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &PerkDef)> {
        self.perks.iter().map(|(k, v)| (k.as_str(), v))
    }
}

fn parse_perk_def(dir_id: &str, value: &Value) -> Result<PerkDef, String> {
    let id = value["id"].as_str().unwrap_or(dir_id).to_owned();
    let display_name = value["display_name"].as_str().unwrap_or(&id).to_owned();

    Ok(PerkDef {
        id,
        display_name,
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        details: value
            .get("details")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
    })
}
