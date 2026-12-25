//! Status effects and cleanse pipeline.

use crate::mechanics::damage::{DamageResult, Health, apply_direct_damage, apply_poison_damage};
use crate::timeline::tick::{Clock, Speed};
use oakentower_rng::{Random, draws};

/// Default per-trigger Shock damage.
pub const BASE_SHOCK_DAMAGE: f64 = 20.0;

/// Status kinds eligible for cleanse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Burn,
    Poison,
    Bleed,
    Shock,
}

/// Cleanse processing order.
pub const CLEANSE_ORDER: [StatusKind; 4] = [
    StatusKind::Burn,
    StatusKind::Poison,
    StatusKind::Bleed,
    StatusKind::Shock,
];

/// Poison and Shock tick interval in whole frames.
pub fn poison_or_shock_interval(clock: Clock) -> f64 {
    clock.timer_frames(clock.rate() / clock.speedup())
}

/// Burn tick interval in whole frames.
pub fn burn_interval(clock: Clock, staff_periods: impl IntoIterator<Item = f64>) -> f64 {
    let period = staff_periods.into_iter().fold(clock.rate() / 2.0, f64::min);
    clock.timer_frames(period / clock.speedup())
}

/// Staff of Zeus Burn interval divisor for `star`.
pub const fn staff_of_zeus_burn_divisor(star: u8) -> f64 {
    match star {
        0 => 1.25,
        1 => 1.5,
        2 => 1.75,
        _ => 2.5,
    }
}

/// Burn interval accounting for opposing Staff of Zeus items.
pub fn burn_interval_with_staffs(
    clock: Clock,
    opposing_zeus_stars: impl IntoIterator<Item = u8>,
) -> f64 {
    let base = clock.rate() / 2.0;
    let periods = opposing_zeus_stars
        .into_iter()
        .map(|star| base / staff_of_zeus_burn_divisor(star));
    burn_interval(clock, periods)
}

/// Shock triggers per tick and detonation flag for opposing Staff of Zeus items.
pub fn shock_triggers_per_tick(opposing_zeus_stars: impl IntoIterator<Item = u8>) -> (u32, bool) {
    let mut triggers = 1u32;
    let mut has_three_star = false;
    for star in opposing_zeus_stars {
        triggers = triggers.max(u32::from(star.min(3)) + 2);
        if star >= 3 {
            has_three_star = true;
        }
    }
    (triggers, has_three_star)
}

/// Tower debuff stack pools.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StatusPools {
    pub burn: f64,
    pub poison: f64,
    pub bleed: f64,
    pub shock: f64,
}

impl StatusPools {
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
}

/// Record of stacks removed by a Cleanse effect, in `CLEANSE_ORDER`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CleanseResult {
    pub burn_removed: f64,
    pub poison_removed: f64,
    pub bleed_removed: f64,
    pub shock_removed: f64,
}

impl CleanseResult {
    pub fn total_removed(&self) -> f64 {
        self.burn_removed + self.poison_removed + self.bleed_removed + self.shock_removed
    }

    /// Per-debuff removals in cleanse order.
    pub fn ordered(&self) -> [(StatusKind, f64); 4] {
        [
            (StatusKind::Burn, self.burn_removed),
            (StatusKind::Poison, self.poison_removed),
            (StatusKind::Bleed, self.bleed_removed),
            (StatusKind::Shock, self.shock_removed),
        ]
    }
}

/// Removes up to `amount` stacks from each debuff in cleanse order.
pub fn cleanse_flat(pools: &mut StatusPools, amount: f64) -> CleanseResult {
    let mut res = CleanseResult::default();
    let remove = amount.max(0.0);
    for kind in CLEANSE_ORDER {
        let slot = pools.get_mut(kind);
        let before = *slot;
        *slot = (before - remove).max(0.0);
        let removed = before - *slot;
        match kind {
            StatusKind::Burn => res.burn_removed = removed,
            StatusKind::Poison => res.poison_removed = removed,
            StatusKind::Bleed => res.bleed_removed = removed,
            StatusKind::Shock => res.shock_removed = removed,
        }
    }
    res
}

