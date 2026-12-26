use oakentower_catalog::{
    Catalog, CatalogError, TypedEncounterCatalog, TypedItemCatalog, TypedPerkCatalog,
    TypedProductCatalog,
};

/// Catalog records the rules of a run read.
#[derive(Debug, Clone)]
pub struct Rules {
    pub items: TypedItemCatalog,
    pub products: TypedProductCatalog,
    pub encounters: TypedEncounterCatalog,
    pub perks: TypedPerkCatalog,
}

impl Rules {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        Ok(Self {
            items: TypedItemCatalog::from_catalog(catalog)?,
            products: TypedProductCatalog::from_catalog(catalog)?,
            encounters: TypedEncounterCatalog::from_catalog(catalog)?,
            perks: TypedPerkCatalog::from_catalog(catalog)?,
        })
    }
}
