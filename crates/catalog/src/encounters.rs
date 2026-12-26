use crate::effects::RunEffect;
use crate::error::CatalogError;
use crate::loader::Catalog;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Place of an encounter in the schedule of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncounterSchedule {
    pub day: u16,
    /// Position in the list of encounters the day draws from.
    pub order: u8,
}

/// One of the two choices of an encounter, or a blessing.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncounterOption {
    /// Prefix of the locale keys under `encounters`, e.g. `priest1` for `priest1Name`.
    pub locale_key: String,
    pub effects: Vec<RunEffect>,
}

impl EncounterOption {
    /// Whether the player has to choose an owned item.
    pub fn needs_target(&self) -> bool {
        self.effects.iter().any(RunEffect::needs_target)
    }
}

/// Typed definition of an encounter loaded from `data/encounters/*/data.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct EncounterDef {
    pub id: String,
    pub display_name: String,
    /// `None` for encounters that the schedule never draws.
    pub schedule: Option<EncounterSchedule>,
    pub options: Vec<EncounterOption>,
    /// Blessings that [`RunEffect::ChooseBlessing`] draws from.
    #[serde(default)]
    pub blessings: Vec<EncounterOption>,
}

/// Typed catalog of encounters parsed from `data/encounters/*/data.json`.
#[derive(Debug, Clone, Default)]
pub struct TypedEncounterCatalog {
    encounters: BTreeMap<String, EncounterDef>,
}

impl TypedEncounterCatalog {
    /// Parse all encounter definitions from an untyped [`Catalog`].
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let records = catalog
            .collection("encounters")
            .ok_or_else(|| CatalogError::missing_collection("encounters"))?;
        let mut encounters = BTreeMap::new();
        for (id, value) in records {
            let def = EncounterDef::deserialize(value).map_err(|err| {
                CatalogError::invalid_record(format!("encounter '{id}'"), err.to_string())
            })?;
            encounters.insert(id.clone(), def);
        }
        Ok(Self { encounters })
    }

    /// Load `Catalog` from the default data directory and build a [`TypedEncounterCatalog`].
    pub fn load_default() -> Result<Self, CatalogError> {
        Self::from_catalog(&Catalog::load_default()?)
    }

    pub fn get(&self, id: &str) -> Option<&EncounterDef> {
        self.encounters.get(id)
    }

    /// Encounters a scheduled day draws from, in the order the draw starts with.
    pub fn on_day(&self, day: u16) -> Vec<&EncounterDef> {
        let mut pool: Vec<(u8, &EncounterDef)> = self
            .encounters
            .values()
            .filter_map(|def| Some((def.schedule.filter(|s| s.day == day)?.order, def)))
            .collect();
        pool.sort_by_key(|(order, _)| *order);
        pool.into_iter().map(|(_, def)| def).collect()
    }

    pub fn len(&self) -> usize {
        self.encounters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.encounters.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &EncounterDef)> {
        self.encounters.iter().map(|(k, v)| (k.as_str(), v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_encounter_has_two_options() {
        let catalog = TypedEncounterCatalog::load_default().expect("encounters");
        assert_eq!(catalog.len(), 30);
        for (id, def) in catalog.iter() {
            assert_eq!(def.options.len(), 2, "{id}");
            for (index, option) in def.options.iter().enumerate() {
                // The Witch Bargain gives nothing in this version.
                let empty = (id, index) == ("mr_spook", 1);
                assert_eq!(option.effects.is_empty(), empty, "{id} {index}");
            }
        }
        assert_eq!(catalog.get("kingmidas").unwrap().blessings.len(), 10);
    }

    #[test]
    fn the_schedule_draws_from_ordered_lists() {
        let catalog = TypedEncounterCatalog::load_default().expect("encounters");
        let sizes: Vec<_> = (1..=20).map(|day| catalog.on_day(day).len()).collect();
        assert_eq!(
            sizes,
            [0, 0, 1, 8, 0, 8, 0, 1, 7, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0]
        );
        assert_eq!(catalog.on_day(4)[0].id, "pirate");
        assert!(catalog.get("miriel").unwrap().schedule.is_none());
    }
}
