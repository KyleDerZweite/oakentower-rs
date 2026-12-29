//! Multicast and cast queue.

use crate::quirks::GameQuirk;
use crate::timeline::tick::{Clock, Speed};

/// Per-item multicast queue state.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CastQueue {
    /// Countdown frames for the cast queue timer; `None` when inactive.
    pub multicast_timer: Option<f64>,
    /// Remaining queued casts beyond the currently armed `multicast_timer` beat.
    pub queued_casts: u32,
    /// Active activation guard flag.
    pub activating: bool,
}

impl CastQueue {
    pub const fn new() -> Self {
        Self {
            multicast_timer: None,
            queued_casts: 0,
            activating: false,
        }
    }

    /// Initial cast queue beat interval in frames.
    pub fn initial_beat_frames(clock: Clock) -> f64 {
        if clock.quirks.has(GameQuirk::FirstMulticastBeatIgnores2x) {
            clock.timer_frames(0.1 * clock.rate())
        } else {
            Self::drain_beat_frames(clock)
        }
    }

    /// Subsequent cast queue drain interval in frames.
    pub fn drain_beat_frames(clock: Clock) -> f64 {
        let factor = match clock.speed {
            Speed::Normal => 0.1,
            Speed::Double => 0.05,
        };
        clock.timer_frames(factor * clock.rate())
    }

    /// Returns `true` when the cast queue timer is currently armed (`> 0`).
    pub fn is_armed(&self) -> bool {
        self.multicast_timer.is_some_and(|v| v > 0.0)
    }

    /// Enqueues triggered casts onto the multicast queue.
    pub fn queue_trigger(
        &mut self,
        count: u32,
        bonus_multicast: u32,
        clock: Clock,
        in_combat: bool,
    ) {
        if !in_combat || count == 0 {
            return;
        }
        let mult = 1u32.saturating_add(bonus_multicast);
        let mut total = count.saturating_mul(mult);
        if !self.is_armed() {
            self.multicast_timer = Some(Self::initial_beat_frames(clock));
            total = total.saturating_sub(1);
        }
        self.queued_casts = self.queued_casts.saturating_add(total);
    }

    /// Queues casts that never run out during a fight ("trigger this infinitely").
    ///
    /// The first one fires on the next frame, even if a beat was already running.
    pub fn queue_endless(&mut self, in_combat: bool) {
        if in_combat {
            self.queued_casts = u32::MAX;
            self.multicast_timer = Some(1.0);
        }
    }

    /// Handles a natural cooldown activation, returning `true` to fire immediately.
    pub fn trigger_activation(&mut self, bonus_multicast: u32, clock: Clock) -> bool {
        if self.is_armed() {
            // Queue all (1 + bonus_multicast) casts behind the running chain.
            self.queued_casts = self
                .queued_casts
                .saturating_add(1u32.saturating_add(bonus_multicast));
            false
        } else if bonus_multicast > 0 {
            if self.activating {
                self.multicast_timer = Some(Self::initial_beat_frames(clock));
                self.queued_casts = self.queued_casts.saturating_add(bonus_multicast);
                false
            } else {
                self.multicast_timer = Some(Self::initial_beat_frames(clock));
                self.queued_casts = self
                    .queued_casts
                    .saturating_add(bonus_multicast.saturating_sub(1));
                true
            }
        } else if self.activating {
            self.multicast_timer = Some(Self::drain_beat_frames(clock));
            false
        } else {
            true
        }
    }

    /// Advances the cast queue timer by one frame, returning `true` when a cast fires.
    /// The timer then stays idle until [`Self::arm_next_beat`].
    pub fn tick_multicast_beat(&mut self) -> bool {
        let Some(remaining) = self.multicast_timer else {
            return false;
        };
        let next = remaining - 1.0;
        self.multicast_timer = (next > 0.0).then_some(next);
        next <= 0.0
    }

    /// Takes the next queued cast, if there is one, and starts its beat.
    pub fn arm_next_beat(&mut self, clock: Clock) {
        if self.queued_casts > 0 {
            self.queued_casts -= 1;
            self.multicast_timer = Some(Self::drain_beat_frames(clock));
        }
    }

