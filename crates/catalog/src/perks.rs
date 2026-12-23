use crate::loader::Catalog;
use serde_json::Value;
use std::collections::BTreeMap;

/// Typed definition of a perk loaded from `oakentower-data/data/perks/*/data.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerkDef {
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    pub details: Option<String>,
}

/// Typed catalog of perks parsed from `oakentower-data/data/perks/*/data.json`.
#[derive(Debug, Clone, Default)]
pub struct TypedPerkCatalog {
    perks: BTreeMap<String, PerkDef>,
}

impl TypedPerkCatalog {
    /// Parse all perk definitions from an untyped [`Catalog`].
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, String> {
        let raw_perks = catalog
            .collection("perks")
            .ok_or_else(|| "catalog missing 'perks' collection".to_owned())?;
        let mut perks = BTreeMap::new();
        for (id, value) in raw_perks {
            let def = parse_perk_def(id, value)
                .map_err(|e| format!("failed to parse perk '{id}': {e}"))?;
            perks.insert(id.clone(), def);
        }
        Ok(Self { perks })
    }

    /// Load `Catalog` from env/sibling `oakentower-data` and build a [`TypedPerkCatalog`].
    pub fn load_from_env_or_sibling() -> Result<Self, String> {
        let catalog = Catalog::load_from_env_or_sibling()?;
        Self::from_catalog(&catalog)
    }

    pub fn perk_def(&self, slug: &str) -> Option<&PerkDef> {
        self.perks.get(slug)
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
