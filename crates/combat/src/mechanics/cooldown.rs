//! Cooldown floors, Time Slot step, and Freeze pause mechanics.

use crate::quirks::GameQuirk;
use crate::timeline::tick::{Clock, Speed};

/// Lower floor for base cooldown.
pub const BASE_COOLDOWN_FLOOR: f64 = 1.0;

/// Cooldown in seconds of an Astral Hammer that keeps its short cooldown.
pub const SHORT_COOLDOWN: f64 = 0.5;

/// Lower floor for Time Slot cooldown reduction.
pub const SLOT_TIME_FLOOR: f64 = 0.1;

/// The game treats cooldowns as equal if they differ by no more than this.
const COOLDOWN_TOLERANCE: f64 = 0.000_01;

/// Raises `cd` to `floor` unless it is already that close to it.
///
/// A cooldown a rounding error below the floor stays there, which costs its timer a whole frame.
fn raise_to_floor(cd: f64, floor: f64) -> f64 {
    if floor - cd > COOLDOWN_TOLERANCE {
        floor
    } else {
        cd
    }
}

/// Enforces the minimum base cooldown.
pub fn clamp_base_cooldown(cd: f64) -> f64 {
    raise_to_floor(cd, BASE_COOLDOWN_FLOOR)
}

/// Enforces the active cooldown floor.
pub fn clamp_active_cooldown(cd: f64, speed: Speed, keeps_short_cooldown: bool) -> f64 {
    let floor = match (speed, keeps_short_cooldown) {
        (Speed::Normal, false) => 1.0,
        (Speed::Double, false) => 0.5,
        (Speed::Normal, true) => 0.5,
        (Speed::Double, true) => 0.25,
    };
    raise_to_floor(cd, floor)
}

/// Time Slot per-step cooldown reduction.
pub fn slot_time_step(cd: f64) -> f64 {
    (cd - (cd * 0.5).round_ties_even() / 10.0).max(SLOT_TIME_FLOOR)
}

/// Computes initial `(cooldown_timer, active_cooldown)`.
pub fn initial_cooldown_setup(active_cooldown: f64, clock: Clock) -> (f64, f64) {
    let mut cooldown_timer = clock.timer_frames(active_cooldown * clock.rate());
    let mut active = active_cooldown;
    if clock.speed == Speed::Double {
        (cooldown_timer, active) = halve_cooldown(cooldown_timer, active, clock);
    }
    (cooldown_timer, active)
}

/// Halves a cooldown timer and the active cooldown for 2x speed.
pub fn halve_cooldown(cooldown_timer: f64, active_cooldown: f64, clock: Clock) -> (f64, f64) {
    let timer = clock.timer_frames(cooldown_timer / 2.0);
    (timer, active_cooldown / 2.0)
}

/// Cooldown timer value after an activation.
pub fn restart_cooldown_timer(active_cooldown: f64, clock: Clock) -> f64 {
    clock.timer_frames(active_cooldown * clock.rate())
}

/// Shortens a running cooldown timer by `frames`. Negative values extend it.
pub fn shorten_cooldown_timer(cooldown_timer: f64, frames: f64, clock: Clock) -> f64 {
    clock.timer_frames(cooldown_timer - frames).max(0.0)
}

/// Duration of a refreshed Freeze in frames.
pub fn freeze_refresh_duration(clock: Clock) -> f64 {
    clock.timer_frames(2.0 * clock.rate() / clock.speedup())
}

/// Pauses an active cooldown timer for one frame while frozen.
pub fn freeze_pause_cooldown(cooldown_timer: Option<f64>) -> Option<f64> {
    cooldown_timer.map(|v| v + 1.0)
}

/// Per-item Freeze status.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FreezeState {
    pub remaining_frames: Option<f64>,
}

impl FreezeState {
    pub const fn new() -> Self {
        Self {
            remaining_frames: None,
        }
    }

    /// Applies Freeze or refreshes its duration.
    pub fn apply_or_refresh(&mut self, clock: Clock) {
        let ignores_speed = !self.is_frozen() && clock.quirks.has(GameQuirk::FreshFreezeIgnores2x);
        self.remaining_frames = Some(if ignores_speed {
            clock.timer_frames(2.0 * clock.rate())
        } else {
            freeze_refresh_duration(clock)
        });
    }

    pub fn is_frozen(&self) -> bool {
        self.remaining_frames.is_some_and(|v| v > 0.0)
    }

    /// Advances Freeze duration by one frame, returning `true` when it expires.
    pub fn tick_timer(&mut self) -> bool {
        let Some(rem) = self.remaining_frames else {
            return false;
        };
        let next = rem - 1.0;
        if next <= 0.0 {
            self.remaining_frames = None;
            true
        } else {
            self.remaining_frames = Some(next);
            false
        }
    }

