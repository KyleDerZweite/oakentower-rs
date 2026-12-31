//! Day, level, XP, gold, training and fight-reward calculations without a run.
//!
//! This is the JSON form of [`oakentower_environment::progression::Progress`]. A
//! program that owns its own multi-day loop keeps the `state` of every response and
//! sends it back with the next `action`. The module is pure: it needs no catalog,
//! draws no random numbers and schedules no shop, encounter or fight. The full run
//! stays in [`crate::run`].
//!
//! The rules are those of `docs/internals/10_run.md`. The per-level HP table is
//! [`crate::health`]; this module applies the same formulas to a moving state.

use crate::error::in_range;
use crate::{ApiError, Request};
use oakentower_environment::RunError;
use oakentower_environment::economy::{FightRewards, Training};
use oakentower_environment::progression::Progress;
use serde::{Deserialize, Serialize};

/// Upper bound for gold, XP and totals in one state.
const MAX_AMOUNT: i64 = 1_000_000_000;
/// Max HP uses the wider bound of the health table.
const MAX_HP: i64 = 1_000_000_000_000;
const MAX_LEVEL: u16 = 200;
const MAX_DAY: u16 = 10_000;
const MAX_PAST_CAP: u16 = 10_000;

/// The economy state a custom loop advances. The names match the `player` fields of
/// a saved run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressionState {
    pub day: u16,
    pub level: u16,
    /// XP since the last level.
    pub xp: i64,
    pub gold: i64,
    /// Gold paid at the start of each day.
    pub income: i64,
    pub max_hp: i64,
    /// Levels gained in a row with at least 20000 max HP.
    #[serde(default)]
    pub levels_past_cap: u16,
    /// Added to the damage of every Shock trigger.
    #[serde(default)]
    pub shock_damage: i64,
}

impl From<&Progress> for ProgressionState {
    fn from(p: &Progress) -> Self {
        Self {
            day: p.day,
            level: p.level,
            xp: p.xp,
            gold: p.gold,
            income: p.income,
            max_hp: p.max_hp,
            levels_past_cap: p.levels_past_cap,
            shock_damage: p.shock_damage,
        }
    }
}

impl ProgressionState {
    /// Validates the JSON state and builds the calculator state.
    fn to_progress(&self) -> Result<Progress, ApiError> {
        in_range("day", self.day, 1, MAX_DAY)?;
        in_range("level", self.level, 1, MAX_LEVEL)?;
        in_range("xp", self.xp, 0, MAX_AMOUNT)?;
        in_range("gold", self.gold, 0, MAX_AMOUNT)?;
        in_range("income", self.income, 0, MAX_AMOUNT)?;
        in_range("max_hp", self.max_hp, 1, MAX_HP)?;
        in_range("levels_past_cap", self.levels_past_cap, 0, MAX_PAST_CAP)?;
        in_range("shock_damage", self.shock_damage, 0, MAX_AMOUNT)?;
        Ok(Progress {
            day: self.day,
            level: self.level,
            xp: self.xp,
            gold: self.gold,
            income: self.income,
            max_hp: self.max_hp,
            levels_past_cap: self.levels_past_cap,
            shock_damage: self.shock_damage,
        })
    }
}

/// The initial state of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRequest {}

impl Request for StartRequest {}

/// One economy step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProgressionAction {
    /// Adds XP and applies every level it reaches.
    GainXp { amount: i64 },
    /// Buys one pack of 4 XP for 4 gold.
    BuyXp,
    /// Buys the XP missing for the next level, in whole packs.
    BuyLevel,
    /// Starts the next day after a fight: pays income and grants the daily and
    /// win/loss XP.
    NextDay { won: bool },
    /// Adds the rounded economy rewards of a finished fight. The caller guarantees
    /// the fight finished; an unfinished fight is not settled.
    FightRewards {
        max_hp: f64,
        shock_damage: f64,
        gold: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    pub state: ProgressionState,
    pub action: ProgressionAction,
}

impl Request for ApplyRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StartResponse {
    pub state: ProgressionState,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApplyResponse {
    pub state: ProgressionState,
    pub report: ProgressionReport,
}

/// What the action changed. The `type` matches the request action.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProgressionReport {
    GainXp {
        /// Levels reached, in order.
        levels: Vec<u16>,
    },
    BuyXp {
        gold_spent: i64,
        xp_gained: i64,
        levels: Vec<u16>,
    },
    BuyLevel {
        gold_spent: i64,
        xp_gained: i64,
        levels: Vec<u16>,
    },
    NextDay {
        day: u16,
        income_paid: i64,
        xp_gained: i64,
        levels: Vec<u16>,
    },
    FightRewards {
        /// Rounded amounts that were added.
        max_hp: i64,
        shock_damage: i64,
        gold: i64,
    },
}

/// The state a run starts from: day 1, level 1, 0 XP, 55 gold, 45 income, 500 HP.
pub fn start(_request: &StartRequest) -> Result<StartResponse, ApiError> {
    Ok(StartResponse {
        state: (&Progress::new()).into(),
    })
}

