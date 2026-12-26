use crate::{RerollCredits, Shop, ShopModifiers};

/// What it takes to see a number of shops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShopPlan {
    pub days: u32,
    pub rerolls: u32,
    /// Gold for all rerolls.
    pub gold: f64,
}

impl ShopPlan {
    /// Counts the first shop of each day and up to `rerolls_per_day` rerolls after it.
    ///
    /// The prices are those of [`Shop::reroll`]. The credits are used up by the first rerolls.
    pub fn new(
        shops: u32,
        rerolls_per_day: u32,
        modifiers: &ShopModifiers,
        mut credits: RerollCredits,
    ) -> Self {
        let mut plan = Self {
            days: 0,
            rerolls: 0,
            gold: 0.0,
        };
        while plan.days + plan.rerolls < shops {
            plan.days += 1;
            let mut shop = Shop::empty(modifiers);
            let left = shops - plan.days - plan.rerolls;
            for _ in 0..rerolls_per_day.min(left) {
                plan.gold += shop.pay_reroll(&mut credits).0;
                plan.rerolls += 1;
            }
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(shops: u32, rerolls_per_day: u32) -> (u32, u32, f64) {
        let modifiers = ShopModifiers::default();
        let plan = ShopPlan::new(shops, rerolls_per_day, &modifiers, RerollCredits::default());
        (plan.days, plan.rerolls, plan.gold)
    }

    #[test]
    fn the_first_shop_of_a_day_is_free() {
        assert_eq!(plan(0, 3), (0, 0, 0.0));
        assert_eq!(plan(5, 0), (5, 0, 0.0));
        assert_eq!(plan(8, 3), (2, 6, 18.0));
        assert_eq!(plan(9, 3), (3, 6, 18.0));
    }

    #[test]
    fn rerolls_get_expensive_within_a_day_only() {
        // 15 for 3 gold each, then 5 and 7.
        assert_eq!(plan(18, 17), (1, 17, 57.0));
        assert_eq!(plan(36, 17), (2, 34, 114.0));
    }

    #[test]
    fn credits_and_the_discount_lower_the_price() {
        let modifiers = ShopModifiers {
            cheaper_rerolls: true,
            ..Default::default()
        };
        let credits = RerollCredits {
            free: 1,
            half_price: 2,
            ..Default::default()
        };
        // Free, half of 2 gold, then 2 gold.
        assert_eq!(ShopPlan::new(4, 3, &modifiers, credits).gold, 3.0);
    }
}
