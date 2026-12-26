use oakentower_build::{DecodeError, ExportError};
use oakentower_catalog::CatalogError;
use oakentower_environment::RunError;
use oakentower_rewards::OpenError;
use oakentower_run::StepError;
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
    /// A Lucky Shop has nothing to offer. The one that sells owned items needs an item in `owned`.
    EmptyPool,
    NoSuchOffer,
    NotEnoughGold,
    UnknownPerk,
    UnknownEncounter,
    /// The player does not own an item or product with this ID.
    UnknownItem,
    /// The action does not fit to the current phase of the run.
    WrongPhase,
    /// Slots count from 0 to 5.
    NoSuchSlot,
    /// This option, blessing, reward or side event is not offered.
    NoSuchOption,
    /// The effect needs an owned item as target.
    TargetNeeded,
    /// The effect does nothing for this target.
    InvalidTarget,
    NotUsable,
    NotSellable,
    /// The item is locked or cannot be turned.
    Locked,
    /// Something else waits for the player first.
    PendingEffects,
    /// Nothing waits that this action resolves.
    NothingPending,
    ShopClosed,
    ShopOpen,
    /// The shop state does not continue the shop of this run.
    ShopMismatch,
    /// No slot has this kind.
    UnknownSlot,
    /// No item has this Type.
    UnknownType,
    UnknownQuirk,
    /// Two items of a tower have the same ID.
    DuplicateItemId,
    /// The text does not have the form of a build code.
    NotABuildCode,
    /// The build code is incomplete or was changed.
    DamagedBuildCode,
    BuildCodeTooLarge,
    /// The build code has an item that this version does not know.
    UnknownBuildItem,
    /// The build code lacks a field without which there is no tower.
    MissingBuildField,
    /// A field of a build code has or would get a value that no build can have.
    UnsupportedBuildValue,
    /// Build codes have no name for this item, slot, choice or Type.
    NoBuildName,
    /// Midas' Goblet needs the blessing that creates it among the `encounters`.
    MissingBlessing,
    /// Build codes store one choice per day. This one has no day or shares it.
    UnclearDay,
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

impl From<RunError> for ApiError {
    fn from(err: RunError) -> Self {
        let code = match err {
            RunError::Open(err) => return err.into(),
            RunError::WrongPhase => ErrorCode::WrongPhase,
            RunError::NotEnoughGold => ErrorCode::NotEnoughGold,
            RunError::UnknownItem(_) => ErrorCode::UnknownItem,
            RunError::UnknownRecord(_) => ErrorCode::UnknownProduct,
            RunError::NoSuchSlot => ErrorCode::NoSuchSlot,
            RunError::NoSuchOption => ErrorCode::NoSuchOption,
            RunError::TargetNeeded => ErrorCode::TargetNeeded,
            RunError::InvalidTarget => ErrorCode::InvalidTarget,
            RunError::NotUsable => ErrorCode::NotUsable,
            RunError::NotSellable => ErrorCode::NotSellable,
            RunError::Locked => ErrorCode::Locked,
            RunError::PendingEffects => ErrorCode::PendingEffects,
            RunError::Merge(_) => ErrorCode::InvalidState,
        };
        Self::new(code, err.to_string())
    }
}

impl From<StepError> for ApiError {
    fn from(err: StepError) -> Self {
        let code = match err {
            StepError::Run(err) => return err.into(),
            StepError::Shop(err) => return err.into(),
            StepError::ShopClosed => ErrorCode::ShopClosed,
            StepError::ShopOpen => ErrorCode::ShopOpen,
            StepError::NoSuchOffer => ErrorCode::NoSuchOffer,
            StepError::NothingPending => ErrorCode::NothingPending,
        };
        Self::new(code, err.to_string())
    }
}

impl From<DecodeError> for ApiError {
    fn from(err: DecodeError) -> Self {
        let code = match err {
            DecodeError::NotACode => ErrorCode::NotABuildCode,
            DecodeError::Damaged => ErrorCode::DamagedBuildCode,
            DecodeError::TooLarge => ErrorCode::BuildCodeTooLarge,
            DecodeError::UnknownItem { .. } => ErrorCode::UnknownBuildItem,
            DecodeError::MissingField { .. } => ErrorCode::MissingBuildField,
            DecodeError::UnsupportedValue { .. } => ErrorCode::UnsupportedBuildValue,
        };
        Self::new(code, err.to_string())
    }
}

impl From<ExportError> for ApiError {
    fn from(err: ExportError) -> Self {
        let code = match err {
            ExportError::NoName { .. } => ErrorCode::NoBuildName,
            ExportError::MissingBlessing => ErrorCode::MissingBlessing,
            ExportError::InvalidValue { .. } | ExportError::SharedSlot { .. } => {
                ErrorCode::UnsupportedBuildValue
            }
            ExportError::UnclearDay { .. } => ErrorCode::UnclearDay,
        };
        Self::new(code, err.to_string())
    }
}

/// Upper limit for gold, prices and counters. Far above any game, and safe to add to.
pub(crate) const MAX_AMOUNT: u32 = 1_000_000_000;

pub(crate) fn invalid_state(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidState, message)
}

/// Checks a stat or a change of one, which can be negative.
pub(crate) fn amount(name: &str, value: f64) -> Result<(), ApiError> {
    in_range(name, value, -f64::from(MAX_AMOUNT), MAX_AMOUNT.into())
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
