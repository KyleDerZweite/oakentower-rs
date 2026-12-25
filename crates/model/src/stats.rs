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

/// Cleanseable combat status effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusKind {
    Burn,
    Poison,
    Bleed,
    Shock,
}

/// Status cleanse priority order: `Burn -> Poison -> Bleed -> Shock`.
///
/// Freeze is not a cleanseable tower status and is unaffected by cleanse effects.
pub const CLEANSE_ORDER: [StatusKind; 4] = [
    StatusKind::Burn,
    StatusKind::Poison,
    StatusKind::Bleed,
    StatusKind::Shock,
];
