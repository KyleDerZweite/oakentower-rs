use crate::error::CatalogError;
use crate::loader::Catalog;
use crate::value;
use oakentower_model::{ProductKind, ProductRef};
use serde_json::Value;
use std::collections::BTreeMap;

/// Essence that a pack adds to the Essence Chest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackEssence {
    /// Pack slug, e.g. `frosty`.
    pub pack: String,
    pub essence: ProductRef,
}

/// What Treasure Chest gives on top of its sell value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreasureSale {
    pub goblets: u32,
    pub gold: u32,
    pub income: u32,
}

/// Where a chest takes its offers from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChestContents {
    /// The run's shop pool of this item rarity.
    Rarity(String),
    /// Fixed pool in game order.
    Fixed(Vec<ProductRef>),
    /// The Essences of the run's active packs.
    Essences(Vec<PackEssence>),
    /// Sold instead of opened. Sale rewards per star level.
    Sale([TreasureSale; 4]),
}

/// Typed definition of a chest loaded from `data/chest/*/data.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChestDef {
    pub id: String,
    pub display_name: String,
    /// Player levels at which a merge grants this chest, both ends included.
    pub merge_level: Option<(u32, Option<u32>)>,
    /// Gold for selling the chest unopened. `None` for Treasure Chest, which is an item.
    pub sell_price: Option<f64>,
    /// Number of offers without perks.
    pub offers: usize,
    pub contents: ChestContents,
}

/// Typed catalog of chests.
#[derive(Debug, Clone, Default)]
pub struct TypedChestCatalog {
    chests: BTreeMap<String, ChestDef>,
}

impl TypedChestCatalog {
    /// Parse all chests. Every candidate must point to an existing record.
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let records = catalog
            .collection("chest")
            .ok_or_else(|| CatalogError::missing_collection("chest"))?;
        let chests = records
            .iter()
            .map(|(id, record)| {
                let def = parse_chest(catalog, id, record)
                    .map_err(|msg| CatalogError::invalid_record(format!("chest '{id}'"), msg))?;
                Ok((id.clone(), def))
            })
            .collect::<Result<_, CatalogError>>()?;
        Ok(Self { chests })
    }

    pub fn load_default() -> Result<Self, CatalogError> {
        Self::from_catalog(&Catalog::load_default()?)
    }

    pub fn get(&self, id: &str) -> Option<&ChestDef> {
        self.chests.get(id)
    }

    /// The chest a merge grants at this player level.
    pub fn merge_reward(&self, level: u32) -> Option<&ChestDef> {
        self.chests.values().find(|chest| {
            chest
                .merge_level
                .is_some_and(|(min, max)| level >= min && max.is_none_or(|max| level <= max))
        })
    }

    /// All chests, sorted by slug.
    pub fn iter(&self) -> impl Iterator<Item = &ChestDef> {
        self.chests.values()
    }
}

fn parse_chest(catalog: &Catalog, id: &str, record: &Value) -> Result<ChestDef, String> {
    let merge_level = match record.get("merge_level") {
        None => None,
        Some(levels) => {
            let bound = |field| match levels.get(field) {
                None => Ok(None),
                Some(_) => value::count(levels, field).map(Some),
            };
            Some((bound("min")?.unwrap_or(0), bound("max")?))
        }
    };
    let contents = if record.get("on_sale").is_some() {
        ChestContents::Sale([
            parse_sale(record, "0")?,
            parse_sale(record, "1")?,
            parse_sale(record, "2")?,
            parse_sale(record, "3")?,
        ])
    } else if merge_level.is_some() {
        ChestContents::Rarity(value::text(record, "rarity")?)
    } else if record.get("consumable_class").is_some() {
        ChestContents::Essences(
            value::array(record, "candidates")?
                .iter()
                .map(|entry| parse_essence(catalog, entry))
                .collect::<Result<_, _>>()?,
        )
    } else {
        ChestContents::Fixed(
            value::strings(record, "candidates")?
                .iter()
                .map(|slug| value::product(catalog, ProductKind::Item, slug))
                .collect::<Result<_, _>>()?,
        )
    };
    Ok(ChestDef {
        id: id.to_owned(),
        display_name: value::text(record, "display_name")?,
        merge_level,
        sell_price: match contents {
            ChestContents::Sale(_) => None,
            _ => Some(value::amount(record, "sell_price")?),
        },
        offers: value::count(record, "offers")? as usize,
        contents,
    })
}

fn parse_sale(record: &Value, star: &str) -> Result<TreasureSale, String> {
    let sale = &record["on_sale"][star];
    Ok(TreasureSale {
        goblets: value::count(sale, "goblets")?,
        gold: value::count(sale, "gold")?,
        income: value::count(sale, "income")?,
    })
}

fn parse_essence(catalog: &Catalog, entry: &Value) -> Result<PackEssence, String> {
    let pack = value::text(entry, "pack")?;
    if !catalog
        .collection("packs")
        .is_some_and(|packs| packs.contains_key(&pack))
    {
        return Err(format!("no record for 'packs/{pack}'"));
    }
    Ok(PackEssence {
        pack,
        essence: value::product(catalog, ProductKind::Potion, &value::text(entry, "id")?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_reward_follows_the_player_level() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let tier = |level| chests.merge_reward(level).map(|chest| chest.id.as_str());
        assert_eq!(tier(1), Some("rare"));
        assert_eq!(tier(2), Some("rare"));
        assert_eq!(tier(3), Some("epic"));
        assert_eq!(tier(4), Some("epic"));
        assert_eq!(tier(5), Some("legendary"));
        assert_eq!(tier(30), Some("legendary"));
    }

    #[test]
    fn sell_values_and_offer_counts() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let facts = |id: &str| {
            let chest = chests.get(id).unwrap();
            (chest.offers, chest.sell_price)
        };
        assert_eq!(facts("rare"), (3, Some(15.0)));
        assert_eq!(facts("epic"), (3, Some(20.0)));
        assert_eq!(facts("legendary"), (3, Some(25.0)));
        assert_eq!(facts("cursed"), (3, Some(15.0)));
        assert_eq!(facts("backpack"), (3, Some(15.0)));
        assert_eq!(facts("essence"), (2, Some(15.0)));
        assert_eq!(facts("treasure_chest"), (0, None));
    }

    #[test]
    fn every_themed_pack_has_one_essence() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let ChestContents::Essences(essences) = &chests.get("essence").unwrap().contents else {
            panic!("essence chest must hold essences");
        };
        let packs: std::collections::BTreeSet<_> =
            essences.iter().map(|e| e.pack.as_str()).collect();
        assert_eq!(packs.len(), 14);
        assert!(!packs.contains("neutral"));
        assert!(
            essences
                .iter()
                .any(|e| e.pack == "frosty" && e.essence.id == "frost_essence")
        );
    }
}
