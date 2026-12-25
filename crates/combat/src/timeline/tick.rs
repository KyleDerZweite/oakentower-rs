use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Normal,
    Double,
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub room_speed: NonZeroU32,
    pub speed: Speed,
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
}

/// Cuts a timer value down to whole frames.
///
/// Every countdown stores whole frames and cuts off the fraction on each write.
/// The product is not rounded first: 4.1 s at 60 FPS is just below 246 frames
/// in `f64` and runs for 245.
pub fn whole_frames(frames: f64) -> f64 {
    frames.trunc()
}

/// Independent countdown timers.
#[derive(Clone, Debug)]
pub struct Timers<const N: usize>(pub [i32; N]);

impl<const N: usize> Default for Timers<N> {
    fn default() -> Self {
        Self([-1; N])
    }
}

impl<const N: usize> Timers<N> {
    pub fn advance(&mut self, index: usize) -> bool {
        let cell = &mut self.0[index];
        if *cell < 0 {
            return false;
        }
        *cell -= 1;
        *cell == 0
    }
}

#[test]
fn timer_rearms_and_zero_expires_without_a_callback() {
    let mut timers = Timers::<4>::default();
    timers.0[3] = 1;
    assert!(timers.advance(3));
    assert_eq!(timers.0[3], 0);
    timers.0[3] = 2;
    assert!(!timers.advance(3));
    assert!(timers.advance(3));
    assert!(!timers.advance(3));
    assert_eq!(timers.0[3], -1);
}
