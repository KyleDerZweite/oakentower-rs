//! Shop simulator: ordinary shops, Lucky Shops, the potion shop, rerolls, freezing and prices.
//!
//! Every random step takes the caller's random stream and uses it in the order
//! of the game, so a restored random state reproduces the shop of the game.

mod error;
mod lucky;
mod offer;
mod plan;
mod pools;
mod potion_shop;
#[cfg(test)]
mod reference;
mod reroll;
mod rules;
mod search;
mod shop;
mod snapshot;
mod type_reads;

pub use error::ShopError;
pub use lucky::{LuckyShopChance, lucky_shop_chances};
pub use oakentower_catalog::{MIN_RUN_PACKS, RunPools};
pub use offer::{
    Offer, OwnedItem, PRESENT_ONE_IN, PRESENTS, ShopContext, ShopModifiers, TREAT, TREAT_ONE_IN,
};
pub use plan::ShopPlan;
pub use pools::{ShopCatalog, fill_packs};
pub use potion_shop::PotionShop;
pub use reroll::{RerollCredits, RerollResult};
pub use rules::{RULES, Rule};
pub use search::{SearchGoal, ShopSearch};
pub use shop::Shop;
pub use snapshot::ShopSnapshot;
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
}
