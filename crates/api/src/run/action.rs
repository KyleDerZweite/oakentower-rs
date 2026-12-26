use crate::error::{MAX_AMOUNT, in_range};
use crate::mirror::{mirror_enum, mirror_stats};
use crate::{ApiError, RandomState};
use oakentower_combat::{PermanentGain, SideSummary};
use oakentower_environment::{Action, Target};
use oakentower_run::{FightResult, RunAction as Step};
use serde::{Deserialize, Serialize};

mirror_enum! {
    /// Prize of Nicholas' wheel. The chance of each one is not known.
    WheelPrize = oakentower_environment::WheelPrize {
        /// Two Leftover Packages.
        LeftoverPackages,
        PotionOfAppearance,
        Ink,
        /// Two Time Tonics.
        TimeTonics,
        /// 20 gold.
        Gold,
        SpecialPresent,
        Jungleblood,
        /// 10 damage for every owned item.
        Damage,
        RainbowPotion,
        /// An avatar for the profile, which changes nothing in the run.
        Avatar,
        /// 3 multicast for a random owned item, if the profile already has the avatar.
        Multicast,
    }
}

mirror_stats! {
    /// Permanent stats an item gained in a fight. A negative cooldown is a faster item.
    FightStats = oakentower_combat::PermanentStats {
        cooldown, damage, crit, shield, heal, bleed, burn, poison, shock, multicast,
    }
}

/// What a potion or candy is used on. Without it, on the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum UseTarget {
    Item { id: u64 },
    Slot { slot: u8 },
}

/// One step of a run. `offer` is the index of an offer, `item` and `product` are IDs of owned
/// ones, and `choice`, `encounter` and `option` count from 0.
// Braces, because serde accepts unknown fields next to a plain variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunAction {
    ChooseOption {
        encounter: usize,
        option: usize,
        /// ID of an owned item, for an option that needs one.
        #[serde(default)]
        target: Option<u64>,
    },
    ChooseBlessing {
        choice: usize,
    },
    /// Takes one offer of the oldest reward.
    TakeReward {
        choice: usize,
    },
    TakeFountain {},
    OpenPotionShop {},
    TakePotion {
        offer: u8,
    },
    LeavePotionShop {},
    /// Ends the fruit game with everything the player hit.
    FinishFruitGame {
        lemons: u16,
        limes: u16,
        bombs: u16,
    },
    /// Pays for a spin that stops at this prize.
    SpinWheel {
        prize: WheelPrize,
    },
    LeaveWheel {},
    OpenShop {},
    Reroll {},
    Buy {
        offer: u8,
    },
    SetFrozen {
        offer: u8,
        frozen: bool,
    },
    /// Takes an item offer for free, after a Value Potion or Royal Drops.
    TakeOffer {
        offer: u8,
    },
    /// Buys 4 XP.
    BuyXp {},
    /// Buys the XP that is missing for the next level.
    BuyLevel {},
    SellItem {
        item: u64,
    },
    SellProduct {
        product: u64,
    },
    /// Opens a chest or present. Its rewards wait in `pending`.
    Open {
        product: u64,
    },
    /// Uses up a potion or candy.
    Use {
        product: u64,
        #[serde(default)]
        target: Option<UseTarget>,
    },
    /// Puts an item on a slot. An item that is already there takes its old place.
    Place {
        item: u64,
        slot: u8,
    },
    /// Puts an item into the inventory.
    Store {
        item: u64,
    },
    Turn {
        item: u64,
        quarter_turns: u8,
    },
    LeaveShop {},
    /// Applies the result of the fight and starts the next day.
    SettleFight {
        result: FightOutcome,
    },
}

/// Result of a fight, from a simulation or made up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FightOutcome {
    pub won: bool,
    #[serde(default)]
    pub gains: FightGains,
    /// Random state after the fight, which draws from the stream of the run: `random` of a
    /// [`FightTrace`](crate::fight::FightTrace). If left out, for example for a made-up result, the
    /// run goes on with the state from before the fight.
    #[serde(default)]
    pub random: Option<RandomState>,
}

/// Lasting gains of the player's tower.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct FightGains {
    pub items: Vec<ItemGain>,
    pub max_hp: f64,
    pub shock_damage: f64,
    pub gold: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemGain {
    /// ID of the item in the run.
    pub item: u64,
    pub stats: FightStats,
}

impl FightOutcome {
    fn result(&self) -> Result<FightResult, ApiError> {
        let gains = &self.gains;
        for (name, value) in [
            ("max_hp", gains.max_hp),
            ("shock_damage", gains.shock_damage),
            ("gold", gains.gold),
        ] {
            in_range(name, value, 0.0, MAX_AMOUNT.into())?;
        }
        let items = gains.items.iter().map(|gain| {
            gain.stats.check()?;
            Ok(PermanentGain {
                instance_id: gain.item,
                slug: String::new(),
                delta: gain.stats.into(),
            })
        });
        Ok(FightResult {
            won: self.won,
            gains: SideSummary {
                permanent_gains: items.collect::<Result<_, ApiError>>()?,
                max_hp_gain: gains.max_hp,
                shock_damage_gain: gains.shock_damage,
                gold_gain: gains.gold,
                ..SideSummary::default()
            },
        })
    }
}

