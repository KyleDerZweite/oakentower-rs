//! The economy of a run without the run loop.
//!
//! [`Progress`] holds the day, level, XP, gold, income, max HP and fight-reward
//! totals that a program with its own multi-day loop advances. It has no items,
//! perks, encounters, shop, pending choices or randomness. Every number follows
//! the same [`economy`] functions as a full [`RunState`](crate::RunState),
//! so a custom loop and the run cannot drift apart on these rules.
//!
//! The type covers only the fixed economy. The full run additionally schedules
//! encounters, perks, items, slots and the shop, and splits the new-day XP around
//! them. That ordering stays in `oakentower-run`.

use crate::economy::{self, FightRewards, NotEnoughGold, Training};

/// The economy numbers of a run between two days.
///
/// All fields are plain integers, like the player fields of a saved run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// Current day, starting at 1.
    pub day: u16,
    /// Current level, starting at 1.
    pub level: u16,
    /// XP since the last level.
    pub xp: i64,
    pub gold: i64,
    /// Gold paid at the start of each day.
    pub income: i64,
    pub max_hp: i64,
    /// Levels gained in a row with at least 20000 max HP.
    pub levels_past_cap: u16,
    /// Added to the damage of every Shock trigger.
    pub shock_damage: i64,
}

impl Default for Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// One level reached by adding XP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelUp {
    pub level: u16,
    /// Max HP after this level and its soft-cap falloff.
    pub max_hp: i64,
    pub levels_past_cap: u16,
}

/// Result of a training purchase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingReceipt {
    /// Gold paid, equal to the XP granted.
    pub gold_spent: i64,
    pub xp_gained: i64,
    /// Levels the purchase reached, in order.
    pub levels: Vec<LevelUp>,
}

/// Result of the fixed economy of a new day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayReport {
    /// The new day.
    pub day: u16,
    /// Income paid before the morning XP.
    pub income_paid: i64,
    /// Daily XP plus the XP for the previous fight.
    pub xp_gained: i64,
    /// Levels the morning XP reached, in order.
    pub levels: Vec<LevelUp>,
}

impl Progress {
    /// A new run: day 1, level 1, 0 XP, 55 gold, 45 income and 500 max HP.
    pub fn new() -> Self {
        Self {
            day: 1,
            level: 1,
            xp: 0,
            gold: economy::START_GOLD,
            income: economy::START_INCOME,
            max_hp: economy::START_MAX_HP,
            levels_past_cap: 0,
            shock_damage: 0,
        }
    }

    /// Adds XP and applies every level it reaches. Returns the new levels in order.
    pub fn gain_xp(&mut self, amount: i64) -> Vec<LevelUp> {
        self.xp += amount;
        let mut reached = Vec::new();
        while let Some(level) =
            economy::level_up_once(&mut self.level, &mut self.xp, &mut self.income)
        {
            let (max_hp, levels_past_cap) =
                economy::level_up_max_hp(self.max_hp, level, self.levels_past_cap);
            self.max_hp = max_hp;
            self.levels_past_cap = levels_past_cap;
            reached.push(LevelUp {
                level,
                max_hp: self.max_hp,
                levels_past_cap: self.levels_past_cap,
            });
        }
        reached
    }

    /// Gold this training costs right now.
    pub fn training_cost(&self, training: Training) -> i64 {
        training.cost(self.level, self.xp)
    }

    /// Pays for training and applies its XP. On insufficient gold nothing changes.
    pub fn buy_training(&mut self, training: Training) -> Result<TrainingReceipt, NotEnoughGold> {
        let xp_gained = economy::purchase_training(&mut self.gold, self.level, self.xp, training)?;
        let levels = self.gain_xp(xp_gained);
        Ok(TrainingReceipt {
            gold_spent: xp_gained,
            xp_gained,
            levels,
        })
    }

