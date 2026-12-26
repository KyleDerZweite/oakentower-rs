//! Shop rarity odds.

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