/// Applies one economy action and returns the new state with a report.
pub fn apply(request: &ApplyRequest) -> Result<ApplyResponse, ApiError> {
    let mut progress = request.state.to_progress()?;
    let report = match request.action {
        ProgressionAction::GainXp { amount } => {
            in_range("amount", amount, 0, MAX_AMOUNT)?;
            let levels = progress
                .gain_xp(amount)
                .into_iter()
                .map(|level| level.level)
                .collect();
            ProgressionReport::GainXp { levels }
        }
        ProgressionAction::BuyXp => {
            let receipt = progress
                .buy_training(Training::XpPack)
                .map_err(|_| ApiError::from(RunError::NotEnoughGold))?;
            ProgressionReport::BuyXp {
                gold_spent: receipt.gold_spent,
                xp_gained: receipt.xp_gained,
                levels: receipt.levels.into_iter().map(|l| l.level).collect(),
            }
        }
        ProgressionAction::BuyLevel => {
            let receipt = progress
                .buy_training(Training::Level)
                .map_err(|_| ApiError::from(RunError::NotEnoughGold))?;
            ProgressionReport::BuyLevel {
                gold_spent: receipt.gold_spent,
                xp_gained: receipt.xp_gained,
                levels: receipt.levels.into_iter().map(|l| l.level).collect(),
            }
        }
        ProgressionAction::NextDay { won } => {
            let day = progress.next_day(won);
            ProgressionReport::NextDay {
                day: day.day,
                income_paid: day.income_paid,
                xp_gained: day.xp_gained,
                levels: day.levels.into_iter().map(|l| l.level).collect(),
            }
        }
        ProgressionAction::FightRewards {
            max_hp,
            shock_damage,
            gold,
        } => {
            in_range("max_hp", max_hp, 0.0, MAX_AMOUNT as f64)?;
            in_range("shock_damage", shock_damage, 0.0, MAX_AMOUNT as f64)?;
            in_range("gold", gold, 0.0, MAX_AMOUNT as f64)?;
            let rewards = FightRewards::round(max_hp, shock_damage, gold);
            progress.apply_fight_rewards(rewards);
            ProgressionReport::FightRewards {
                max_hp: rewards.max_hp,
                shock_damage: rewards.shock_damage,
                gold: rewards.gold,
            }
        }
    };
    Ok(ApplyResponse {
        state: (&progress).into(),
        report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn state() -> ProgressionState {
        (&Progress::new()).into()
    }

    #[test]
    fn start_has_the_run_constants() {
        let response = start(&StartRequest {}).unwrap();
        assert_eq!(response.state, state());
        assert_eq!(
            (
                response.state.day,
                response.state.level,
                response.state.gold,
                response.state.max_hp
            ),
            (1, 1, 55, 500)
        );
    }

    #[test]
    fn a_win_morning_pays_income_and_twelve_xp() {
        let response = apply(&ApplyRequest {
            state: state(),
            action: ProgressionAction::NextDay { won: true },
        })
        .unwrap();
        assert_eq!(response.state.day, 2);
        assert_eq!((response.state.gold, response.state.xp), (100, 12));
        assert!(matches!(
            response.report,
            ProgressionReport::NextDay {
                income_paid: 45,
                xp_gained: 12,
                ..
            }
        ));
    }

    #[test]
    fn buy_level_reaches_level_two() {
        let mut morning = state();
        morning.day = 2;
        morning.gold = 100;
        morning.xp = 12;
        let response = apply(&ApplyRequest {
            state: morning,
            action: ProgressionAction::BuyLevel,
        })
        .unwrap();
        assert_eq!(
            (
                response.state.gold,
                response.state.level,
                response.state.xp,
                response.state.income,
                response.state.max_hp
            ),
            (60, 2, 0, 50, 658)
        );
        match response.report {
            ProgressionReport::BuyLevel {
                gold_spent, levels, ..
            } => assert_eq!((gold_spent, levels), (40, vec![2])),
            other => panic!("wrong report {other:?}"),
        }
    }

    #[test]
    fn unaffordable_training_is_an_error_and_keeps_state() {
        let mut poor = state();
        poor.gold = 2;
        let err = apply(&ApplyRequest {
            state: poor.clone(),
            action: ProgressionAction::BuyXp,
        })
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::NotEnoughGold);
        // The request state is owned by the call and unchanged on error by construction.
        assert_eq!(poor.gold, 2);
    }

    #[test]
    fn fight_rewards_round_like_settlement() {
        let response = apply(&ApplyRequest {
            state: state(),
            action: ProgressionAction::FightRewards {
                max_hp: 30.4,
                shock_damage: 5.6,
                gold: 6.5,
            },
        })
        .unwrap();
        assert_eq!(
            (
                response.state.max_hp,
                response.state.shock_damage,
                response.state.gold
            ),
            (530, 6, 62)
        );
        assert_eq!(
            response.report,
            ProgressionReport::FightRewards {
                max_hp: 30,
                shock_damage: 6,
                gold: 7
            }
        );
    }

    #[test]
    fn bad_states_and_amounts_are_out_of_range() {
        let mut bad_day = state();
        bad_day.day = 0;
        assert_eq!(
            apply(&ApplyRequest {
                state: bad_day,
                action: ProgressionAction::NextDay { won: true }
            })
            .unwrap_err()
            .code,
            ErrorCode::OutOfRange
        );
        let bad_amount = apply(&ApplyRequest {
            state: state(),
            action: ProgressionAction::GainXp { amount: -1 },
        });
        assert_eq!(bad_amount.unwrap_err().code, ErrorCode::OutOfRange);
    }

    #[test]
    fn json_round_trips_the_request() {
        let request = ApplyRequest {
            state: state(),
            action: ProgressionAction::NextDay { won: false },
        };
        let text = serde_json::to_string(&request).unwrap();
        let parsed: ApplyRequest = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, request);
    }
}