impl RunAction {
    pub(super) fn step(&self) -> Result<Step, ApiError> {
        let action = match *self {
            Self::TakeFountain {} => return Ok(Step::TakeFountain),
            Self::OpenPotionShop {} => return Ok(Step::OpenPotionShop),
            Self::LeavePotionShop {} => return Ok(Step::LeavePotionShop),
            Self::OpenShop {} => return Ok(Step::OpenShop),
            Self::Reroll {} => return Ok(Step::Reroll),
            Self::TakePotion { offer } => {
                let offer = offer.into();
                return Ok(Step::TakePotion { offer });
            }
            Self::Buy { offer } => {
                let offer = offer.into();
                return Ok(Step::Buy { offer });
            }
            Self::TakeOffer { offer } => {
                let offer = offer.into();
                return Ok(Step::TakeOffer { offer });
            }
            Self::SetFrozen { offer, frozen } => {
                let offer = offer.into();
                return Ok(Step::SetFrozen { offer, frozen });
            }
            Self::SettleFight { ref result } => return Ok(Step::SettleFight(result.result()?)),
            Self::ChooseOption {
                encounter,
                option,
                target,
            } => Action::ChooseOption {
                encounter,
                option,
                target,
            },
            Self::ChooseBlessing { choice } => Action::ChooseBlessing { choice },
            Self::TakeReward { choice } => Action::TakeReward { choice },
            Self::FinishFruitGame {
                lemons,
                limes,
                bombs,
            } => Action::FinishFruitGame {
                lemons,
                limes,
                bombs,
            },
            Self::SpinWheel { prize } => Action::SpinWheel {
                prize: prize.into(),
            },
            Self::LeaveWheel {} => Action::LeaveWheel,
            Self::BuyXp {} => Action::BuyXp,
            Self::BuyLevel {} => Action::BuyLevel,
            Self::SellItem { item } => Action::SellItem { item },
            Self::SellProduct { product } => Action::SellProduct { product },
            Self::Open { product } => Action::Open { product },
            Self::Use { product, target } => Action::Use {
                product,
                target: match target {
                    None => Target::None,
                    Some(UseTarget::Item { id }) => Target::Item(id),
                    Some(UseTarget::Slot { slot }) => Target::Slot(slot),
                },
            },
            Self::Place { item, slot } => Action::Place { item, slot },
            Self::Store { item } => Action::Store { item },
            Self::Turn {
                item,
                quarter_turns,
            } => Action::Turn {
                item,
                quarter_turns,
            },
            Self::LeaveShop {} => Action::LeaveShop,
        };
        Ok(Step::Player(action))
    }

    /// The action of the contract. `None` for the end of a fight, which is never listed.
    pub(super) fn of(step: &Step) -> Option<Self> {
        Some(match *step {
            Step::TakeFountain => Self::TakeFountain {},
            Step::OpenPotionShop => Self::OpenPotionShop {},
            Step::LeavePotionShop => Self::LeavePotionShop {},
            Step::OpenShop => Self::OpenShop {},
            Step::Reroll => Self::Reroll {},
            Step::TakePotion { offer } => Self::TakePotion { offer: offer as u8 },
            Step::Buy { offer } => Self::Buy { offer: offer as u8 },
            Step::TakeOffer { offer } => Self::TakeOffer { offer: offer as u8 },
            Step::SetFrozen { offer, frozen } => Self::SetFrozen {
                offer: offer as u8,
                frozen,
            },
            Step::SettleFight(_) => return None,
            Step::Player(action) => match action {
                Action::ChooseOption {
                    encounter,
                    option,
                    target,
                } => Self::ChooseOption {
                    encounter,
                    option,
                    target,
                },
                Action::ChooseBlessing { choice } => Self::ChooseBlessing { choice },
                Action::TakeReward { choice } => Self::TakeReward { choice },
                Action::FinishFruitGame {
                    lemons,
                    limes,
                    bombs,
                } => Self::FinishFruitGame {
                    lemons,
                    limes,
                    bombs,
                },
                Action::SpinWheel { prize } => Self::SpinWheel {
                    prize: prize.into(),
                },
                Action::LeaveWheel => Self::LeaveWheel {},
                Action::BuyXp => Self::BuyXp {},
                Action::BuyLevel => Self::BuyLevel {},
                Action::SellItem { item } => Self::SellItem { item },
                Action::SellProduct { product } => Self::SellProduct { product },
                Action::Open { product } => Self::Open { product },
                Action::Use { product, target } => Self::Use {
                    product,
                    target: match target {
                        Target::None => None,
                        Target::Item(id) => Some(UseTarget::Item { id }),
                        Target::Slot(slot) => Some(UseTarget::Slot { slot }),
                    },
                },
                Action::Place { item, slot } => Self::Place { item, slot },
                Action::Store { item } => Self::Store { item },
                Action::Turn {
                    item,
                    quarter_turns,
                } => Self::Turn {
                    item,
                    quarter_turns,
                },
                Action::LeaveShop => Self::LeaveShop {},
                Action::FinishFight { .. } => return None,
            },
        })
    }
}