/// Multiplies each debuff by `keep_multiplier` in cleanse order.
pub fn cleanse_ratio(pools: &mut StatusPools, keep_multiplier: f64) -> CleanseResult {
    let mut res = CleanseResult::default();
    let mult = keep_multiplier.clamp(0.0, 1.0);
    for kind in CLEANSE_ORDER {
        let slot = pools.get_mut(kind);
        let before = *slot;
        let after = (before * mult).round_ties_even().max(0.0);
        *slot = after;
        let removed = (before - after).max(0.0);
        match kind {
            StatusKind::Burn => res.burn_removed = removed,
            StatusKind::Poison => res.poison_removed = removed,
            StatusKind::Bleed => res.bleed_removed = removed,
            StatusKind::Shock => res.shock_removed = removed,
        }
    }
    res
}

/// Outcome of a Burn tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BurnTickResult {
    pub damage: DamageResult,
    pub remaining_burn: f64,
}

/// Outcome of a Poison tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoisonTickResult {
    pub damage: DamageResult,
    pub remaining_poison: f64,
}

/// Outcome of a Shock tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShockTickResult {
    /// Number of standard Shock triggers executed on this tick.
    pub triggers_fired: u32,
    /// Total damage dealt by standard Shock triggers.
    pub trigger_damage_total: f64,
    /// Additional detonation damage, if any.
    pub detonation_damage: f64,
    pub remaining_shock: f64,
}

/// Per-tower timed debuff timers.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StatusTimers {
    pub burn_timer: Option<f64>,
    pub poison_timer: Option<f64>,
    pub shock_timer: Option<f64>,
}

impl StatusTimers {
    pub const fn new() -> Self {
        Self {
            burn_timer: None,
            poison_timer: None,
            shock_timer: None,
        }
    }

    /// Adds Burn stacks and arms the timer when crossing from below `1.0`.
    pub fn apply_burn(
        &mut self,
        pools: &mut StatusPools,
        stacks: f64,
        clock: Clock,
        opposing_zeus_stars: impl IntoIterator<Item = u8>,
    ) {
        let prev = pools.burn;
        pools.burn += stacks;
        if prev < 1.0 && pools.burn >= 1.0 {
            self.burn_timer = Some(burn_interval_with_staffs(clock, opposing_zeus_stars));
        }
    }

    /// Adds Poison stacks and arms the timer when crossing from below `1.0`.
    pub fn apply_poison(&mut self, pools: &mut StatusPools, stacks: f64, clock: Clock) {
        let prev = pools.poison;
        pools.poison += stacks;
        if prev < 1.0 && pools.poison >= 1.0 {
            self.poison_timer = Some(poison_or_shock_interval(clock));
        }
    }

    /// Adds Shock stacks and arms the timer when crossing from below `1.0`.
    pub fn apply_shock(&mut self, pools: &mut StatusPools, stacks: f64, clock: Clock) {
        let prev = pools.shock;
        pools.shock += stacks;
        if prev < 1.0 && pools.shock >= 1.0 {
            self.shock_timer = Some(poison_or_shock_interval(clock));
        }
    }

    /// Advances the Burn timer by one frame.
    pub fn tick_burn(
        &mut self,
        pools: &mut StatusPools,
        health: &mut Health,
        frozen: bool,
        clock: Clock,
        opposing_zeus_stars: impl IntoIterator<Item = u8>,
    ) -> Option<BurnTickResult> {
        let rem = self.burn_timer?;
        // Below 0 only if timers keep partial frames. The next interval is shorter by that much.
        let next = rem - 1.0;
        if next > 0.0 {
            self.burn_timer = Some(next);
            return None;
        }
        self.burn_timer = None;
        if frozen || pools.burn < 1.0 {
            return None;
        }
        let dmg = apply_direct_damage(health, pools.burn, true);
        pools.burn = (pools.burn - 1.0).max(0.0);
        if pools.burn >= 1.0 {
            self.burn_timer = Some(burn_interval_with_staffs(clock, opposing_zeus_stars) + next);
        }
        Some(BurnTickResult {
            damage: dmg,
            remaining_burn: pools.burn,
        })
    }