    /// Scales remaining Freeze frames on speed toggles.
    pub fn scale_for_speed_toggle(&mut self, from: Speed, to: Clock) {
        if let Some(rem) = self.remaining_frames.as_mut() {
            match (from, to.speed) {
                (Speed::Normal, Speed::Double) => *rem = to.timer_frames(*rem / 2.0),
                (Speed::Double, Speed::Normal) => *rem *= 2.0,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mechanics::multicast::CastQueue;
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
    fn cooldown_floors_and_astral_hammer_override() {
        assert_eq!(clamp_base_cooldown(0.4), 1.0);
        assert_eq!(clamp_base_cooldown(2.5), 2.5);

        assert_eq!(clamp_active_cooldown(0.3, Speed::Normal, false), 1.0);
        assert_eq!(clamp_active_cooldown(0.3, Speed::Double, false), 0.5);
        assert_eq!(clamp_active_cooldown(0.3, Speed::Normal, true), 0.5);
        assert_eq!(clamp_active_cooldown(0.1, Speed::Double, true), 0.25);
        assert_eq!(clamp_active_cooldown(0.8, Speed::Double, false), 0.8);
    }

    #[test]
    fn a_cooldown_just_below_the_floor_stays_and_runs_one_frame_shorter() {
        let almost = 0.999_999_999_999_998_2;
        assert_eq!(clamp_base_cooldown(almost), almost);
        assert_eq!(clamp_base_cooldown(0.999_98), 1.0);

        let running = clamp_active_cooldown(almost / 2.0, Speed::Double, false);
        assert_eq!(running, almost / 2.0);
        assert_eq!(restart_cooldown_timer(running, clock(Speed::Double)), 29.0);
        assert_eq!(restart_cooldown_timer(0.5, clock(Speed::Double)), 30.0);
    }

    #[test]
    fn cooldown_timer_changes_cut_off_partial_frames() {
        assert_eq!(
            shorten_cooldown_timer(100.0, 30.4, clock(Speed::Normal)),
            69.0
        );
        assert_eq!(
            shorten_cooldown_timer(100.0, -30.4, clock(Speed::Normal)),
            130.0
        );
        assert_eq!(
            shorten_cooldown_timer(10.0, 30.0, clock(Speed::Normal)),
            0.0
        );
        let (timer, active) = initial_cooldown_setup(4.1, clock(Speed::Double));
        assert_eq!((timer, active), (122.0, 2.05));
        assert_eq!(restart_cooldown_timer(active, clock(Speed::Double)), 122.0);
    }

    #[test]
    fn slot_time_step_reduces_and_floors_at_point_one() {
        // 4.0 - round(2.0)/10 = 3.8
        assert!((slot_time_step(4.0) - 3.8).abs() < 1e-12);
        // Very small cooldown floors at 0.1
        assert_eq!(slot_time_step(0.05), 0.1);
    }

    #[test]
    fn freeze_pauses_cooldown_only_and_leaves_multicast_running() {
        let c1 = clock(Speed::Normal);
        let c2 = clock(Speed::Double);
        assert_eq!(freeze_refresh_duration(c1), 120.0);
        assert_eq!(freeze_refresh_duration(c2), 60.0);

        // A new Freeze lasts 120 frames at both speeds. A refresh replaces the rest of it.
        let mut fast = FreezeState::new();
        fast.apply_or_refresh(c2);
        assert_eq!(fast.remaining_frames, Some(120.0));
        fast.apply_or_refresh(c2);
        assert_eq!(fast.remaining_frames, Some(60.0));

        let mut freeze = FreezeState::new();
        freeze.apply_or_refresh(c1);
        assert!(freeze.is_frozen());

        // Simulate 6 frames of freeze: cooldown_timer stays paused via +1 / -1, while
        // multicast_timer in CastQueue still drains and fires on frame 6.
        let mut cooldown_timer = Some(100.0);
        let mut queue = CastQueue::new();
        queue.queue_trigger(1, 0, c1, true);

        let mut multicast_fired = false;
        for _ in 0..6 {
            if queue.tick_multicast_beat() {
                multicast_fired = true;
            }
            if freeze.is_frozen() {
                cooldown_timer = freeze_pause_cooldown(cooldown_timer);
            }
            // Normal per-frame decrement
            cooldown_timer = cooldown_timer.map(|v| v - 1.0);
            freeze.tick_timer();
        }
        assert!(multicast_fired, "Freeze must not pause multicast timer");
        assert_eq!(
            cooldown_timer,
            Some(100.0),
            "Freeze must pause cooldown timer"
        );
        assert_eq!(freeze_pause_cooldown(None), None);
    }

    #[test]
    fn freeze_refreshes_without_stacking() {
        let c1 = clock(Speed::Normal);
        let mut freeze = FreezeState::new();
        freeze.apply_or_refresh(c1);
        for _ in 0..50 {
            assert!(!freeze.tick_timer());
        }
        assert_eq!(freeze.remaining_frames, Some(70.0));
        freeze.apply_or_refresh(c1);
        assert_eq!(freeze.remaining_frames, Some(120.0));
    }
}
