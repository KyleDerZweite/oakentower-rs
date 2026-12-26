use crate::error::CatalogError;
use crate::loader::Catalog;
use crate::products::parse_product_ref;
use oakentower_model::ProductRef;
use serde_json::Value;

/// Item rarities a shop can roll, in the order the game keeps its pools.
pub const SHOP_RARITIES: [&str; 4] = ["Common", "Rare", "Epic", "Legendary"];

/// Item slugs per rarity in [`SHOP_RARITIES`] order, each list in pool order.
pub type RarityPools = [Vec<String>; 4];

/// What one pack adds to the shop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackPool {
    pub pack: String,
    pub items: RarityPools,
    pub essence: ProductRef,
}

/// Shop pools loaded from `data/shop-pools/*/data.json`, all in pool order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedShopPools {
    /// Items every solo run can find.
    pub neutral: RarityPools,
    /// Replaces `neutral` in Duos.
    pub neutral_duos: RarityPools,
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

fn parse_items(value: &Value) -> Result<RarityPools, String> {
    let mut pools = RarityPools::default();
    for (pool, rarity) in pools.iter_mut().zip(SHOP_RARITIES) {
        *pool = value["items"][rarity]
            .as_array()
            .ok_or_else(|| format!("missing {rarity} items"))?
            .iter()
            .map(|v| v.as_str().map(ToOwned::to_owned))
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
