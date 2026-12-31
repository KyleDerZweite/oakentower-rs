//! Projectile motion.
//!
//! Each [`ProjectileKind`] belongs to one of five motion families: curved, linear,
//! wavy, easing toward a target speed, and constant acceleration or drag.
//! The names describe how a projectile looks or moves.
//!
//! Motion depends only on `Clock` and `FrameTiming`, never on wall-clock time.
//! `tick_scale` converts speeds given per 1/120 s to one tick.

mod active;
mod arena;
mod curve;
mod kind;

pub use active::{
    ActiveProjectile, DragAccelMotion, LerpMotion, ProjectileMotion, StepResult, WaveMotion,
};
pub use arena::{
    ARENA_HEIGHT, ARENA_MID_X, ARENA_WIDTH, Bounds, ENEMY_CURVE_TARGET_X, ENEMY_LINEAR_TARGET_X,
    ENEMY_TOWER_POS, FrameTiming, PLAYER_CURVE_TARGET_X, PLAYER_LINEAR_TARGET_X, PLAYER_TOWER_POS,
    Point, curve_target_x, destination, direction_degrees_f32, heavy_arrow_impact_x,
    linear_target_x, roll_impact_variant, slot_position, velocity_step, world_bounds,
};
pub use curve::{Arrow, ArrowKind, Completion, Curve, CurveKind, CurveStep};
pub use kind::{ProjectileFamily, ProjectileKind};
pub use oakentower_model::{SpriteBBox, Team};
