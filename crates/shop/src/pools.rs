use crate::ShopError;
use oakentower_catalog::shop_pools::ItemPools;
use oakentower_catalog::{
    Catalog, CatalogError, ProductDef, SHOP_RARITIES, TypedLuckyShops, TypedProductCatalog,
    TypedShopPools,
};
use oakentower_model::ProductRef;

/// Catalog views the shop needs.
#[derive(Debug, Clone)]
pub struct ShopCatalog {
    pub products: TypedProductCatalog,
    pub pools: TypedShopPools,
    pub lucky_shops: TypedLuckyShops,
}

impl ShopCatalog {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        Ok(Self {
            products: TypedProductCatalog::from_catalog(catalog)?,
            pools: TypedShopPools::from_catalog(catalog)?,
            lucky_shops: TypedLuckyShops::from_catalog(catalog)?,
        })
    }

    pub(crate) fn product(&self, product: &ProductRef) -> Result<&ProductDef, ShopError> {
        self.products
            .get(product)
            .ok_or_else(|| ShopError::UnknownProduct(product.clone()))
    }

    /// Packs of an item that raise its chance when the player owns items of the same pack.
    pub(crate) fn thematic_packs(&self, item: &ProductRef) -> Result<Vec<&str>, ShopError> {
        let def = self.product(item)?;
        Ok(def
            .packs
            .iter()
            .map(String::as_str)
            .filter(|pack| *pack != "Neutral")
            .collect())
    }
}

/// Items one run can find in its shops, in the order of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunPools {
    pub(crate) items: ItemPools,
    pub(crate) essences: Vec<ProductRef>,
}

impl RunPools {
    /// Builds the pools from the active pack slugs. Their order does not matter.
    ///
    /// The game fills a run with fewer than eight chosen packs up to eight, so
    /// pass the final packs.
    pub fn new(catalog: &ShopCatalog, packs: &[&str], duos: bool) -> Result<Self, ShopError> {
        let pools = &catalog.pools;
        if let Some(unknown) = packs
            .iter()
            .find(|pack| pools.packs.iter().all(|known| known.pack != **pack))
        {
            return Err(ShopError::UnknownPack((*unknown).to_owned()));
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
            if !packs.contains(&pack.pack.as_str()) {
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

    /// Adds another copy of an item, which raises its chance.
    ///
    /// Deep Freeze and some encounters do this. That the copy goes to the end of
    /// the pool is not confirmed by a recorded shop.
    pub fn add_copy(&mut self, catalog: &ShopCatalog, item: &str) -> Result<(), ShopError> {
        let product = ProductRef::item(item);
        let rarity = catalog.product(&product)?.rarity.as_deref();
        let index = SHOP_RARITIES
            .iter()
            .position(|name| Some(*name) == rarity)
            .ok_or_else(|| ShopError::UnknownProduct(product.clone()))?;
        self.items[index].push(product);
        Ok(())
    }

    /// Items in Common, Rare, Epic, Legendary order, each list in pool order with
    /// every duplicate. Presents and chests draw from the same lists.
    pub fn items(&self) -> &[Vec<ProductRef>; 4] {
        &self.items
    }
}
