//! Sudden Death state machine.

use crate::mechanics::damage::{DamageResult, Health, apply_direct_damage};
use crate::quirks::GameQuirk;
use crate::timeline::tick::{Clock, Speed};

/// Initial bar width.
pub const INITIAL_COUNTDOWN: f64 = 370.0;

/// Initial per-tick damage.
pub const INITIAL_DAMAGE: f64 = 2.0;

/// Initial tick countdown in frames.
pub const INITIAL_TIMER_FRAMES: f64 = 60.0;

/// Tolerance of the game's number comparisons. A bar this close to empty counts as empty: at
/// 90 FPS and 1x, 1110 steps of a third leave a `f64` remainder above zero.
const COMPARE_EPSILON: f64 = 1e-5;

/// Damage delivered on a single Sudden Death tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SuddenDeathTick {
    pub damage: f64,
    pub enemy: DamageResult,
    pub player: DamageResult,
}

/// Sudden Death state machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SuddenDeathState {
    /// Set to `true` once `intro_remaining <= 0`.
    pub start: bool,
    /// Set to `true` when combat starts.
    pub intro_running: bool,
    /// Pre-bar countdown.
    pub intro_remaining: f64,
    /// Countdown bar width.
    pub countdown_remaining: f64,
    /// `0.25` at 1×, `0.5` at 2×.
    pub countdown_rate: f64,
    /// Current per-tick damage.
    pub damage: f64,
    /// Counter `0..=3` tracking the 4 ticks per damage tier.
    pub hits_in_tier: u8,
    /// Tick countdown in frames.
    pub timer: f64,
    /// Stops all further Sudden Death ticks.
    pub disabled: bool,
}

impl SuddenDeathState {
    /// Creates a new `SuddenDeathState` initialized for `clock` (`intro_running = false`).
    pub fn new(clock: Clock) -> Self {
        Self {
            start: false,
            intro_running: false,
            intro_remaining: clock.rate() * 15.0,
            countdown_remaining: INITIAL_COUNTDOWN,
            countdown_rate: Self::countdown_rate_for(clock.speed),
            damage: INITIAL_DAMAGE,
            hits_in_tier: 0,
            timer: if clock.quirks.has(GameQuirk::SuddenDeathStartIgnores2x) {
                INITIAL_TIMER_FRAMES
            } else {
                INITIAL_TIMER_FRAMES / clock.speedup()
            },
            disabled: false,
        }
    }

    /// Creates a new `SuddenDeathState` with `intro_running = true` (combat started).
    ///
    /// The countdown already runs on tick 0, the tick that starts the fight, while the simulator
    /// steps from tick 1. That first step counts at the 1x rate at both speeds, because the 2x rate
    /// only applies shortly after the start. At 2x it is half a step and does not move the first
    /// damage.
    pub fn started(clock: Clock) -> Self {
        let mut s = Self::new(clock);
        s.intro_running = true;
        s.intro_remaining -= Self::countdown_rate_for(Speed::Normal) * 4.0;
        s
    }

    pub const fn countdown_rate_for(speed: Speed) -> f64 {
        match speed {
            Speed::Normal => 0.25,
            Speed::Double => 0.5,
        }
    }

    /// Updates `countdown_rate` on speed toggles.
    pub fn on_speed_toggle(&mut self, speed: Speed) {
        self.countdown_rate = Self::countdown_rate_for(speed);
    }

    /// Whether the next step only counts down and deals no damage.
    pub fn waits(&self) -> bool {
        self.disabled || self.timer > 0.0
    }

