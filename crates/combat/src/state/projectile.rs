//! Runtime in-flight projectile state.

use crate::mechanics::projectile::{ActiveProjectile, Point};
use oakentower_records::Side;

/// Active projectile in flight together with its combat payload.
#[derive(Debug, Clone)]
pub struct CombatProjectile {
    pub id: u64,
    pub source_instance_id: u64,
    pub owner: Side,
    pub target_side: Side,
    pub active: ActiveProjectile,
    pub damage: f64,
    pub crit_percent: f64,
    /// Whether the cast that launched it was critical.
    pub cast_is_crit: bool,
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
    pub shield: f64,
    pub has_lifesteal: bool,
    pub parent_pos: Option<Point>,
    /// First tick on which it moves normally. It only drifts before that.
    pub first_step: u32,
    /// Tick of the launch.
    pub launch_tick: u32,
}
