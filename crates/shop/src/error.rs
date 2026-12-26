use oakentower_model::ProductRef;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShopError {
    UnknownPack(String),
    UnknownProduct(ProductRef),
    UnknownLuckyShop(u8),
    /// The Lucky Shop has nothing to offer, e.g. owned items without any item.
    EmptyPool(&'static str),
    /// The rule of the game is not known, so no result is guessed.
    UnknownRule(&'static str),
}

impl fmt::Display for ShopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPack(pack) => write!(f, "unknown pack '{pack}'"),
            Self::UnknownProduct(product) => write!(f, "unknown product '{product}'"),
            Self::UnknownLuckyShop(number) => write!(f, "unknown Lucky Shop {number}"),
            Self::EmptyPool(pool) => write!(f, "no products in {pool}"),
            Self::UnknownRule(rule) => write!(f, "unknown rule: {rule}"),
        }
    }
}

impl std::error::Error for ShopError {}
