use oakentower_catalog::CatalogError;
use oakentower_rewards::OpenError;
use oakentower_shop::ShopError;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Stable name of a problem. Consumers match on it, never on the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Broken JSON, a missing or unknown field, or a value of the wrong type.
    InvalidInput,
    /// A number is outside of the range the message names.
    OutOfRange,
    /// The catalog bundle is broken or incomplete.
    InvalidCatalog,
    /// The saved state or the catalog belongs to another game version.
    UnsupportedGameVersion,
    /// The saved state has a layout this build does not know.
    UnsupportedSchema,
    /// The saved state belongs to another module.
    WrongModule,
    InvalidRandomState,
    /// A saved state contradicts itself.
    InvalidState,
    UnknownProduct,
    UnknownPack,
    DuplicatePack,
    /// The item has a rarity that shops, presents and chests do not use.
    NoShopPool,
    /// No chest or present has this ID.
    UnknownContainer,
    /// The chest is sold, not opened.
    NotOpenable,
    /// The setup leaves fewer rewards than the container offers.
    PoolTooSmall,
    /// A Lucky Shop has nothing to offer, e.g. owned items without any item.
    EmptyPool,
    NoSuchOffer,
    NotEnoughGold,
    /// No slot has this kind.
    UnknownSlot,
    UnknownPerk,
    UnknownEncounter,
    /// No item has this Type.
    UnknownType,
    UnknownQuirk,
    /// Two items of a tower have the same ID.
    DuplicateItemId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    /// English text for developers. It can change at any time.
    pub message: String,
}

impl ApiError {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<CatalogError> for ApiError {
    fn from(err: CatalogError) -> Self {
        let code = match err {
            CatalogError::VersionMismatch { .. } => ErrorCode::UnsupportedGameVersion,
            _ => ErrorCode::InvalidCatalog,
        };
        Self::new(code, err.to_string())
    }
}

impl From<ShopError> for ApiError {
    fn from(err: ShopError) -> Self {
        let code = match err {
            ShopError::UnknownProduct(_) => ErrorCode::UnknownProduct,
            ShopError::UnknownLuckyShop(_) => ErrorCode::InvalidCatalog,
            ShopError::EmptyPool(_) => ErrorCode::EmptyPool,
        };
        Self::new(code, err.to_string())
    }
}

impl From<OpenError> for ApiError {
    fn from(err: OpenError) -> Self {
        let code = match err {
            OpenError::PoolTooSmall { .. } => ErrorCode::PoolTooSmall,
            OpenError::UnknownRarity(_) => ErrorCode::InvalidCatalog,
            OpenError::NotOpenable(_) => ErrorCode::NotOpenable,
            OpenError::InvalidOffer { .. } => ErrorCode::NoSuchOffer,
        };
        Self::new(code, err.to_string())
    }
}

/// Checks a number against an inclusive range.
pub(crate) fn in_range<T: PartialOrd + fmt::Display>(
    name: &str,
    value: T,
    min: T,
    max: T,
) -> Result<(), ApiError> {
    if value >= min && value <= max {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::OutOfRange,
        format!("{name} must be from {min} to {max}, got {value}"),
    ))
}
