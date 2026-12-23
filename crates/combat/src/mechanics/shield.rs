//! Shield mechanics.

use crate::mechanics::damage::Health;

/// Adds shield without capping.
pub fn apply_shield(health: &mut Health, amount: f64) -> f64 {
    health.shield += amount;
    amount
}

/// Start-of-combat Warrior shield amount.
pub fn starting_warrior_shield(max_hp: f64) -> f64 {
    (max_hp * 0.1).ceil()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shield_is_uncapped_and_additive() {
        let mut h = Health {
            hp: 100.0,
            shield: 0.0,
        };
        assert_eq!(apply_shield(&mut h, 50.0), 50.0);
        assert_eq!(apply_shield(&mut h, 250.0), 250.0);
        assert_eq!(h.shield, 300.0);
    }

    #[test]
    fn warrior_shield_uses_ceil_of_ten_percent() {
        assert_eq!(starting_warrior_shield(0.0), 0.0);
        assert_eq!(starting_warrior_shield(1.0), 1.0);
        assert_eq!(starting_warrior_shield(100.0), 10.0);
        assert_eq!(starting_warrior_shield(101.0), 11.0);
        assert_eq!(starting_warrior_shield(255.0), 26.0);
    }
}
