use crate::error::CatalogError;
use crate::loader::Catalog;
use serde_json::Value;
use std::collections::BTreeMap;

/// Typed definition of a shop pack loaded from `data/packs/*/data.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackDef {
    pub id: String,
    pub display_name: String,
    pub item_count: usize,
    pub items: Vec<String>,
    pub description: Option<String>,
}

/// Typed catalog of shop packs and their item memberships.
#[derive(Debug, Clone, Default)]
pub struct TypedPackCatalog {
    packs: BTreeMap<String, PackDef>,
    item_to_pack: BTreeMap<String, String>,
}

impl TypedPackCatalog {
    /// Parse all pack definitions from an untyped [`Catalog`].
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let raw_packs = catalog
            .collection("packs")
            .ok_or_else(|| CatalogError::missing_collection("packs"))?;
        let mut packs = BTreeMap::new();
        let mut item_to_pack = BTreeMap::new();
        for (id, value) in raw_packs {
            let def = parse_pack_def(id, value)
                .map_err(|msg| CatalogError::invalid_record(format!("pack '{id}'"), msg))?;
            for item_slug in &def.items {
                item_to_pack.insert(item_slug.clone(), def.id.clone());
            }
            packs.insert(id.clone(), def);
        }
        Ok(Self {
            packs,
            item_to_pack,
        })
    }

    /// Load `Catalog` from the default data directory and build a [`TypedPackCatalog`].
    pub fn load_default() -> Result<Self, CatalogError> {
        let catalog = Catalog::load_default()?;
        Self::from_catalog(&catalog)
    }

    pub fn get(&self, id: &str) -> Option<&PackDef> {
        self.packs.get(id)
    }

    /// Return the pack slug containing `item_slug`, if indexed.
    pub fn pack_for_item(&self, item_slug: &str) -> Option<&str> {
        self.item_to_pack.get(item_slug).map(String::as_str)
    }

    /// Return `true` when `item_slug` belongs to `pack_slug`.
    pub fn is_item_in_pack(&self, item_slug: &str, pack_slug: &str) -> bool {
        self.item_to_pack
            .get(item_slug)
            .is_some_and(|p| p == pack_slug)
    }

    pub fn len(&self) -> usize {
        self.packs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packs.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &PackDef)> {
        self.packs.iter().map(|(k, v)| (k.as_str(), v))
    }
}

fn parse_pack_def(dir_id: &str, value: &Value) -> Result<PackDef, String> {
    let id = value["id"].as_str().unwrap_or(dir_id).to_owned();
    let display_name = value["display_name"].as_str().unwrap_or(&id).to_owned();
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing 'items' array".to_owned())?
        .iter()
        .map(|v| {
            v.as_str()
                .map(ToOwned::to_owned)
                .ok_or_else(|| "pack item slug must be a string".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let item_count = value
        .get("item_count")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(items.len());

    Ok(PackDef {
        id,
        display_name,
        item_count,
        items,
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
    })
}
