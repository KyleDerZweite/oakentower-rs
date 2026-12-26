//! Gold, XP, levels, max HP, Luck, lives and sell values.

use oakentower_model::{ProductKind, ProductRef};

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

/// Gold for selling an item with this price.
pub fn sell_value(price: u32) -> i64 {
    i64::from(price.div_ceil(2))
}

/// Gold for selling something that is not an item. `None` if it cannot be sold.
///
/// Slots, potions and candy have no way to be sold.
pub fn product_sell_value(product: &ProductRef) -> Option<i64> {
    (product.kind == ProductKind::Chest).then_some(match product.id.as_str() {
        "epic" => 20,
        "legendary" => 25,
        _ => 15,
    })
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
        assert_eq!(sell_value(55), 28);
        assert_eq!(sell_value(20), 10);
        assert_eq!(sell_value(0), 0);
        let chest = |id| product_sell_value(&ProductRef::new(ProductKind::Chest, id));
        assert_eq!(chest("rare"), Some(15));
        assert_eq!(chest("epic"), Some(20));
        assert_eq!(chest("legendary"), Some(25));
        assert_eq!(product_sell_value(&ProductRef::potion("ink")), None);
    }
}
