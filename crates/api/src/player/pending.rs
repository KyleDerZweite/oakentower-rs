//! What the player does next, and what waits for a choice.

use super::StatChange;
use super::items::gainable;
use crate::error::{MAX_AMOUNT, in_range};
use crate::mirror::mirror_enum;
use crate::{ApiError, ErrorCode, Product};
use oakentower_environment as sim;
use oakentower_environment::Rules;
use serde::{Deserialize, Serialize};

mirror_enum! {
    /// How a run ended.
    Outcome = oakentower_environment::RunOutcome {
        Won,
        Lost,
        /// Last day of an endless run.
        DayLimit,
    }
}

// Braces, because serde accepts unknown fields next to a plain variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Phase {
    /// The player chooses an option of one of these encounters.
    Encounter {
        offered: Vec<String>,
    },
    /// The player chooses one of these blessings, given by their index in the catalog.
    Blessing {
        offered: Vec<usize>,
    },
    /// The shop of the day can be opened and used.
    Shop {},
    Fight {},
    Over {
        outcome: Outcome,
    },
}

impl From<&sim::Phase> for Phase {
    fn from(phase: &sim::Phase) -> Self {
        match phase {
            sim::Phase::Encounter { offered } => Self::Encounter {
                offered: offered.clone(),
            },
            sim::Phase::Blessing { offered } => Self::Blessing {
                offered: offered.clone(),
            },
            sim::Phase::Shop => Self::Shop {},
            sim::Phase::Fight => Self::Fight {},
            sim::Phase::Over(outcome) => Self::Over {
                outcome: (*outcome).into(),
            },
        }
    }
}

impl Phase {
    pub(crate) fn restore(&self, rules: &Rules) -> Result<sim::Phase, ApiError> {
        Ok(match self {
            Self::Encounter { offered } => {
                let unknown = |id: &&String| rules.encounters.get(id).is_none();
                if let Some(id) = offered.iter().find(unknown) {
                    return Err(unknown_encounter(id));
                }
                sim::Phase::Encounter {
                    offered: offered.clone(),
                }
            }
            Self::Blessing { offered } => sim::Phase::Blessing {
                offered: offered.clone(),
            },
            Self::Shop {} => sim::Phase::Shop,
            Self::Fight {} => sim::Phase::Fight,
            Self::Over { outcome } => sim::Phase::Over((*outcome).into()),
        })
    }
}

pub(crate) fn unknown_encounter(id: &str) -> ApiError {
    ApiError::new(
        ErrorCode::UnknownEncounter,
        format!("unknown encounter '{id}'"),
    )
}

/// Rewards on display. The player takes one of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reward {
    /// From left to right.
    pub offers: Vec<Product>,
    /// Added to the chosen item.
    #[serde(default)]
    pub stats: StatChange,
    /// The chosen item stays locked.
    #[serde(default)]
    pub locked: bool,
    /// The chosen item also joins the Epic pool.
    #[serde(default)]
    pub joins_pool: bool,
}

/// Something that waits for a choice or the shop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Pending {
    Reward {
        reward: Reward,
    },
    /// A shop with seven potions. With `steal`, one is free and nothing is for sale.
    PotionShop {
        steal: bool,
    },
    /// The player takes this many copies of an item offer for free.
    TakeOffer {
        copies: u8,
    },
    /// The player takes this product for free and cannot refuse it.
    Fountain {
        product: Product,
    },
    FruitGame {},
    /// The next spin costs this much gold.
    PrizeWheel {
        price: i64,
    },
}

impl From<&sim::Pending> for Pending {
    fn from(pending: &sim::Pending) -> Self {
        match pending {
            sim::Pending::Reward(reward) => Self::Reward {
                reward: Reward {
                    offers: reward.offers.iter().map(Product::from).collect(),
                    stats: reward.stats.into(),
                    locked: reward.locked,
                    joins_pool: reward.joins_pool,
                },
            },
            sim::Pending::PotionShop { steal } => Self::PotionShop { steal: *steal },
            sim::Pending::TakeOffer { copies } => Self::TakeOffer { copies: *copies },
            sim::Pending::Fountain(product) => Self::Fountain {
                product: product.into(),
            },
            sim::Pending::FruitGame => Self::FruitGame {},
            sim::Pending::PrizeWheel { price } => Self::PrizeWheel { price: *price },
        }
    }
}

impl Pending {
    pub(super) fn restore(&self, rules: &Rules) -> Result<sim::Pending, ApiError> {
        Ok(match self {
            Self::Reward { reward } => {
                reward.stats.check()?;
                in_range("number of rewards", reward.offers.len(), 1, 100)?;
                let offers = reward.offers.iter();
                let offers = offers.map(|product| gainable(product, rules));
                sim::Pending::Reward(sim::Reward {
                    offers: offers.collect::<Result<_, _>>()?,
                    stats: reward.stats.into(),
                    locked: reward.locked,
                    joins_pool: reward.joins_pool,
                })
            }
            Self::PotionShop { steal } => sim::Pending::PotionShop { steal: *steal },
            Self::TakeOffer { copies } => {
                in_range("copies", *copies, 1, 10)?;
                sim::Pending::TakeOffer { copies: *copies }
            }
            Self::Fountain { product } => sim::Pending::Fountain(gainable(product, rules)?),
            Self::FruitGame {} => sim::Pending::FruitGame,
            Self::PrizeWheel { price } => {
                in_range("price", *price, 0, MAX_AMOUNT.into())?;
                sim::Pending::PrizeWheel { price: *price }
            }
        })
    }
}
