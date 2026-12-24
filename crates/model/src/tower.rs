use crate::stats::StatusStacks;

/// Live health, shield, and status state for a single tower.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TowerVitals {
    pub hp: f64,
    pub max_hp: f64,
    pub shield: f64,
    pub statuses: StatusStacks,
    pub bonus_shock_damage: f64,
    pub frozen: bool,
}

impl TowerVitals {
    pub const DEFAULT_SHOCK_DAMAGE: f64 = 20.0;

    pub fn new(max_hp: f64) -> Self {
        Self {
            hp: max_hp,
            max_hp,
            shield: 0.0,
            statuses: StatusStacks::default(),
            bonus_shock_damage: Self::DEFAULT_SHOCK_DAMAGE,
            frozen: false,
        }
    }
}

impl Default for TowerVitals {
    fn default() -> Self {
        Self::new(0.0)
    }
}