    /// Advances the Poison timer by one frame.
    pub fn tick_poison(
        &mut self,
        pools: &mut StatusPools,
        health: &mut Health,
        frozen: bool,
        clock: Clock,
    ) -> Option<PoisonTickResult> {
        let rem = self.poison_timer?;
        let next = rem - 1.0;
        if next > 0.0 {
            self.poison_timer = Some(next);
            return None;
        }
        self.poison_timer = None;
        if frozen || pools.poison < 1.0 {
            return None;
        }
        let dmg = apply_poison_damage(health, pools.poison);
        self.poison_timer = Some(poison_or_shock_interval(clock));
        Some(PoisonTickResult {
            damage: dmg,
            remaining_poison: pools.poison,
        })
    }

    /// Advances the Shock timer by one frame.
    pub fn tick_shock(
        &mut self,
        pools: &mut StatusPools,
        health: &mut Health,
        shock_damage: f64,
        frozen: bool,
        clock: Clock,
        opposing_zeus_stars: impl IntoIterator<Item = u8>,
    ) -> Option<ShockTickResult> {
        let rem = self.shock_timer?;
        let next = rem - 1.0;
        if next > 0.0 {
            self.shock_timer = Some(next);
            return None;
        }
        self.shock_timer = None;
        if frozen || pools.shock < 1.0 {
            return None;
        }
        let result = discharge_shock(pools, health, shock_damage, opposing_zeus_stars);
        if pools.shock >= 1.0 {
            self.shock_timer = Some(poison_or_shock_interval(clock));
        }
        Some(result)
    }

    /// Starts the Shock interval again if stacks are left.
    pub fn restart_shock(&mut self, pools: &StatusPools, clock: Clock) {
        self.shock_timer = (pools.shock >= 1.0).then(|| poison_or_shock_interval(clock));
    }

    /// Rescales armed HP debuff timers on 1× ↔ 2× speed toggles.
    pub fn scale_for_speed_toggle(&mut self, from: Speed, to: Clock) {
        let factor = match (from, to.speed) {
            (Speed::Normal, Speed::Double) => 0.5,
            (Speed::Double, Speed::Normal) => 2.0,
            _ => return,
        };
        if let Some(a) = self.burn_timer.as_mut() {
            *a = to.timer_frames(*a * factor);
        }
        if let Some(a) = self.poison_timer.as_mut() {
            *a = to.timer_frames(*a * factor);
        }
        if let Some(a) = self.shock_timer.as_mut() {
            *a = to.timer_frames(*a * factor);
        }
    }
}

/// Runs one Shock event: the triggers and, with a star 3 Staff of Zeus, the detonation.
pub fn discharge_shock(
    pools: &mut StatusPools,
    health: &mut Health,
    shock_damage: f64,
    opposing_zeus_stars: impl IntoIterator<Item = u8>,
) -> ShockTickResult {
    let (max_triggers, has_three_star) = shock_triggers_per_tick(opposing_zeus_stars);
    let mut triggers_fired = 0u32;
    let mut trigger_damage_total = 0.0;
    for _ in 0..max_triggers {
        if pools.shock < 1.0 {
            break;
        }
        apply_direct_damage(health, shock_damage, true);
        pools.shock = (pools.shock - 1.0).max(0.0);
        triggers_fired += 1;
        trigger_damage_total += shock_damage;
    }
    let detonation_damage = if has_three_star && pools.shock > 0.0 {
        let det = shock_damage * pools.shock;
        apply_direct_damage(health, det, true);
        pools.shock = 0.0;
        det
    } else {
        0.0
    };
    ShockTickResult {
        triggers_fired,
        trigger_damage_total,
        detonation_damage,
        remaining_shock: pools.shock,
    }
}

