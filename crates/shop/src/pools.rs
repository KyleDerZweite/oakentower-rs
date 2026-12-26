use crate::ShopError;
use oakentower_catalog::{
    Catalog, CatalogError, ProductDef, TypedLuckyShops, TypedProductCatalog, TypedShopPools,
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