    /// Advances up to `limit` waiting ticks without dealing damage.
    ///
    /// Leaves the exact same state as stepping tick by tick while `self.waits()` holds.
    pub(crate) fn skip_waiting(&mut self, clock: Clock, limit: u32) -> u32 {
        if self.disabled {
            return limit;
        }
        let mut count = 0;
        let is_exact = |value: f64, scale: f64| {
            let scaled = value * scale;
            value.abs() < 1e9 && scaled.trunc() == scaled
        };
        while count < limit && self.waits() {
            let remaining = limit - count;

            // Phase 1: pre-bar delay.
            if self.intro_remaining > 0.0 && self.intro_running {
                let step = self.countdown_rate * 4.0;
                if is_exact(self.intro_remaining, 2.0)
                    && is_exact(step, 2.0)
                    && self.intro_remaining > step
                {
                    let k = ((self.intro_remaining / step).ceil() as u32 - 1).min(remaining);
                    if k > 0 {
                        self.intro_remaining -= f64::from(k) * step;
                        count += k;
                        continue;
                    }
                }
                self.intro_remaining -= step;
                if self.intro_remaining <= 0.0 {
                    self.start = true;
                    self.intro_running = false;
                } else {
                    count += 1;
                    continue;
                }
            }

            // Phase 2: bar shrink.
            if self.start && self.countdown_remaining > COMPARE_EPSILON {
                let step = self.countdown_rate * clock.tick_scale();
                let available = self.countdown_remaining - COMPARE_EPSILON;
                if is_exact(self.countdown_remaining, 4.0)
                    && is_exact(step, 4.0)
                    && available > step
                {
                    let k = ((available / step).ceil() as u32 - 1).min(remaining);
                    if k > 0 && self.countdown_remaining - f64::from(k) * step > COMPARE_EPSILON {
                        self.countdown_remaining -= f64::from(k) * step;
                        count += k;
                        continue;
                    }
                }
                self.countdown_remaining -= step;
                if self.countdown_remaining > COMPARE_EPSILON {
                    count += 1;
                    continue;
                }
            }

            // Phase 3: damage countdown (`self.timer > 0.0` is guaranteed by `self.waits()`).
            if self.countdown_remaining <= COMPARE_EPSILON {
                if is_exact(self.timer, 2.0) {
                    let k = (self.timer.ceil() as u32).min(remaining);
                    self.timer -= f64::from(k);
                    count += k;
                } else {
                    self.timer -= 1.0;
                    count += 1;
                }
                continue;
            }

            return limit;
        }
        count
    }

    /// Advances Sudden Death by one frame.
    ///
    /// A phase that finishes hands over to the next one within the same frame.
    pub fn step(
        &mut self,
        clock: Clock,
        enemy: &mut Health,
        player: &mut Health,
    ) -> Option<SuddenDeathTick> {
        if self.disabled {
            return None;
        }

        // Phase 1: pre-bar delay
        if self.intro_remaining > 0.0 && self.intro_running {
            self.intro_remaining -= self.countdown_rate * 4.0;
            if self.intro_remaining <= 0.0 {
                self.start = true;
                self.intro_running = false;
            } else {
                return None;
            }
        }

        // Phase 2: bar shrink
        if self.start && self.countdown_remaining > COMPARE_EPSILON {
            self.countdown_remaining -= self.countdown_rate * clock.tick_scale();
            if self.countdown_remaining > COMPARE_EPSILON {
                return None;
            }
        }

        // Phase 3: damage ticks
        if self.countdown_remaining <= COMPARE_EPSILON {
            if self.timer > 0.0 {
                self.timer -= 1.0;
                return None;
            }
            let dmg = self.damage;
            let mut next_timer = clock.rate() / 2.0;
            if clock.speed == Speed::Double {
                next_timer /= 2.0;
            }
            // The frame that deals the damage does not count down, which adds one to every wait.
            if !clock.quirks.has(GameQuirk::SuddenDeathTickOverhead) {
                next_timer -= 1.0;
            }
            self.timer = next_timer;

            let enemy_res = apply_direct_damage(enemy, dmg, false);
            let player_res = apply_direct_damage(player, dmg, false);

            if self.hits_in_tier < 3 {
                self.hits_in_tier += 1;
            } else {
                self.hits_in_tier = 0;
                self.damage *= 2.0;
            }

            return Some(SuddenDeathTick {
                damage: dmg,
                enemy: enemy_res,
                player: player_res,
            });
        }

        None
    }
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
    fn bar_empties_after_1110_steps_at_90_fps() {
        let clock = Clock {
            room_speed: NonZeroU32::new(90).unwrap(),
            ..clock(Speed::Normal)
        };
        let mut sudden_death = SuddenDeathState::started(clock);
        let mut health = [1000.0, 1000.0].map(|hp| Health { hp, shield: 0.0 });
        let [enemy, player] = &mut health;
        let first = (1..).find(|_| sudden_death.step(clock, enemy, player).is_some());
        // The delay ends on frame 1349, where the bar takes its first of 1110 steps. It is empty
        // on frame 2458, where the timer takes its first of 60.
        assert_eq!(first, Some(2518));
    }

