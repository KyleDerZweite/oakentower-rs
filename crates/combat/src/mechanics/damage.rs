use oakentower_rng::{Random, draws};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Health {
    pub hp: f64,
    pub shield: f64,
}

impl Health {
    /// Ordinary finite direct damage. Death checks occur outside this helper.
    pub fn direct(&mut self, amount: f64, shield_floor: f64) {
        if self.shield > 0.0 {
            let remainder = amount - self.shield;
            self.shield = shield_floor.max(self.shield - amount);
            if remainder > 0.0 {
                self.hp -= remainder;
            }
        } else {
            self.hp -= amount;
        }
    }
}

/// Outcome of a single damage application.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageResult {
    /// Total requested damage before Shield.
    pub requested: f64,
    /// Portion absorbed by standing `shield`.
    pub shield_absorbed: f64,
    /// Portion subtracted from `hp` (may push `hp` negative; overkill is not clamped).
    pub hp_lost: f64,
    /// Whether this hit contributes to damage totals.
    pub counts_toward_totals: bool,
}

/// Applies direct damage, absorbing against shield before reducing HP.
pub fn apply_direct_damage(
    health: &mut Health,
    amount: f64,
    counts_toward_totals: bool,
) -> DamageResult {
    if health.shield > 0.0 {
        let before = health.shield;
        let remainder = amount - before;
        health.shield = (before - amount).max(0.0);
        let shield_absorbed = before - health.shield;
        let hp_lost = if remainder > 0.0 {
            health.hp -= remainder;
            remainder
        } else {
            0.0
        };
        DamageResult {
            requested: amount,
            shield_absorbed,
            hp_lost,
            counts_toward_totals,
        }
    } else {
        health.hp -= amount;
        DamageResult {
            requested: amount,
            shield_absorbed: 0.0,
            hp_lost: amount,
            counts_toward_totals,
        }
    }
}

/// Applies Poison damage directly to HP, bypassing shield.
pub fn apply_poison_damage(health: &mut Health, poison_stacks: f64) -> DamageResult {
    health.hp -= poison_stacks;
    DamageResult {
        requested: poison_stacks,
        shield_absorbed: 0.0,
        hp_lost: poison_stacks,
        counts_toward_totals: true,
    }
}

/// Applies melee Bleed and returns the resulting requested damage.
pub fn melee_hit_damage(item_damage: f64, applied_bleed: f64, target_bleed: &mut f64) -> f64 {
    *target_bleed += applied_bleed;
    if item_damage > 0.0 {
        item_damage + *target_bleed
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Rounding {
    NearestEven,
    Down,
    Up,
    TowardZero,
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectileDamage {
    pub damage: f64,
    pub crit_percent: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    pub roll: u32,
    pub critical: bool,
    pub requested: f64,
}

impl ProjectileDamage {
    /// Projectile impact rolls independently of the cast. Supply the live
    /// multiplier and the target's bleed after the projectile applies bleed.
    pub fn impact(
        self,
        rng: &mut impl Random,
        multiplier: f64,
        bleed: f64,
        rounding: Rounding,
    ) -> Impact {
        let roll = draws::inclusive(rng, 1, 100);
        let critical = f64::from(roll) <= self.crit_percent;
        let amount = if critical {
            let scaled = self.damage * multiplier;
            match rounding {
                Rounding::NearestEven => scaled.round_ties_even(),
                Rounding::Down => scaled.floor(),
                Rounding::Up => scaled.ceil(),
                Rounding::TowardZero => scaled.trunc(),
            }
        } else {
            self.damage
        };
        Impact {
            roll,
            critical,
            requested: if amount > 0.0 { amount + bleed } else { 0.0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_damage_absorbs_shield_and_allows_overkill() {
        let mut h = Health {
            hp: 20.0,
            shield: 15.0,
        };
        let r1 = apply_direct_damage(&mut h, 10.0, true);
        assert_eq!(
            r1,
            DamageResult {
                requested: 10.0,
                shield_absorbed: 10.0,
                hp_lost: 0.0,
                counts_toward_totals: true,
            }
        );
        assert_eq!(
            h,
            Health {
                hp: 20.0,
                shield: 5.0
            }
        );

        let r2 = apply_direct_damage(&mut h, 35.0, false);
        assert_eq!(
            r2,
            DamageResult {
                requested: 35.0,
                shield_absorbed: 5.0,
                hp_lost: 30.0,
                counts_toward_totals: false,
            }
        );
        assert_eq!(
            h,
            Health {
                hp: -10.0,
                shield: 0.0,
            }
        );
    }

    #[test]
    fn poison_damage_bypasses_shield_and_allows_overkill() {
        let mut h = Health {
            hp: 10.0,
            shield: 100.0,
        };
        let r = apply_poison_damage(&mut h, 25.0);
        assert_eq!(
            r,
            DamageResult {
                requested: 25.0,
                shield_absorbed: 0.0,
                hp_lost: 25.0,
                counts_toward_totals: true,
            }
        );
        assert_eq!(
            h,
            Health {
                hp: -15.0,
                shield: 100.0,
            }
        );
    }

    #[test]
    fn melee_hit_applies_bleed_before_read_and_gates_on_positive_damage() {
        let mut target_bleed = 3.0;
        let dmg = melee_hit_damage(10.0, 4.0, &mut target_bleed);
        assert_eq!(target_bleed, 7.0);
        assert_eq!(dmg, 17.0);

        // Zero-damage item still applies bleed stacks, but deals 0 damage.
        let zero_dmg = melee_hit_damage(0.0, 5.0, &mut target_bleed);
        assert_eq!(target_bleed, 12.0);
        assert_eq!(zero_dmg, 0.0);
    }
}
