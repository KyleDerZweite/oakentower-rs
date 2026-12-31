//! Gold, XP, levels, max HP, Luck, lives and sell values.

/// Gold at the start of a run.
pub const START_GOLD: i64 = 55;
/// Income at level 1.
pub const START_INCOME: i64 = 45;
/// Income gained with each level.
pub const INCOME_PER_LEVEL: i64 = 5;
pub const START_MAX_HP: i64 = 500;
pub const START_LIVES: u8 = 10;
pub const MAX_LIVES: u8 = 10;
pub const MAX_LUCK: i64 = 25;
/// XP at the start of each day.
pub const DAILY_XP: i64 = 4;
/// XP that follows [`DAILY_XP`] after a lost fight.
pub const LOSS_XP: i64 = 4;
/// XP that follows [`DAILY_XP`] after a won fight.
pub const WIN_XP: i64 = 8;
/// XP in one purchase. Each XP costs 1 gold.
pub const XP_PACK: i64 = 4;
/// Trophies that win a run. An endless run goes on.
pub const WIN_TROPHIES: u8 = 10;
/// Last day of an endless run.
pub const ENDLESS_LAST_DAY: u16 = 100;

/// Max HP above which levels give less.
const HP_SOFT_CAP: f64 = 20_000.0;

/// XP needed to go from `level` to the next one.
pub fn xp_for_next_level(level: u16) -> i64 {
    48 + 4 * i64::from(level)
}

/// Gold that buys the missing XP for the next level, in whole packs.
pub fn level_price(level: u16, xp: i64) -> i64 {
    let missing = (xp_for_next_level(level) - xp).max(0);
    (missing + XP_PACK - 1) / XP_PACK * XP_PACK
}

/// Luck gained at the start of a day, up to 25 in total.
pub fn scheduled_luck_gain(day: u16, luck: i64) -> i64 {
    let gain = match day {
        3 => 1,
        8 | 11 => 2,
        16 | 20 => 5,
        _ => 0,
    };
    gain.min((MAX_LUCK - luck).max(0))
}

/// Lives lost with a fight.
pub fn lives_lost(day: u16) -> u8 {
    match day {
        0..=2 => 1,
        3 | 4 => 2,
        _ => 3,
    }
}

/// Max HP after reaching `level`, and the new count of levels gained past 20000 max HP.
pub fn level_up_max_hp(max_hp: i64, level: u16, levels_past_cap: u16) -> (i64, u16) {
    let hp = max_hp as f64;
    let progress = ((f64::from(level) - 1.0) / 7.0).clamp(0.0, 1.0);
    let share = 0.2 + (0.92 - 0.2) * progress;
    let falloff = 4.0 + (2.3 - 4.0) * progress;
    let damping = (HP_SOFT_CAP / (HP_SOFT_CAP + hp)).powf(falloff);
    let gain = (20.0 + hp * share * damping).round_ties_even();

    if hp >= HP_SOFT_CAP {
        let limit = (2000.0 - 75.0 * f64::from(levels_past_cap)).max(1200.0);
        return (max_hp + gain.min(limit) as i64, levels_past_cap + 1);
    }
    let room = HP_SOFT_CAP - hp;
    let gain = if gain > room {
        room + ((gain - room) * 0.5).round_ties_even()
    } else {
        gain
    };
    (max_hp + gain as i64, 0)
}

/// Max HP after a change by a share of the current max HP.
pub fn change_max_hp_by_percent(max_hp: i64, percent: i32) -> i64 {
    let change = max_hp as f64 * f64::from(percent) / 100.0;
    max_hp + change.round_ties_even() as i64
}

/// Gold for selling an item with this price.
pub fn sell_value(price: f64) -> i64 {
    (price / 2.0).ceil() as i64
}

/// The two ways a shop sells XP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Training {
    /// One pack of [`XP_PACK`] XP for [`XP_PACK`] gold.
    XpPack,
    /// The XP missing for the next level, rounded up to whole packs.
    Level,
}

impl Training {
    /// Gold this purchase costs. One gold buys one XP.
    pub fn cost(self, level: u16, xp: i64) -> i64 {
        match self {
            Self::XpPack => XP_PACK,
            Self::Level => level_price(level, xp),
        }
    }
}

/// Why training was not bought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotEnoughGold;

/// Pays for training and returns the XP it grants. The gold cost equals the XP
/// gained. `gold` is unchanged when it cannot pay, so a rejected purchase is
/// atomic. A zero cost always succeeds, as in a run.
pub fn purchase_training(
    gold: &mut i64,
    level: u16,
    xp: i64,
    training: Training,
) -> Result<i64, NotEnoughGold> {
    let cost = training.cost(level, xp);
    if cost > 0 && cost > *gold {
        return Err(NotEnoughGold);
    }
    *gold -= cost;
    Ok(cost)
}

/// Consumes one reached level: subtracts the XP threshold, raises the level and
/// adds the income of the new level. Returns the new level, or `None` when the XP
/// is still below the threshold. Recompute max HP with [`level_up_max_hp`] for the
/// returned level.
pub fn level_up_once(level: &mut u16, xp: &mut i64, income: &mut i64) -> Option<u16> {
    if *xp < xp_for_next_level(*level) {
        return None;
    }
    *xp -= xp_for_next_level(*level);
    *level += 1;
    *income += INCOME_PER_LEVEL;
    Some(*level)
}

/// Whole-number economy rewards of a finished fight, after the rounding the run
/// applies when it settles the fight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FightRewards {
    pub max_hp: i64,
    pub shock_damage: i64,
    pub gold: i64,
}

