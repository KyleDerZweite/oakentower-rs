use crate::ShopError;
use crate::lucky::GROUPS;
use oakentower_catalog::{
    Catalog, CatalogError, ProductDef, TypedLuckyShops, TypedProductCatalog, TypedShopPools,
};
use oakentower_model::{ProductKind, ProductRef};
use std::collections::HashMap;

/// Catalog views the shop needs.
#[derive(Debug, Clone)]
pub struct ShopCatalog {
    pub products: TypedProductCatalog,
    pub pools: TypedShopPools,
    pub lucky_shops: TypedLuckyShops,
    pub(crate) early_variants: Vec<u8>,
    pub(crate) group_variants: [Vec<u8>; 3],
    pack_names: Vec<String>,
    item_pack_indices: HashMap<String, Vec<u16>>,
}

impl ShopCatalog {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let products = TypedProductCatalog::from_catalog(catalog)?;
        let pools = TypedShopPools::from_catalog(catalog)?;
        let lucky_shops = TypedLuckyShops::from_catalog(catalog)?;

        let early_variants = lucky_shops
            .iter()
            .filter(|shop| shop.before_day_8)
            .map(|shop| shop.number)
            .collect();
        let group_variants = GROUPS.map(|chance| {
            lucky_shops
                .iter()
                .filter(|shop| shop.group_chance == Some(chance))
                .map(|shop| shop.number)
                .collect()
        });

        let mut pack_names: Vec<String> = Vec::new();
        let mut pack_ids: HashMap<String, u16> = HashMap::new();
        let mut item_pack_indices = HashMap::new();
        for def in products.iter() {
            if def.product.kind != ProductKind::Item {
                continue;
            }
            let mut indices = Vec::new();
            for pack in &def.packs {
                if pack == "Neutral" {
                    continue;
                }
                let id = if let Some(&id) = pack_ids.get(pack.as_str()) {
                    id
                } else {
                    let id = pack_names.len() as u16;
                    pack_names.push(pack.clone());
                    pack_ids.insert(pack.clone(), id);
                    id
                };
                indices.push(id);
            }
            item_pack_indices.insert(def.product.id.clone(), indices);
        }

        Ok(Self {
            products,
            pools,
            lucky_shops,
            early_variants,
            group_variants,
            pack_names,
            item_pack_indices,
        })
    }

    pub(crate) fn product(&self, product: &ProductRef) -> Result<&ProductDef, ShopError> {
        self.products
            .get(product)
            .ok_or_else(|| ShopError::UnknownProduct(product.clone()))
    }

    /// Packs of an item that raise its chance when the player owns items of the same pack.
    pub(crate) fn thematic_packs(
        &self,
        item: &ProductRef,
    ) -> Result<impl Iterator<Item = &str>, ShopError> {
        let def = self.product(item)?;
        Ok(def
            .packs
            .iter()
            .map(String::as_str)
            .filter(|pack| *pack != "Neutral"))
    }

    pub(crate) fn pack_count(&self) -> usize {
        self.pack_names.len()
    }

    pub(crate) fn pack_id(&self, pack: &str) -> Option<u16> {
        self.pack_names
            .iter()
            .position(|name| name == pack)
            .map(|i| i as u16)
    }

    /// Precomputed thematic pack indices for an item slug.
    pub(crate) fn item_pack_indices(&self, item_id: &str) -> Result<&[u16], ShopError> {
        self.item_pack_indices
            .get(item_id)
            .map(Vec::as_slice)
            .ok_or_else(|| ShopError::UnknownProduct(ProductRef::item(item_id)))
    }
}
