use crate::effects::RunEffect;
use crate::error::CatalogError;
use crate::loader::Catalog;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Effects a perk has at the start of some days.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerkDays {
    #[serde(default)]
    pub days: Vec<u16>,
    /// Repeats the effects on this day and every later one.
    #[serde(default)]
    pub from_day: Option<u16>,
    pub effects: Vec<RunEffect>,
}

impl PerkDays {
    pub fn includes(&self, day: u16) -> bool {
        self.days.contains(&day) || self.from_day.is_some_and(|from| day >= from)
    }
}

/// Effects a perk has when the player reaches a level.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerkLevel {
    pub level: u16,
    pub effects: Vec<RunEffect>,
}

/// Typed definition of a perk loaded from `data/perks/*/data.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PerkDef {
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    pub details: Option<String>,
    /// Effects at the start of the run.
    pub start: Vec<RunEffect>,
    pub on_days: Vec<PerkDays>,
    pub on_level: Option<PerkLevel>,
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
            let def = PerkDef::deserialize(value).map_err(|err| {
                CatalogError::invalid_record(format!("perk '{id}'"), err.to_string())
            })?;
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