    #[test]
    fn sudden_death_first_tick_1698_at_1x_with_exact_periods() {
        // 1x: first tick at 1698, steady-state period 31f.
        let c1 = clock(Speed::Normal);
        let mut sd1 = SuddenDeathState::started(c1);
        let mut e1 = Health {
            hp: 1000.0,
            shield: 10.0,
        };
        let mut p1 = Health {
            hp: 1000.0,
            shield: 10.0,
        };

        let mut ticks_1x = Vec::new();
        for frame in 1..=2000 {
            if let Some(tick) = sd1.step(c1, &mut e1, &mut p1) {
                ticks_1x.push((frame, tick));
            }
        }
        assert_eq!(ticks_1x[0].0, 1698);
        assert_eq!(ticks_1x[1].0, 1729); // +31
        assert_eq!(ticks_1x[2].0, 1760); // +31
        assert_eq!(ticks_1x[3].0, 1791); // +31
        assert_eq!(ticks_1x[4].0, 1822); // +31

        // Damage doubles every 4th tick: 2, 2, 2, 2, 4, 4, 4, 4, 8...
        let dmgs_1x: Vec<f64> = ticks_1x.iter().take(9).map(|(_, t)| t.damage).collect();
        assert_eq!(dmgs_1x, vec![2.0, 2.0, 2.0, 2.0, 4.0, 4.0, 4.0, 4.0, 8.0]);

        // Blocked by shield and counts_toward_totals == false.
        assert_eq!(ticks_1x[0].1.enemy.shield_absorbed, 2.0);
        assert_eq!(ticks_1x[0].1.enemy.hp_lost, 0.0);
        assert!(!ticks_1x[0].1.enemy.counts_toward_totals);
        assert!(!ticks_1x[0].1.player.counts_toward_totals);
    }

    #[test]
    fn sudden_death_first_tick_879_at_2x_with_exact_periods() {
        // 2x: first tick at 879, steady-state period 16f.
        let c2 = clock(Speed::Double);
        let mut sd2 = SuddenDeathState::started(c2);
        let mut e2 = Health {
            hp: 1000.0,
            shield: 0.0,
        };
        let mut p2 = Health {
            hp: 1000.0,
            shield: 0.0,
        };

        let mut ticks_2x = Vec::new();
        for frame in 1..=1000 {
            if let Some(tick) = sd2.step(c2, &mut e2, &mut p2) {
                ticks_2x.push((frame, tick));
            }
        }
        assert_eq!(ticks_2x[0].0, 879);
        assert_eq!(ticks_2x[1].0, 895); // +16
        assert_eq!(ticks_2x[2].0, 911); // +16
        assert_eq!(ticks_2x[3].0, 927); // +16
        assert_eq!(ticks_2x[4].0, 943); // +16
        assert_eq!(ticks_2x[4].1.damage, 4.0);
    }

    #[test]
    fn speed_toggle_only_updates_countdown_rate() {
        let c1 = clock(Speed::Normal);
        let mut sd = SuddenDeathState::started(c1);
        sd.timer = 40.0;
        sd.intro_remaining = 500.0;
        sd.on_speed_toggle(Speed::Double);
        assert_eq!(sd.countdown_rate, 0.5);
        assert_eq!(sd.timer, 40.0);
        assert_eq!(sd.intro_remaining, 500.0);
    }

    #[test]
    fn skip_waiting_matches_single_steps_across_rates_and_speeds() {
        for fps in [60u32, 90, 120] {
            for speed in [Speed::Normal, Speed::Double] {
                for quirks in [QuirkSet::default(), QuirkSet::NONE] {
                    let c = Clock {
                        room_speed: NonZeroU32::new(fps).unwrap(),
                        speed,
                        quirks,
                    };
                    let mut fast = SuddenDeathState::started(c);
                    let mut slow = SuddenDeathState::started(c);
                    let mut e_fast = Health {
                        hp: 10_000.0,
                        shield: 0.0,
                    };
                    let mut p_fast = e_fast;
                    let mut e_slow = e_fast;
                    let mut p_slow = e_fast;

                    for step_size in [1u32, 7, 23, 100, 500, 3000] {
                        let mut left = step_size;
                        while left > 0 {
                            let skipped = fast.skip_waiting(c, left);
                            for _ in 0..skipped {
                                assert!(slow.step(c, &mut e_slow, &mut p_slow).is_none());
                            }
                            assert_eq!(fast, slow, "fps={fps} speed={speed:?} skipped={skipped}");
                            left -= skipped;
                            if left > 0 {
                                let a = fast.step(c, &mut e_fast, &mut p_fast);
                                let b = slow.step(c, &mut e_slow, &mut p_slow);
                                assert_eq!(a, b);
                                assert_eq!(fast, slow);
                                left -= 1;
                            }
                        }
                    }
                }
            }
        }
    }
}
