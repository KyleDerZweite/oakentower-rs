//! Shield mechanics.

use crate::mechanics::damage::Health;

/// Adds shield without capping.
pub fn apply_shield(health: &mut Health, amount: f64) -> f64 {
    health.shield += amount;
    amount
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
}
