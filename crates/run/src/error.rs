use std::fmt;

use oakentower_combat::SetupError;
use oakentower_environment::RunError;
use oakentower_shop::ShopError;

/// Why an action was not possible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    Run(RunError),
    /// The shop could not be created, e.g. because one of its rules is not known.
    Shop(ShopError),
    /// The shop of the day is not open yet.
    ShopClosed,
    /// The shop of the day is already open.
    ShopOpen,
    /// The offer is gone or never existed.
    NoSuchOffer,
    /// Nothing waits that this action resolves.
    NothingPending,
}

impl From<RunError> for StepError {
    fn from(err: RunError) -> Self {
        Self::Run(err)
    }
}

impl From<ShopError> for StepError {
    fn from(err: ShopError) -> Self {
        Self::Shop(err)
    }
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run(err) => err.fmt(f),
            Self::Shop(err) => err.fmt(f),
            Self::ShopClosed => f.write_str("open the shop first"),
            Self::ShopOpen => f.write_str("the shop is already open"),
            Self::NoSuchOffer => f.write_str("the shop has no such offer"),
            Self::NothingPending => f.write_str("nothing waits for this action"),
        }
    }
}

impl std::error::Error for StepError {}

/// Why a fight has no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FightError {
    /// The run is not in its fight phase.
    WrongPhase,
    Setup(SetupError),
    /// Both towers still stand after the tick limit of the configuration.
    NoWinner,
}

impl From<SetupError> for FightError {
    fn from(err: SetupError) -> Self {
        Self::Setup(err)
    }
}

impl fmt::Display for FightError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongPhase => f.write_str("the run is not in a fight"),
            Self::Setup(err) => err.fmt(f),
            Self::NoWinner => f.write_str("the fight has no winner within the tick limit"),
        }
    }
}

impl std::error::Error for FightError {}
