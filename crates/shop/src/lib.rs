//! Shop simulator: ordinary shops, Lucky Shops, rerolls, freezing and prices.
//!
//! Every random step takes the caller's random stream and uses it in the order
//! of the game, so a restored random state reproduces the shop of the game.

mod error;
mod lucky;
mod offer;
mod pools;
mod reroll;
mod rules;
mod shop;
mod type_reads;

pub use error::ShopError;
pub use offer::{Offer, OwnedItem, ShopContext, ShopModifiers};
pub use pools::{RunPools, ShopCatalog};
pub use reroll::{RerollCredits, RerollResult};
pub use rules::{RULES, Rule};
pub use shop::Shop;
pub use type_reads::TypeReads;

/// Percentages in Common, Rare, Epic, Legendary order.
pub fn shop_odds(level: i32) -> [u8; 4] {
    const ODDS: [[u8; 4]; 7] = [
        [75, 25, 0, 0],
        [65, 30, 5, 0],
        [54, 35, 10, 1],
        [50, 30, 15, 5],
        [40, 30, 20, 10],
        [30, 30, 25, 15],
        [20, 30, 30, 20],
    ];
    ODDS[level.clamp(1, 7) as usize - 1]
}

/// Luck granted on entering a day, capped at 25 total.
pub fn scheduled_luck_gain(day: u32, luck: u32) -> u32 {
    let gain = match day {
        3 => 1,
        8 | 11 => 2,
        16 => 3,
        _ => 0,
    };
    gain.min(25_u32.saturating_sub(luck))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odds_clamp_and_sum_to_one_hundred() {
        assert_eq!(shop_odds(-1), [75, 25, 0, 0]);
        assert_eq!(shop_odds(3), [54, 35, 10, 1]);
        assert_eq!(shop_odds(8), [20, 30, 30, 20]);
        for level in 1..=7 {
            assert_eq!(shop_odds(level).iter().sum::<u8>(), 100);
        }
    }

    #[test]
    fn luck_only_on_scheduled_days_and_within_cap() {
        let gains: Vec<_> = (1..=17).map(|d| scheduled_luck_gain(d, 0)).collect();
        assert_eq!(gains, [0, 0, 1, 0, 0, 0, 0, 2, 0, 0, 2, 0, 0, 0, 0, 3, 0]);
        assert_eq!(scheduled_luck_gain(16, 24), 1);
        assert_eq!(scheduled_luck_gain(16, 26), 0);
    }
}
