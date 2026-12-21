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
    /// Parent Destroy rolls independently of the cast. Supply the live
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
