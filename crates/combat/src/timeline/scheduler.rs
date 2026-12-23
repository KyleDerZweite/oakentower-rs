//! Frame phase scheduler orchestrating scheduled timers, main step, and end-of-tick cleanup per tick.

use crate::timeline::event::{FramePhase, ScheduledStep};

/// Fixed frame phase sequence executed on every tick.
pub const FRAME_PHASES: [FramePhase; 3] = [
    FramePhase::Scheduled,
    FramePhase::MainStep,
    FramePhase::EndStep,
];

/// Receiver driven by [`run_frame`] through the scheduled timer, main step, and cleanup phases.
pub trait FrameDriver {
    fn on_scheduled(&mut self, step: ScheduledStep);
    fn on_main_step(&mut self);
    /// Returns `true` when combat terminates during the end-of-tick cleanup phase.
    fn on_end_step(&mut self) -> bool;
}

/// Runs a single tick's phases in order.
pub fn run_frame(driver: &mut impl FrameDriver) -> bool {
    let mut ended = false;
    for phase in FRAME_PHASES {
        match phase {
            FramePhase::Scheduled => {
                for step in ScheduledStep::ALL {
                    driver.on_scheduled(step);
                }
            }
            FramePhase::MainStep => {
                driver.on_main_step();
            }
            FramePhase::EndStep => {
                ended = driver.on_end_step();
            }
        }
    }
    ended
}
