//! XP, income and max HP per level. Needs no catalog and no randomness.

use crate::error::in_range;
use crate::rules::{RuleInfo, assumed, confirmed};
use crate::{ApiError, Request};
use oakentower_environment::economy;
use serde::{Deserialize, Serialize};

const MAX_LEVEL: u16 = 200;
/// Keeps all results exact in JavaScript.
const MAX_HP: i64 = 1_000_000_000_000;

/// Evidence for these rules: `docs/internals/10_run.md`.
const RULES: &[RuleInfo] = &[
    confirmed("XP for the next level"),
    confirmed("income at level 1 and for each level"),
    confirmed("max HP gained with levels 2 to 14, also past 20000 max HP"),
    confirmed("the order of levels and rewards changes the max HP"),
    assumed("max HP gained from level 15 on"),
    assumed("the lower limit of 1200 max HP per level past 20000"),
];

/// A change of the max HP by a potion, an encounter, a perk and so on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum HpReward {
    Add {
        /// Level at which the player gets it, before the next level.
        level: u16,
        amount: i64,
    },
    /// A share of the max HP at that moment.
    Percent { level: u16, percent: i32 },
}

impl HpReward {
    fn level(self) -> u16 {
        match self {
            Self::Add { level, .. } | Self::Percent { level, .. } => level,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthRequest {
    /// Max HP at level 1. A normal run starts with 500.
    pub start_max_hp: i64,
    /// Last level of the table.
    pub to_level: u16,
    /// Rewards of the same level apply in this order.
    #[serde(default)]
    pub rewards: Vec<HpReward>,
}

impl Request for HealthRequest {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct HealthLevel {
    pub level: u16,
    /// XP from the start of this level to the next one.
    pub xp_to_next: i64,
    /// XP from the start of level 1 to the start of this level.
    pub total_xp: i64,
    /// Gold per day, without other sources of income.
    pub income: i64,
    /// Max HP the level itself gave.
    pub level_gain: i64,
    /// Max HP the rewards at this level gave.
    pub reward_gain: i64,
    /// Max HP after the level and its rewards.
    pub max_hp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthTable {
    pub levels: Vec<HealthLevel>,
}

pub fn rules() -> &'static [RuleInfo] {
    RULES
}

/// One row per level from 1 on.
pub fn table(request: &HealthRequest) -> Result<HealthTable, ApiError> {
    in_range("start_max_hp", request.start_max_hp, 1, MAX_HP)?;
    in_range("to_level", request.to_level, 1, MAX_LEVEL)?;
    for reward in &request.rewards {
        in_range("level of a reward", reward.level(), 1, request.to_level)?;
        if let HpReward::Add { amount, .. } = reward {
            in_range("amount of a reward", *amount, -MAX_HP, MAX_HP)?;
        }
    }

    let mut levels = Vec::with_capacity(request.to_level.into());
    let mut max_hp = request.start_max_hp;
    let mut levels_past_cap = 0;
    let mut total_xp = 0;
    for level in 1..=request.to_level {
        let before = max_hp;
        if level > 1 {
            total_xp += economy::xp_for_next_level(level - 1);
            (max_hp, levels_past_cap) = economy::level_up_max_hp(max_hp, level, levels_past_cap);
        }
        let reached = max_hp;
        for reward in request.rewards.iter().filter(|r| r.level() == level) {
            max_hp = match reward {
                HpReward::Add { amount, .. } => max_hp + amount,
                HpReward::Percent { percent, .. } => {
                    economy::change_max_hp_by_percent(max_hp, *percent)
                }
            };
            in_range("max HP after a reward", max_hp, 1, MAX_HP)?;
        }
        levels.push(HealthLevel {
            level,
            xp_to_next: economy::xp_for_next_level(level),
            total_xp,
            income: economy::START_INCOME + economy::INCOME_PER_LEVEL * i64::from(level - 1),
            level_gain: reached - before,
            reward_gain: max_hp - reached,
            max_hp,
        });
    }
    Ok(HealthTable { levels })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn request(to_level: u16, rewards: Vec<HpReward>) -> HealthRequest {
        HealthRequest {
            start_max_hp: 500,
            to_level,
            rewards,
        }
    }

    #[test]
    fn the_order_of_levels_and_rewards_matters() {
        let healing_touch = |level| HpReward::Percent { level, percent: 85 };
        let last = |level| {
            let table = table(&request(3, vec![healing_touch(level)])).unwrap();
            table.levels[2].max_hp
        };
        assert_eq!((last(2), last(3)), (1638, 1695));
    }

    #[test]
    fn rewards_of_a_level_apply_in_the_given_order() {
        let add = HpReward::Add {
            level: 1,
            amount: 100,
        };
        let double = HpReward::Percent {
            level: 1,
            percent: 100,
        };
        let hp = |rewards| table(&request(1, rewards)).unwrap().levels[0].max_hp;
        assert_eq!(hp(vec![add, double]), 1200);
        assert_eq!(hp(vec![double, add]), 1100);
    }

    #[test]
    fn rows_add_up() {
        let rewards = vec![HpReward::Add {
            level: 4,
            amount: 15_000,
        }];
        let table = table(&request(30, rewards)).unwrap();
        assert_eq!((table.levels[0].income, table.levels[1].income), (45, 50));
        for pair in table.levels.windows(2) {
            let (row, next) = (pair[0], pair[1]);
            assert_eq!(next.total_xp, row.total_xp + row.xp_to_next);
            assert_eq!(next.max_hp, row.max_hp + next.level_gain + next.reward_gain);
        }
    }

    #[test]
    fn impossible_values_are_out_of_range() {
        let kill = HpReward::Percent {
            level: 1,
            percent: -100,
        };
        let late = HpReward::Add {
            level: 5,
            amount: 1,
        };
        for bad in [
            request(0, vec![]),
            request(201, vec![]),
            request(4, vec![late]),
            request(4, vec![kill]),
            HealthRequest {
                start_max_hp: 0,
                ..request(4, vec![])
            },
        ] {
            assert_eq!(table(&bad).unwrap_err().code, ErrorCode::OutOfRange);
        }
    }
}