    /// Clears queued casts on combat end.
    pub fn clear(&mut self) {
        self.multicast_timer = None;
        self.queued_casts = 0;
        self.activating = false;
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

    fn beat(queue: &mut CastQueue, clock: Clock) -> bool {
        let fired = queue.tick_multicast_beat();
        if fired {
            queue.arm_next_beat(clock);
        }
        fired
    }

    #[test]
    fn queue_trigger_and_multicast_beat_1x_vs_2x_asymmetry() {
        // At 1x: initial beat = 6f, subsequent beats = 6f.
        let c1 = clock(Speed::Normal);
        let mut q1 = CastQueue::new();
        q1.queue_trigger(1, 2, c1, true); // 3 total casts
        assert_eq!(q1.multicast_timer, Some(6.0));
        assert_eq!(q1.queued_casts, 2);

        let mut fire_ticks_1x = Vec::new();
        for t in 1..=25 {
            if beat(&mut q1, c1) {
                fire_ticks_1x.push(t);
            }
        }
        assert_eq!(fire_ticks_1x, vec![6, 12, 18]);
        assert!(!q1.is_armed());
        assert_eq!(q1.queued_casts, 0);

        // At 2x: initial beat is STILL 6f (unscaled), subsequent beats = 3f.
        let c2 = clock(Speed::Double);
        let mut q2 = CastQueue::new();
        q2.queue_trigger(1, 2, c2, true); // 3 total casts
        assert_eq!(q2.multicast_timer, Some(6.0));
        assert_eq!(q2.queued_casts, 2);

        let mut fire_ticks_2x = Vec::new();
        for t in 1..=25 {
            if beat(&mut q2, c2) {
                fire_ticks_2x.push(t);
            }
        }
        assert_eq!(fire_ticks_2x, vec![6, 9, 12]);
        assert!(!q2.is_armed());
        assert_eq!(q2.queued_casts, 0);
    }

    #[test]
    fn endless_casts_start_on_the_next_frame() {
        for (speed, expected) in [
            (Speed::Normal, [1, 7, 13, 19]),
            (Speed::Double, [1, 4, 7, 10]),
        ] {
            let clock = clock(speed);
            let mut queue = CastQueue::new();
            queue.queue_endless(true);
            let fires: Vec<_> = (1..=20)
                .filter(|_| beat(&mut queue, clock))
                .take(4)
                .collect();
            assert_eq!(fires, expected);
        }
        let mut queue = CastQueue::new();
        queue.queue_endless(false);
        assert_eq!(queue, CastQueue::new());
    }

    #[test]
    fn trigger_activation_multicast_produces_exact_cast_count_without_off_by_one() {
        let c2 = clock(Speed::Double);

        // bonus = 0: 1 immediate cast, no timer armed.
        let mut q0 = CastQueue::new();
        assert!(q0.trigger_activation(0, c2));
        assert_eq!(q0.multicast_timer, None);
        assert_eq!(q0.queued_casts, 0);

        // bonus = 1: 1 immediate cast + 1 queued cast at frame 6 = 2 total casts.
        let mut q1 = CastQueue::new();
        let mut fires = Vec::new();
        if q1.trigger_activation(1, c2) {
            fires.push(0);
        }
        assert_eq!(q1.multicast_timer, Some(6.0));
        assert_eq!(q1.queued_casts, 0);
        for t in 1..=15 {
            if beat(&mut q1, c2) {
                fires.push(t);
            }
        }
        assert_eq!(fires, vec![0, 6]);

        // bonus = 2 at 2x: immediate (0), initial beat (6), drain beat (9) = 3 total casts.
        let mut q2 = CastQueue::new();
        let mut fires2 = Vec::new();
        if q2.trigger_activation(2, c2) {
            fires2.push(0);
        }
        for t in 1..=15 {
            if beat(&mut q2, c2) {
                fires2.push(t);
            }
        }
        assert_eq!(fires2, vec![0, 6, 9]);
    }

    #[test]
    fn trigger_activation_appends_when_already_armed_and_prevents_nesting() {
        let c2 = clock(Speed::Double);
        let mut q = CastQueue::new();
        q.queue_trigger(1, 0, c2, true); // 1 cast at frame 6
        assert!(!q.trigger_activation(1, c2)); // appends 2 casts without firing immediately
        assert_eq!(q.multicast_timer, Some(6.0));
        assert_eq!(q.queued_casts, 2);

        let mut fires = Vec::new();
        for t in 1..=20 {
            if beat(&mut q, c2) {
                fires.push(t);
            }
        }
        assert_eq!(fires, vec![6, 9, 12]);

        q.activating = true;
        assert!(!q.trigger_activation(0, c2));
        assert_eq!(q.multicast_timer, Some(3.0));
        assert_eq!(q.queued_casts, 0);
    }
}