    /// The fixed economy of the morning after a fight.
    ///
    /// The day advances, the current income is paid, then the daily
    /// [`DAILY_XP`](economy::DAILY_XP) and the win/loss XP
    /// ([`WIN_XP`](economy::WIN_XP) / [`LOSS_XP`](economy::LOSS_XP)) are gained
    /// together. Income is paid before the XP, so a level reached by the morning XP
    /// raises the income of the next day, not the payout of this one.
    ///
    /// This excludes encounter XP, encounter max HP, items, perks and slots. The
    /// full run applies those around the same gains.
    pub fn next_day(&mut self, won: bool) -> DayReport {
        self.day += 1;
        let income_paid = self.income;
        self.gold += income_paid;
        let xp_gained = economy::DAILY_XP
            + if won {
                economy::WIN_XP
            } else {
                economy::LOSS_XP
            };
        let levels = self.gain_xp(xp_gained);
        DayReport {
            day: self.day,
            income_paid,
            xp_gained,
            levels,
        }
    }

    /// Adds the rounded economy rewards of a finished fight.
    ///
    /// This changes no win/loss, life, trophy or day. The caller decides whether
    /// the fight finished and whether it was won or lost. An unfinished fight and
    /// an unsupported effect are not rewards to settle.
    pub fn apply_fight_rewards(&mut self, rewards: FightRewards) {
        rewards.apply(&mut self.max_hp, &mut self.shock_damage, &mut self.gold);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixed start values of a run.
    #[test]
    fn a_new_progress_matches_the_run_start() {
        let p = Progress::new();
        assert_eq!(
            (p.day, p.level, p.xp, p.gold, p.income, p.max_hp),
            (1, 1, 0, 55, 45, 500)
        );
        assert_eq!((p.levels_past_cap, p.shock_damage), (0, 0));
    }

    #[test]
    fn buying_a_level_spends_the_missing_xp_and_levels_once() {
        let mut p = Progress::new();
        // Day 2 morning: 45 income and 12 XP from a win (4 daily + 8 win).
        let report = p.next_day(true);
        assert_eq!(
            (report.day, report.income_paid, report.xp_gained),
            (2, 45, 12)
        );
        assert_eq!((p.gold, p.level, p.xp), (100, 1, 12));

        let price = p.training_cost(Training::Level);
        assert_eq!(price, 40); // ceil((52 - 12) / 4) * 4
        let receipt = p.buy_training(Training::Level).unwrap();
        assert_eq!(receipt.gold_spent, 40);
        assert_eq!(receipt.levels.len(), 1);
        assert_eq!(receipt.levels[0].level, 2);
        assert_eq!((p.gold, p.level, p.xp, p.income), (60, 2, 0, 50));
        assert_eq!(p.max_hp, 658);
    }

    #[test]
    fn an_unaffordable_purchase_changes_nothing() {
        let mut p = Progress::new();
        p.gold = 3;
        let before = p.clone();
        assert!(p.buy_training(Training::XpPack).is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn a_loss_pays_less_xp_than_a_win() {
        let mut won = Progress::new();
        let mut lost = Progress::new();
        won.next_day(true);
        lost.next_day(false);
        assert_eq!(won.xp, 12);
        assert_eq!(lost.xp, 8);
        // Both pay the same income.
        assert_eq!((won.gold, lost.gold), (100, 100));
    }

    #[test]
    fn fight_rewards_add_flatly_without_a_day_change() {
        let mut p = Progress::new();
        p.apply_fight_rewards(FightRewards::round(30.0, 5.0, 6.0));
        assert_eq!((p.max_hp, p.shock_damage, p.gold, p.day), (530, 5, 61, 1));
    }

    /// A five-day win/loss schedule, checked by hand against the formulas.
    #[test]
    fn a_short_schedule_keeps_every_field_consistent() {
        let mut p = Progress::new();
        for won in [true, false, true, false, true] {
            p.next_day(won);
            while p.level < 3 && p.gold >= p.training_cost(Training::Level) {
                p.buy_training(Training::Level).unwrap();
            }
        }
        assert_eq!(p.day, 6);
        assert!(p.level >= 2);
        assert!(p.max_hp >= 500);
        assert!(p.gold >= 0);
        // XP always stays below the threshold of the current level.
        assert!(p.xp < crate::economy::xp_for_next_level(p.level));
    }
}
