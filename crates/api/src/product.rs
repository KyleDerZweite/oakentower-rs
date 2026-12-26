use oakentower_model::ProductRef;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductKind {
    Item,
    Potion,
    Candy,
    Chest,
    Present,
    Slot,
}

/// One catalog record. The same ID can exist for several kinds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Product {
    pub kind: ProductKind,
    pub id: String,
}

impl From<&ProductRef> for Product {
    fn from(product: &ProductRef) -> Self {
        use oakentower_model::ProductKind as Kind;
        let kind = match product.kind {
            Kind::Item => ProductKind::Item,
            Kind::Potion => ProductKind::Potion,
            Kind::Candy => ProductKind::Candy,
            Kind::Chest => ProductKind::Chest,
            Kind::Present => ProductKind::Present,
            Kind::Slot => ProductKind::Slot,
        };
        Self {
            kind,
            id: product.id.clone(),
        }
    }
}

impl From<&Product> for ProductRef {
    fn from(product: &Product) -> Self {
        use oakentower_model::ProductKind as Kind;
        let kind = match product.kind {
            ProductKind::Item => Kind::Item,
            ProductKind::Potion => Kind::Potion,
            ProductKind::Candy => Kind::Candy,
            ProductKind::Chest => Kind::Chest,
            ProductKind::Present => Kind::Present,
            ProductKind::Slot => Kind::Slot,
        };
        Self::new(kind, &product.id)
    }
}
