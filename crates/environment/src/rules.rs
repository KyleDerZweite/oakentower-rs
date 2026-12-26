use oakentower_catalog::{
    Catalog, CatalogError, TypedChestCatalog, TypedEncounterCatalog, TypedItemCatalog,
    TypedPerkCatalog, TypedPresentCatalog, TypedProductCatalog, TypedShopPools,
};

/// Catalog records the rules of a run read.
#[derive(Debug, Clone)]
pub struct Rules {
    pub items: TypedItemCatalog,
    pub products: TypedProductCatalog,
    pub chests: TypedChestCatalog,
    pub presents: TypedPresentCatalog,
    pub encounters: TypedEncounterCatalog,
    pub perks: TypedPerkCatalog,
    pub shop_pools: TypedShopPools,
}

impl Rules {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        Ok(Self {
            items: TypedItemCatalog::from_catalog(catalog)?,
            products: TypedProductCatalog::from_catalog(catalog)?,
            chests: TypedChestCatalog::from_catalog(catalog)?,
            presents: TypedPresentCatalog::from_catalog(catalog)?,
            encounters: TypedEncounterCatalog::from_catalog(catalog)?,
            perks: TypedPerkCatalog::from_catalog(catalog)?,
            shop_pools: TypedShopPools::from_catalog(catalog)?,
        })
    }
}
