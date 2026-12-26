use oakentower_model::ProductRef;
use std::fmt;

/// Pool of the Lucky Shop that sells what the player owns.
pub(crate) const OWNED_ITEMS: &str = "owned items";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShopError {
    UnknownProduct(ProductRef),
    UnknownLuckyShop(u8),
    /// The Lucky Shop has nothing to offer, e.g. owned items without any item.
    EmptyPool(&'static str),
}

impl fmt::Display for ShopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownProduct(product) => write!(f, "unknown product '{product}'"),
            Self::UnknownLuckyShop(number) => write!(f, "unknown Lucky Shop {number}"),
            Self::EmptyPool(OWNED_ITEMS) => f.write_str(
                "this Lucky Shop sells owned items and the player has none, add an owned item",
            ),
            Self::EmptyPool(pool) => write!(f, "no products in {pool}"),
        }
    }
}

impl std::error::Error for ShopError {}