/// Consumes the status visual-effect RNG draw.
pub fn status_vfx_draw(rng: &mut impl Random) -> i64 {
    draws::int_range(rng, 1, 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quirks::QuirkSet;
    use std::num::NonZeroU32;

    fn clock(speed: Speed) -> Clock {
        Clock {
            room_speed: NonZeroU32::new(60).unwrap(),
            speed,
            quirks: QuirkSet::default(),
        }
    }

    #[test]
    fn burn_intervals_with_staff_of_zeus_take_min_across_staffs() {
        let c1 = clock(Speed::Normal);
        let c2 = clock(Speed::Double);
        assert_eq!(burn_interval_with_staffs(c1, []), 30.0);
        assert_eq!(burn_interval_with_staffs(c2, []), 15.0);
        assert_eq!(burn_interval_with_staffs(c1, [0]), 24.0);
        assert_eq!(burn_interval_with_staffs(c1, [1]), 20.0);
        // 30 / 1.75 = 17.14 and 8.57 frames.
        assert_eq!(burn_interval_with_staffs(c1, [2]), 17.0);
        assert_eq!(burn_interval_with_staffs(c2, [2]), 8.0);
        assert_eq!(burn_interval_with_staffs(c1, [3]), 12.0);
        assert_eq!(burn_interval_with_staffs(c2, [3]), 6.0);
        // Best staff wins (min), never stacked.
        assert_eq!(burn_interval_with_staffs(c1, [0, 3, 1]), 12.0);
    }

    #[test]
    fn burn_ticks_through_shield_decays_and_does_not_reset_when_reapplied() {
        let c1 = clock(Speed::Normal);
        let mut pools = StatusPools::default();
        let mut timers = StatusTimers::new();
        let mut hp = Health {
            hp: 100.0,
            shield: 3.0,
        };

        timers.apply_burn(&mut pools, 5.0, c1, []);
        assert_eq!(timers.burn_timer, Some(30.0));

        // Advance 10 frames, then add more Burn: the timer must not reset.
        for _ in 0..10 {
            assert!(
                timers
                    .tick_burn(&mut pools, &mut hp, false, c1, [])
                    .is_none()
            );
        }
        assert_eq!(timers.burn_timer, Some(20.0));
        timers.apply_burn(&mut pools, 2.0, c1, []);
        assert_eq!(pools.burn, 7.0);
        assert_eq!(timers.burn_timer, Some(20.0));

        // 19 more frames -> no tick; 20th frame -> ticks for 7 (3 shield + 4 HP), decays to 6.
        for _ in 0..19 {
            assert!(
                timers
                    .tick_burn(&mut pools, &mut hp, false, c1, [])
                    .is_none()
            );
        }
        let res = timers
            .tick_burn(&mut pools, &mut hp, false, c1, [])
            .expect("burn must fire on frame 30");
        assert_eq!(res.damage.shield_absorbed, 3.0);
        assert_eq!(res.damage.hp_lost, 4.0);
        assert_eq!(res.remaining_burn, 6.0);
        assert_eq!(
            hp,
            Health {
                hp: 96.0,
                shield: 0.0
            }
        );
        assert_eq!(timers.burn_timer, Some(30.0));
    }

    #[test]
    fn poison_bypasses_shield_and_never_decays() {
        let c2 = clock(Speed::Double);
        let mut pools = StatusPools::default();
        let mut timers = StatusTimers::new();
        let mut hp = Health {
            hp: 50.0,
            shield: 100.0,
        };

        timers.apply_poison(&mut pools, 12.0, c2);
        assert_eq!(timers.poison_timer, Some(30.0));

        for _ in 0..29 {
            assert!(timers.tick_poison(&mut pools, &mut hp, false, c2).is_none());
        }
        let res = timers
            .tick_poison(&mut pools, &mut hp, false, c2)
            .expect("poison must fire on frame 30 at 2x");
        assert_eq!(res.damage.shield_absorbed, 0.0);
        assert_eq!(res.damage.hp_lost, 12.0);
        assert_eq!(res.remaining_poison, 12.0);
        assert_eq!(
            hp,
            Health {
                hp: 38.0,
                shield: 100.0
            }
        );
        assert_eq!(timers.poison_timer, Some(30.0));
    }

    #[test]
    fn shock_staff_of_zeus_triggers_and_three_star_detonation() {
        let c1 = clock(Speed::Normal);
        assert_eq!(shock_triggers_per_tick([]), (1, false));
        assert_eq!(shock_triggers_per_tick([0]), (2, false));
        assert_eq!(shock_triggers_per_tick([1]), (3, false));
        assert_eq!(shock_triggers_per_tick([2]), (4, false));
        assert_eq!(shock_triggers_per_tick([3]), (5, true));
        assert_eq!(shock_triggers_per_tick([0, 2, 1]), (4, false));

        // 8 Shock stacks vs 3-star Staff of Zeus: 5 standard triggers (100 dmg) +
        // detonation of remaining 3 stacks (60 dmg), clearing Shock to 0.
        let mut pools = StatusPools::default();
        let mut timers = StatusTimers::new();
        let mut hp = Health {
            hp: 200.0,
            shield: 50.0,
        };
        timers.apply_shock(&mut pools, 8.0, c1);
        for _ in 0..59 {
            assert!(
                timers
                    .tick_shock(&mut pools, &mut hp, BASE_SHOCK_DAMAGE, false, c1, [3])
                    .is_none()
            );
        }
        let res = timers
            .tick_shock(&mut pools, &mut hp, BASE_SHOCK_DAMAGE, false, c1, [3])
            .expect("shock fires on frame 60");
        assert_eq!(res.triggers_fired, 5);
        assert_eq!(res.trigger_damage_total, 100.0);
        assert_eq!(res.detonation_damage, 60.0);
        assert_eq!(res.remaining_shock, 0.0);
        assert_eq!(
            hp,
            Health {
                hp: 90.0,
                shield: 0.0
            }
        );
        assert_eq!(timers.shock_timer, None);
    }

    #[test]
    fn frozen_skips_ticking_and_rearming_all_timed_statuses() {
        let c1 = clock(Speed::Normal);
        let mut pools = StatusPools {
            burn: 5.0,
            poison: 5.0,
            bleed: 0.0,
            shock: 5.0,
        };
        let mut timers = StatusTimers {
            burn_timer: Some(1.0),
            poison_timer: Some(1.0),
            shock_timer: Some(1.0),
        };
        let mut hp = Health {
            hp: 100.0,
            shield: 0.0,
        };
        assert!(
            timers
                .tick_burn(&mut pools, &mut hp, true, c1, [])
                .is_none()
        );
        assert!(timers.tick_poison(&mut pools, &mut hp, true, c1).is_none());
        assert!(
            timers
                .tick_shock(&mut pools, &mut hp, BASE_SHOCK_DAMAGE, true, c1, [])
                .is_none()
        );
        assert_eq!(hp.hp, 100.0);
        assert_eq!(timers.burn_timer, None);
        assert_eq!(timers.poison_timer, None);
        assert_eq!(timers.shock_timer, None);
    }

    #[test]
    fn cleanse_order_flat_and_ratio() {
        assert_eq!(
            CLEANSE_ORDER,
            [
                StatusKind::Burn,
                StatusKind::Poison,
                StatusKind::Bleed,
                StatusKind::Shock,
            ]
        );

        let mut pools = StatusPools {
            burn: 10.0,
            poison: 4.0,
            bleed: 7.0,
            shock: 0.0,
        };
        let flat = cleanse_flat(&mut pools, 5.0);
        assert_eq!(
            flat.ordered(),
            [
                (StatusKind::Burn, 5.0),
                (StatusKind::Poison, 4.0),
                (StatusKind::Bleed, 5.0),
                (StatusKind::Shock, 0.0),
            ]
        );
        assert_eq!(
            pools,
            StatusPools {
                burn: 5.0,
                poison: 0.0,
                bleed: 2.0,
                shock: 0.0,
            }
        );

        let mut pools2 = StatusPools {
            burn: 10.0,
            poison: 5.0,
            bleed: 3.0,
            shock: 2.0,
        };
        // Protector 0★ (keep 0.8 = remove 20%)
        let ratio = cleanse_ratio(&mut pools2, 0.8);
        assert_eq!(
            pools2,
            StatusPools {
                burn: 8.0,
                poison: 4.0,
                bleed: 2.0, // round_ties_even(2.4) = 2.0
                shock: 2.0, // round_ties_even(1.6) = 2.0
            }
        );
        assert_eq!(ratio.total_removed(), 4.0);
    }
}
