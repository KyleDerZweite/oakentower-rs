use crate::error::CatalogError;
use crate::loader::Catalog;
use oakentower_model::{ProductKind, ProductRef};
use serde_json::Value;
use std::collections::BTreeMap;

/// Shop view of an item, potion, candy or present: what it is and what it costs.
#[derive(Debug, Clone, PartialEq)]
pub struct ProductDef {
    pub product: ProductRef,
    pub display_name: String,
    /// Base price in gold without stars or sales.
    pub price: f64,
    /// Item rarity, e.g. `Common`. `None` for everything else.
    pub rarity: Option<String>,
    /// Potion class, e.g. `Essence`. `None` for everything else.
    pub class: Option<String>,
    pub packs: Vec<String>,
    /// How the product can be obtained, e.g. `shop_pool`. `None` if the record does not say.
    pub availability: Option<String>,
}

/// Everything with a price, across the catalog collections.
#[derive(Debug, Clone, Default)]
pub struct TypedProductCatalog {
    products: BTreeMap<ProductRef, ProductDef>,
}

impl TypedProductCatalog {
    pub fn from_catalog(catalog: &Catalog) -> Result<Self, CatalogError> {
        let mut products = BTreeMap::new();
        for kind in [
            ProductKind::Item,
            ProductKind::Potion,
            ProductKind::Candy,
            ProductKind::Present,
        ] {
            let group = kind.collection();
            let records = catalog
                .collection(group)
                .ok_or_else(|| CatalogError::missing_collection(group))?;
            for (id, value) in records {
                let product = ProductRef::new(kind, id);
                let def = parse_product(product.clone(), value)
                    .map_err(|msg| CatalogError::invalid_record(product.to_string(), msg))?;
                products.insert(product, def);
            }
        }
        Ok(Self { products })
    }

    pub fn load_default() -> Result<Self, CatalogError> {
        Self::from_catalog(&Catalog::load_default()?)
    }

    pub fn get(&self, product: &ProductRef) -> Option<&ProductDef> {
        self.products.get(product)
    }

    /// All products, sorted by collection and slug. This is not the order of any game pool.
    pub fn iter(&self) -> impl Iterator<Item = &ProductDef> {
        self.products.values()
    }

    pub fn len(&self) -> usize {
        self.products.len()
    }

    pub fn is_empty(&self) -> bool {
        self.products.is_empty()
    }
}

/// Reads a reference like `potions/gold_vial`.
pub(crate) fn parse_product_ref(text: &str) -> Result<ProductRef, String> {
    let (collection, id) = text
        .split_once('/')
        .ok_or_else(|| format!("invalid product '{text}'"))?;
    [
        ProductKind::Item,
        ProductKind::Potion,
        ProductKind::Candy,
        ProductKind::Present,
    ]
    .into_iter()
    .find(|kind| kind.collection() == collection)
    .map(|kind| ProductRef::new(kind, id))
    .ok_or_else(|| format!("invalid product '{text}'"))
}

fn parse_product(product: ProductRef, value: &Value) -> Result<ProductDef, String> {
    let text = |field: &str| value[field].as_str().map(ToOwned::to_owned);
    let price = match product.kind {
        ProductKind::Item => &value["star_stats"]["0"]["cost"],
        ProductKind::Present => &value["price"],
        _ => &value["cost"],
    };
    // Items that are never sold have no cost.
    let price = match price {
        Value::Null if product.kind == ProductKind::Item => 0.0,
        other => other.as_f64().ok_or("missing price")?,
    };
    if !price.is_finite() || price < 0.0 {
        return Err(format!("invalid price {price}"));
    }
    let packs = match &value["packs"] {
        Value::Null => Vec::new(),
        packs => packs
            .as_array()
            .and_then(|list| {
                list.iter()
                    .map(|pack| pack.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .ok_or("packs must be an array of strings")?,
    };
    Ok(ProductDef {
        display_name: text("display_name").ok_or("missing display_name")?,
        price,
        rarity: text("rarity"),
        class: text("consumable_class"),
        packs,
        availability: text("availability"),
        product,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn products_cover_every_priced_collection() {
        let products = TypedProductCatalog::load_default().expect("load products");

        let goblet = products.get(&ProductRef::item("goblet")).unwrap();
        assert_eq!(goblet.price, 20.0);
        assert_eq!(goblet.rarity.as_deref(), Some("Rare"));
        assert_eq!(goblet.availability.as_deref(), Some("shop_pool"));

        let vial = products.get(&ProductRef::potion("gold_vial")).unwrap();
        assert_eq!((vial.price, vial.class.as_deref()), (5.0, Some("Vial")));

        let present = ProductRef::new(ProductKind::Present, "blue_present");
        assert_eq!(products.get(&present).unwrap().price, 30.0);
        let candy = ProductRef::new(ProductKind::Candy, "candy_caramel");
        assert_eq!(products.get(&candy).unwrap().price, 10.0);
        // The same slug in another collection is a different product.
        assert!(products.get(&ProductRef::potion("goblet")).is_none());
    }
}
