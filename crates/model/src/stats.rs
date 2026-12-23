/// Base numeric stats for an item at a given star tier (`0..=3`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ItemStats {
    pub cooldown: f64,
    pub damage: f64,
    pub crit: f64,
    pub shield: f64,
    pub heal: f64,
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
    pub multicast: f64,
    pub lifesteal: f64,
    pub cost: f64,
    pub charges: Option<f64>,
}

/// Per-fight temporary (`*Temp`) item stats reset before combat-start modifiers are applied.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TempStats {
    pub damage: f64,
    pub slow: f64,
    pub crit: f64,
    pub poison: f64,
    pub burn: f64,
    pub shield: f64,
    pub bleed: f64,
    pub heal: f64,
    pub multicast: f64,
    pub shock: f64,
    pub cooldown: f64,
    pub charges: Option<f64>,
    pub lifesteal: f64,
}

impl TempStats {
    /// Initialize temporary stats from base item stats.
    pub fn from_base(base: &ItemStats) -> Self {
        Self {
            cooldown: base.cooldown,
            charges: base.charges,
            lifesteal: base.lifesteal,
            ..Self::default()
        }
    }

    /// Reset transient `*Temp` modifiers to `0.0` while restoring `cooldown`, `charges`,
    /// and `lifesteal` from `base`.
    pub fn reset_from_base(&mut self, base: &ItemStats) {
        *self = Self::from_base(base);
    }
}

/// Cleanseable combat status effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusKind {
    Burn,
    Poison,
    Bleed,
    Shock,
}

/// Active status effect stack counts on a tower.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StatusStacks {
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
}

impl StatusStacks {
    pub fn get(&self, kind: StatusKind) -> f64 {
        match kind {
            StatusKind::Burn => self.burn,
            StatusKind::Poison => self.poison,
            StatusKind::Bleed => self.bleed,
            StatusKind::Shock => self.shock,
        }
    }

    pub fn get_mut(&mut self, kind: StatusKind) -> &mut f64 {
        match kind {
            StatusKind::Burn => &mut self.burn,
            StatusKind::Poison => &mut self.poison,
            StatusKind::Bleed => &mut self.bleed,
            StatusKind::Shock => &mut self.shock,
        }
    }

    pub fn clear(&mut self, kind: StatusKind) {
        *self.get_mut(kind) = 0.0;
    }
}
