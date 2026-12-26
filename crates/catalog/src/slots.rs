use crate::error::CatalogError;
use crate::loader::Catalog;
use oakentower_model::SlotKind;
use serde_json::Value;
use std::collections::BTreeMap;

/// Typed definition of a tower slot loaded from `data/slots/*/data.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotDef {
    pub id: String,
    pub kind: SlotKind,
    pub display_name: String,
    pub category: Option<String>,
    /// `unobtainable` for unused slots, otherwise absent.
    pub availability: Option<String>,
    pub applies_to: Option<String>,
    pub effect: Option<String>,
    pub scaling: Option<String>,
}

impl SlotDef {
    /// Numeric `stat_` granted by this slot on `day`, if applicable.
    pub fn stat_value(&self, day: u16) -> Option<f64> {
        self.kind.stat_value(day)
    }
}

/// Typed catalog of tower slots parsed from `data/slots/*/data.json`.
#[derive(Debug, Clone, Default)]
pub struct TypedSlotCatalog {
    slots: BTreeMap<String, SlotDef>,
}

impl TypedSlotCatalog {
    /// Parse all slot definitions from an untyped [`Catalog`].
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let raw_slots = catalog
            .collection("slots")
            .ok_or_else(|| CatalogError::missing_collection("slots"))?;
        let mut slots = BTreeMap::new();
        for (id, value) in raw_slots {
            let def = parse_slot_def(id, value)
                .map_err(|msg| CatalogError::invalid_record(format!("slot '{id}'"), msg))?;
            slots.insert(id.clone(), def);
        }
        Ok(Self { slots })
    }

    /// Load `Catalog` from the default data directory and build a [`TypedSlotCatalog`].
    pub fn load_default() -> Result<Self, CatalogError> {
        let catalog = Catalog::load_default()?;
        Self::from_catalog(&catalog)
    }

    pub fn get(&self, id: &str) -> Option<&SlotDef> {
        self.slots.get(id)
    }

    /// Resolve a slot identifier (slug or legacy name) to a [`SlotKind`].
    pub fn kind(&self, id: &str) -> SlotKind {
        self.slots
            .get(id)
            .map(|def| def.kind.clone())
            .unwrap_or_else(|| SlotKind::parse(id))
    }

    /// Numeric `stat_` for a slot identifier on `day`.
    pub fn stat_value(&self, id: &str, day: u16) -> Option<f64> {
        self.kind(id).stat_value(day)
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &SlotDef)> {
        self.slots.iter().map(|(k, v)| (k.as_str(), v))
    }
}

fn parse_slot_def(dir_id: &str, value: &Value) -> Result<SlotDef, String> {
    let id = value["id"].as_str().unwrap_or(dir_id).to_owned();
    let display_name = value["display_name"].as_str().unwrap_or(&id).to_owned();
    let kind = SlotKind::parse(&id);

    Ok(SlotDef {
        id,
        kind,
        display_name,
        category: value
            .get("category")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        availability: value
            .get("availability")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        applies_to: value
            .get("applies_to")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        effect: value
            .get("effect")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        scaling: value
            .get("scaling")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
    })
}
