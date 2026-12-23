//! Healing and lifesteal mechanics.

use crate::mechanics::damage::Health;

/// Adds healing to HP without clamping.
pub fn apply_heal(health: &mut Health, amount: f64) -> f64 {
    health.hp += amount;
    amount
}

/// Clamps HP from above to `max_hp`.
pub fn clamp_hp_upper(health: &mut Health, max_hp: f64) -> f64 {
    health.hp = health.hp.min(max_hp);
    health.hp
}

/// Computes lifesteal healing amount.
pub fn lifesteal_amount(damage_dealt: f64, bonus: f64) -> f64 {
    ((damage_dealt + bonus) / 2.0).ceil()
}

/// Number of retrigger casts for Crimson Amulet at `star`.
pub fn crimson_amulet_triggers(star: u8) -> u32 {
    u32::from(star.min(3)) + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mechanics::damage::apply_direct_damage;

    #[test]
    fn overheal_buffers_same_phase_hit_before_main_step_clamp() {
        let mut h = Health {
            hp: 100.0,
            shield: 0.0,
        };
        apply_heal(&mut h, 30.0);
        assert_eq!(h.hp, 130.0);

        // Same-phase hit consumes the temporary overheal buffer.
        apply_direct_damage(&mut h, 20.0, true);
        assert_eq!(h.hp, 110.0);

        // Health step clamps down to max_hp.
        assert_eq!(clamp_hp_upper(&mut h, 100.0), 100.0);
        assert_eq!(h.hp, 100.0);
    }

    #[test]
    fn clamp_hp_upper_preserves_negative_overkill() {
        let mut h = Health {
            hp: -12.0,
            shield: 0.0,
        };
        assert_eq!(clamp_hp_upper(&mut h, 100.0), -12.0);
    }

    #[test]
    fn lifesteal_rounds_up_with_ceil() {
        assert_eq!(lifesteal_amount(0.0, 0.0), 0.0);
        assert_eq!(lifesteal_amount(1.0, 0.0), 1.0);
        assert_eq!(lifesteal_amount(4.0, 2.0), 3.0);
        assert_eq!(lifesteal_amount(5.0, 2.0), 4.0);
        assert_eq!(lifesteal_amount(11.0, 0.0), 6.0);
    }

    #[test]
    fn crimson_amulet_trigger_counts_by_star() {
        assert_eq!(crimson_amulet_triggers(0), 1);
        assert_eq!(crimson_amulet_triggers(1), 2);
        assert_eq!(crimson_amulet_triggers(2), 3);
        assert_eq!(crimson_amulet_triggers(3), 4);
    }
}
