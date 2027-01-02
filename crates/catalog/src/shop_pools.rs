use crate::error::CatalogError;
use crate::loader::Catalog;
use crate::products::parse_product_ref;
use oakentower_model::ProductRef;
use serde_json::Value;
use std::fmt;

/// Item rarities a shop can roll, in the order the game keeps its pools.
pub const SHOP_RARITIES: [&str; 4] = ["Common", "Rare", "Epic", "Legendary"];

/// Minimum number of active packs in a run.
///
/// If a player selects fewer than this many packs (or none at all), the game fills
/// the selection up to this count with random packs.
pub const MIN_RUN_PACKS: usize = 8;

/// Items per rarity in [`SHOP_RARITIES`] order, each list in pool order.
pub type ItemPools = [Vec<ProductRef>; 4];

/// What one pack adds to the shop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackPool {
    pub pack: String,
    pub items: ItemPools,
    pub essence: ProductRef,
}

/// Shop pools loaded from `data/shop-pools/*/data.json`, all in pool order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedShopPools {
    /// Items every solo run can find.
    pub neutral: ItemPools,
    /// Replaces `neutral` in Duos.
    pub neutral_duos: ItemPools,
    /// Packs in the order they are appended to the neutral items.
    pub packs: Vec<PackPool>,
    pub vials: Vec<ProductRef>,
    pub lesser_potions: Vec<ProductRef>,
    pub regular_potions: Vec<ProductRef>,
    pub major_potions: Vec<ProductRef>,
}

impl TypedShopPools {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let records = catalog
            .collection("shop-pools")
            .ok_or_else(|| CatalogError::missing_collection("shop-pools"))?;
        let record = |id: &str| {
            records.get(id).ok_or_else(|| {
                CatalogError::invalid_record(format!("shop pool '{id}'"), "missing record")
            })
        };
        let invalid =
            |id: &str, msg: String| CatalogError::invalid_record(format!("shop pool '{id}'"), msg);
        let items = |id: &str| parse_items(record(id)?).map_err(|msg| invalid(id, msg));
        let potions =
            |id: &str| product_list(&record(id)?["products"]).map_err(|msg| invalid(id, msg));

        let mut packs = Vec::new();
        for (id, value) in records.iter().filter(|(_, v)| v["kind"] == "pack") {
            let order = value["order"]
                .as_u64()
                .ok_or_else(|| invalid(id, "missing order".into()))?;
            let essence = value["essence"]
                .as_str()
                .ok_or_else(|| "missing essence".to_owned())
                .and_then(parse_product_ref)
                .map_err(|msg| invalid(id, msg))?;
            let pack = PackPool {
                pack: id.clone(),
                items: items(id)?,
                essence,
            };
            packs.push((order, pack));
        }
        packs.sort_by_key(|(order, _)| *order);

        Ok(Self {
            neutral: items("neutral")?,
            neutral_duos: items("neutral_duos")?,
            packs: packs.into_iter().map(|(_, pack)| pack).collect(),
            vials: potions("vials")?,
            lesser_potions: potions("lesser_potions")?,
            regular_potions: potions("regular_potions")?,
            major_potions: potions("major_potions")?,
        })
    }
}

/// A pack without a shop pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownPack(pub String);

impl fmt::Display for UnknownPack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown pack '{}'", self.0)
    }
}

impl std::error::Error for UnknownPack {}

/// Items one run can find in shops, presents and chests, in the order of the game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunPools {
    /// An item can be in a list more than once, which makes it more likely.
    pub items: ItemPools,
    /// Essences of the active packs.
    pub essences: Vec<ProductRef>,
}

impl RunPools {
    /// Builds the pools from the active pack slugs. Their order does not matter.
    ///
    /// The game fills a run with fewer than [`MIN_RUN_PACKS`] (8) chosen packs up
    /// to eight, so pass the final packs.
    pub fn new(
        pools: &TypedShopPools,
        packs: &[impl AsRef<str>],
        duos: bool,
    ) -> Result<Self, UnknownPack> {
        let packs = packs.iter().map(AsRef::as_ref);
        if let Some(unknown) = packs
            .clone()
            .find(|pack| pools.packs.iter().all(|known| known.pack != *pack))
        {
            return Err(UnknownPack(unknown.to_owned()));
        }
        let neutral = if duos {
            &pools.neutral_duos
        } else {
            &pools.neutral
        };
        let mut run = Self {
            items: neutral.clone(),
            essences: Vec::new(),
        };
        for pack in &pools.packs {
            if !packs.clone().any(|active| active == pack.pack) {
                continue;
            }
            run.essences.push(pack.essence.clone());
            for (pool, items) in run.items.iter_mut().zip(&pack.items) {
                // An item of several packs enters once, with the first of them.
                for item in items {
                    if !pool.contains(item) {
                        pool.push(item.clone());
                    }
                }
            }
        }
        Ok(run)
    }

    /// Place of a rarity in [`SHOP_RARITIES`].
    pub fn rarity_index(rarity: &str) -> Option<usize> {
        SHOP_RARITIES.iter().position(|name| *name == rarity)
    }

    pub fn of_rarity(&self, rarity: &str) -> Option<&[ProductRef]> {
        Some(&self.items[Self::rarity_index(rarity)?])
    }

    /// Adds copies of an item, which raises its chance. Returns `false` if its rarity has no pool.
    ///
    /// A Treasure Chest goes to the Epic items. That the copies go to the end of the pool is not
    /// confirmed by a recorded shop.
    pub fn add_copies(&mut self, item: &str, rarity: &str, count: u8) -> bool {
        let rarity = match item {
            "treasure_chest" => "Epic",
            _ => rarity,
        };
        let Some(index) = Self::rarity_index(rarity) else {
            return false;
        };
        self.items[index].extend((0..count).map(|_| ProductRef::item(item)));
        true
    }
}

fn parse_items(value: &Value) -> Result<ItemPools, String> {
    let mut pools = ItemPools::default();
    for (pool, rarity) in pools.iter_mut().zip(SHOP_RARITIES) {
        *pool = value["items"][rarity]
            .as_array()
            .ok_or_else(|| format!("missing {rarity} items"))?
            .iter()
            .map(|v| v.as_str().map(ProductRef::item))
            .collect::<Option<_>>()
            .ok_or_else(|| format!("{rarity} items must be strings"))?;
    }
    Ok(pools)
}

pub(crate) fn product_list(value: &Value) -> Result<Vec<ProductRef>, String> {
    value
        .as_array()
        .ok_or("missing products")?
        .iter()
        .map(|v| parse_product_ref(v.as_str().ok_or("product must be a string")?))
        .collect()
}
