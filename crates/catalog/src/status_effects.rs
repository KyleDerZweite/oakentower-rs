use oakentower_model::StatusKind;

/// Verified `v0.6.5.6` status cleanse priority order: `Burn -> Poison -> Bleed -> Shock`.
///
/// Freeze is not a cleanseable tower status and is unaffected by cleanse effects.
pub const CLEANSE_ORDER: [StatusKind; 4] = [
    StatusKind::Burn,
    StatusKind::Poison,
    StatusKind::Bleed,
    StatusKind::Shock,
];

/// Return the verified status cleanse priority order (`burn -> poison -> bleed -> shock`).
pub const fn cleanse_order() -> &'static [StatusKind; 4] {
    &CLEANSE_ORDER
}
