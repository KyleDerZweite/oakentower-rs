//! Simulation configuration for [`crate::resolver::CombatEngine`].

use crate::mechanics::projectile::FrameTiming;
use crate::quirks::QuirkSet;

/// Default maximum combat ticks (`60 FPS * 120 seconds`).
pub const DEFAULT_MAX_TICKS: u32 = 60 * 120;

/// Configuration controlling combat simulation execution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimConfig {
    /// Hard safety ceiling on simulated frames before terminating as a draw/timeout.
    pub max_ticks: u32,
    /// Consume the random draws of visual effects in the order of the game, for a replay from a
    /// recorded random state. The other visual draws below are then ignored. Every tick draws, so
    /// none is skipped and the fight runs much slower. Leave it off for any other seed.
    pub exact_visuals: bool,
    /// Whether to consume critical and status visual-effect RNG draws.
    pub model_vfx_rng: bool,
    /// Consume extra per-activation RNG draws observed in replay alignment.
    pub model_extra_activation_rng: bool,
    /// Frame timing for projectile motion on ticks without a recorded one.
    pub frame_timing: FrameTiming,
    /// When `true`, missing PRNG state or unknown catalog slugs fail setup instead of falling back.
    pub strict_unavailable: bool,
    /// When `true`, emits `EventPhase::ProjectileStep` `Custom` events every frame a projectile flies.
    pub emit_projectile_steps: bool,
    /// When `false`, no events or tick samples are recorded. Outcomes and damage totals are unaffected.
    pub record_events: bool,
    /// Unintended game behavior to reproduce. Read once when the fight is set up.
    pub quirks: QuirkSet,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            max_ticks: DEFAULT_MAX_TICKS,
            exact_visuals: false,
            model_vfx_rng: true,
            model_extra_activation_rng: false,
            frame_timing: FrameTiming {
                delta_time_us: 1_000_000.0 / 60.0,
            },
            strict_unavailable: false,
            emit_projectile_steps: false,
            record_events: true,
            quirks: QuirkSet::default(),
        }
    }
}
