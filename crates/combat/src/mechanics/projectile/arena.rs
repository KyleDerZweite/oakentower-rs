//! Positions, distances and directions in the arena.

use oakentower_model::{SpriteBBox, Team};
use oakentower_rng::{Random, draws};

use crate::timeline::tick::Clock;

/// Arena dimensions (`1366 x 768`).
pub const ARENA_WIDTH: f64 = 1366.0;
pub const ARENA_HEIGHT: f64 = 768.0;
pub const ARENA_MID_X: f64 = ARENA_WIDTH / 2.0;

/// Tower center positions in the arena.
pub const PLAYER_TOWER_POS: Point = {
    let (x, y) = oakentower_model::tower_position(Team::Player);
    Point { x, y }
};
pub const ENEMY_TOWER_POS: Point = {
    let (x, y) = oakentower_model::tower_position(Team::Enemy);
    Point { x, y }
};

/// Target X of projectiles that fly straight.
pub const PLAYER_LINEAR_TARGET_X: f64 = 1005.0;
pub const ENEMY_LINEAR_TARGET_X: f64 = 350.0;

/// Target X of projectiles that fly in an arc, except `ThrownBottle`.
pub const PLAYER_CURVE_TARGET_X: f64 = 1025.0;
pub const ENEMY_CURVE_TARGET_X: f64 = 330.0;

/// Target X of projectiles that fly straight.
pub const fn linear_target_x(team: Team) -> f64 {
    match team {
        Team::Player => PLAYER_LINEAR_TARGET_X,
        Team::Enemy => ENEMY_LINEAR_TARGET_X,
    }
}

/// Target X of projectiles that fly in an arc, except `ThrownBottle`.
pub const fn curve_target_x(team: Team) -> f64 {
    match team {
        Team::Player => PLAYER_CURVE_TARGET_X,
        Team::Enemy => ENEMY_CURVE_TARGET_X,
    }
}

/// Static arena slot coordinates for indices `0..6`.
pub const fn slot_position(team: Team, slot_index: u16) -> Option<Point> {
    match oakentower_model::slot_position(team, slot_index) {
        Some((x, y)) => Some(Point { x, y }),
        None => None,
    }
}

/// Frame duration used for spin. All other motion depends on the tick rate only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTiming {
    pub delta_time_us: f64,
}

impl FrameTiming {
    /// Deterministic ideal timing matching `clock.room_speed`.
    pub fn from_clock(clock: Clock) -> Self {
        Self {
            delta_time_us: 1_000_000.0 / clock.rate(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    /// True if the box touches the circle around `center`.
    pub fn intersects(self, center: Point, radius: f64) -> bool {
        let dx = center.x - center.x.clamp(self.min.x, self.max.x);
        let dy = center.y - center.y.clamp(self.min.y, self.max.y);
        dx * dx + dy * dy <= radius * radius
    }
}

/// Axis-aligned box around the scaled and rotated outline of `bbox`.
pub fn world_bounds(
    bbox: SpriteBBox,
    position: Point,
    xscale: f64,
    yscale: f64,
    draw_angle_deg: f64,
) -> Bounds {
    // Both ends of `bbox` are inclusive, so right and bottom extend 1 px past their index.
    let l = f64::from(bbox.left - bbox.origin_x) * xscale;
    let r = f64::from(bbox.right + 1 - bbox.origin_x) * xscale;
    let t = f64::from(bbox.top - bbox.origin_y) * yscale;
    let b = f64::from(bbox.bottom + 1 - bbox.origin_y) * yscale;

    if draw_angle_deg == 0.0 {
        return Bounds {
            min: Point {
                x: position.x + l.min(r),
                y: position.y + t.min(b),
            },
            max: Point {
                x: position.x + l.max(r),
                y: position.y + t.max(b),
            },
        };
    }

    // Counter-clockwise rotation in screen-space, Y down:
    // x' =  x * cos(a) + y * sin(a)
    // y' = -x * sin(a) + y * cos(a)
    let rad = draw_angle_deg.to_radians();
    let (sin_a, cos_a) = rad.sin_cos();
    let corners = [(l, t), (r, t), (l, b), (r, b)];
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (cx, cy) in corners {
        let rx = position.x + cx * cos_a + cy * sin_a;
        let ry = position.y - cx * sin_a + cy * cos_a;
        min_x = min_x.min(rx);
        max_x = max_x.max(rx);
        min_y = min_y.min(ry);
        max_y = max_y.max(ry);
    }
    Bounds {
        min: Point { x: min_x, y: min_y },
        max: Point { x: max_x, y: max_y },
    }
}

/// 32-bit `float` angle calculation: `atan2(-dy, dx)` converted to degrees in `[0, 360)`.
pub fn direction_degrees_f32(x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = (x2 - x1) as f32;
    let dy = (y2 - y1) as f32;
    let deg = (-dy).atan2(dx).to_degrees();
    let wrapped = if deg < 0.0 { deg + 360.0 } else { deg };
    if wrapped == 0.0 || wrapped >= 360.0 {
        0.0
    } else {
        f64::from(wrapped)
    }
}

/// Movement per tick for a given `direction_deg` and `speed` (screen-space, Y down).
#[inline]
pub fn velocity_step(direction_deg: f64, speed: f64) -> Point {
    let (sin, cos) = direction_deg.to_radians().sin_cos();
    Point {
        x: cos * speed,
        y: -sin * speed,
    }
}

#[inline]
pub(super) fn lerp(a: f64, b: f64, factor: f64) -> f64 {
    a + (b - a) * factor
}

/// Random destination Y coordinate within `[180, 575]`.
pub fn destination(x: f64, rng: &mut impl Random) -> Point {
    Point {
        x,
        y: f64::from(draws::inclusive(rng, 180, 575)),
    }
}

/// Random impact effect in `0..3`.
pub fn roll_impact_variant(rng: &mut impl Random) -> u32 {
    draws::single_word_below(rng, 3)
}

/// Impact effect X coordinate for `HeavyArrow`.
pub fn heavy_arrow_impact_x(target_x: f64, rng: &mut impl Random) -> f64 {
    target_x - 47.0 + draws::int_range(rng, -5, 5) as f64
}
