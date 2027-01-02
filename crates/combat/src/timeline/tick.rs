use std::num::NonZeroU32;

use crate::quirks::{GameQuirk, QuirkSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Normal,
    Double,
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub room_speed: NonZeroU32,
    pub speed: Speed,
    pub quirks: QuirkSet,
}

impl Clock {
    pub fn rate(self) -> f64 {
        f64::from(self.room_speed.get())
    }
    pub fn tick_scale(self) -> f64 {
        120.0 / self.rate()
    }
    pub fn speedup(self) -> f64 {
        match self.speed {
            Speed::Normal => 1.0,
            Speed::Double => 2.0,
        }
    }

    /// Converts a duration in frames to the value a timer stores.
    ///
    /// The product is not rounded before the cut: 4.1 s at 60 FPS is just below 246 frames
    /// in `f64` and runs for 245.
    pub fn timer_frames(self, frames: f64) -> f64 {
        if self.quirks.has(GameQuirk::TimersTruncateToFrames) {
            frames.trunc()
        } else {
            // Only removes the `f64` error, which could delay a timer by a frame.
            (frames * 1e6).round() / 1e6
        }
    }
}