impl FightRewards {
    /// Rounds the fractional totals of a combat summary the way settlement does.
    pub fn round(max_hp_gain: f64, shock_damage_gain: f64, gold_gain: f64) -> Self {
        Self {
            max_hp: max_hp_gain.round() as i64,
            shock_damage: shock_damage_gain.round() as i64,
            gold: gold_gain.round() as i64,
        }
    }

    /// Adds the rewards to the run totals.
    pub fn apply(self, max_hp: &mut i64, shock_damage: &mut i64, gold: &mut i64) {
        *max_hp += self.max_hp;
        *shock_damage += self.shock_damage;
        *gold += self.gold;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xp_needed_grows_by_four_per_level() {
        assert_eq!(xp_for_next_level(1), 52);
        assert_eq!(xp_for_next_level(16), 112);
    }

    /// Level, XP, gold before and gold after buying a full level in recorded shops.
    #[test]
    fn level_prices_match_recorded_shops() {
        const SHOPS: [(u16, i64, i64, i64); 18] = [
            (1, 0, 55, 3),
            (2, 12, 53, 9),
            (2, 8, 53, 5),
            (3, 8, 74, 22),
            (3, 12, 74, 26),
            (4, 8, 67, 11),
            (4, 36, 84, 56),
            (5, 8, 76, 16),
            (5, 12, 84, 28),
            (6, 12, 86, 26),
            (6, 28, 79, 35),
            (7, 12, 120, 56),
            (8, 8, 102, 30),
            (9, 8, 168, 92),
            (11, 0, 92, 0),
            (13, 8, 137, 45),
            (15, 8, 219, 119),
            (16, 0, 119, 7),
        ];
        for (level, xp, before, after) in SHOPS {
            assert_eq!(
                level_price(level, xp),
                before - after,
                "level {level}, {xp} XP"
            );
        }
    }

    #[test]
    fn a_partial_pack_costs_a_whole_one() {
        assert_eq!(level_price(1, 49), 4);
        assert_eq!(level_price(1, 52), 0);
    }

    #[test]
    fn luck_only_on_scheduled_days_and_within_cap() {
        let gains: Vec<_> = (1..=21)
            .map(|day| scheduled_luck_gain(day, 0))
            .filter(|gain| *gain > 0)
            .collect();
        assert_eq!(gains, [1, 2, 2, 5, 5]);
        assert_eq!(scheduled_luck_gain(16, 24), 1);
        assert_eq!(scheduled_luck_gain(16, 26), 0);
    }

    #[test]
    fn max_hp_growth_slows_down_past_the_soft_cap() {
        assert_eq!(level_up_max_hp(500, 2, 0), (658, 0));
        assert_eq!(level_up_max_hp(6042, 6, 0), (8131, 0));
        assert_eq!(level_up_max_hp(32_526, 12, 0), (34_526, 1));
        assert_eq!(level_up_max_hp(40_000, 13, 1).0, 41_925);
        assert_eq!(level_up_max_hp(100_000, 30, 20).0, 101_200);
        // Half of what goes past the cap is lost, and the count starts over below it.
        let (hp, past) = level_up_max_hp(19_000, 10, 5);
        assert!(hp > 20_000);
        assert_eq!(past, 0);
    }

    #[test]
    fn sell_values_round_up() {
        assert_eq!(sell_value(55.0), 28);
        assert_eq!(sell_value(25.0), 13);
        assert_eq!(sell_value(20.0), 10);
        assert_eq!(sell_value(0.0), 0);
    }

    #[test]
    fn training_costs_are_the_pack_and_the_missing_level() {
        assert_eq!(Training::XpPack.cost(1, 0), XP_PACK);
        assert_eq!(Training::Level.cost(1, 0), 52);
        assert_eq!(Training::Level.cost(1, 49), 4);
        assert_eq!(Training::Level.cost(1, 52), 0);
    }

    #[test]
    fn training_payment_is_atomic() {
        let mut gold = 3;
        let err = purchase_training(&mut gold, 1, 0, Training::XpPack).unwrap_err();
        assert_eq!(err, NotEnoughGold);
        assert_eq!(gold, 3, "a rejected purchase keeps gold");

        let mut gold = 55;
        let xp = purchase_training(&mut gold, 1, 0, Training::Level).unwrap();
        assert_eq!((gold, xp), (3, 52));

        // A zero cost succeeds even with no gold.
        let mut gold = 0;
        assert_eq!(
            purchase_training(&mut gold, 1, 52, Training::Level).unwrap(),
            0
        );
        assert_eq!(gold, 0);
    }

    #[test]
    fn one_level_consumes_the_threshold_and_raises_income() {
        let (mut level, mut xp, mut income) = (1, 52, 45);
        let reached = level_up_once(&mut level, &mut xp, &mut income);
        assert_eq!(reached, Some(2));
        assert_eq!((level, xp, income), (2, 0, 50));
        assert_eq!(level_up_once(&mut level, &mut xp, &mut income), None);
    }

    #[test]
    fn fight_rewards_round_and_add() {
        let rewards = FightRewards::round(30.4, 5.6, 6.5);
        assert_eq!(
            rewards,
            FightRewards {
                max_hp: 30,
                shock_damage: 6,
                gold: 7
            }
        );
        let (mut hp, mut shock, mut gold) = (500, 0, 55);
        rewards.apply(&mut hp, &mut shock, &mut gold);
        assert_eq!((hp, shock, gold), (530, 6, 62));
    }
}
