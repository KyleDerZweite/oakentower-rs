//! Projectile physics engine covering the base projectile and all
//! 38 projectile kinds across 5 motion families:
//!
//! 1. **Quadratic Bezier Curve** (10 kinds)
//! 2. **Linear Velocity** (14 kinds)
//! 3. **Sine-Wave Harmonic** (2 kinds)
//! 4. **`lerp` Speed** (5 kinds)
//! 5. **Real-`fps` Drag / Acceleration** (7 kinds)
//!
//! Movement, launch-delay setup, and arrival/impact are explicit operations driven
//! by `Clock` (`room_scale = 120.0 / room_speed`, independent of `speedup`) and
//! `FrameTiming { fps, delta_time_us }` (no wall-clock nondeterminism).

use crate::timeline::tick::Clock;
use oakentower_rng::{Random, draws};

/// Arena dimensions (`1366 x 768`).
pub const ROOM_WIDTH: f64 = 1366.0;
pub const ROOM_HEIGHT: f64 = 768.0;
pub const ROOM_MID_X: f64 = ROOM_WIDTH / 2.0;

/// Tower center positions in the arena.
pub const PLAYER_TOWER_POS: Point = Point { x: 232.0, y: 425.0 };
pub const ENEMY_TOWER_POS: Point = Point { x: 1134.0, y: 426.0 };

/// Arena slot column X coordinates.
pub const PLAYER_BACK_X: f64 = 165.0;
pub const PLAYER_FRONT_X: f64 = 305.0;
pub const ENEMY_FRONT_X: f64 = 1060.0;
pub const ENEMY_BACK_X: f64 = 1200.0;

/// Arena slot row Y coordinates (`140 px` spacing).
pub const SLOT_YS: [f64; 3] = [237.0, 377.0, 517.0];

/// Default linear target X with the measured horizontal spawn offset (`+/- 70 px`).
pub const PLAYER_LINEAR_TARGET_X: f64 = 1005.0;
pub const ENEMY_LINEAR_TARGET_X: f64 = 350.0;

/// Curve target X override on spawn and first arming tick (all curve kinds except `Molotov`).
pub const PLAYER_CURVE_TARGET_X: f64 = 1025.0;
pub const ENEMY_CURVE_TARGET_X: f64 = 330.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileTeam {
    Player = 1,
    Enemy = 2,
}

impl ProjectileTeam {
    /// Target X used by linear projectiles (`935 + 70` or `420 - 70`).
    pub const fn linear_target_x(self) -> f64 {
        match self {
            Self::Player => PLAYER_LINEAR_TARGET_X,
            Self::Enemy => ENEMY_LINEAR_TARGET_X,
        }
    }

    /// Target X overwritten by curve projectiles on spawn and first arming tick (except `Molotov`).
    pub const fn curve_target_x(self) -> f64 {
        match self {
            Self::Player => PLAYER_CURVE_TARGET_X,
            Self::Enemy => ENEMY_CURVE_TARGET_X,
        }
    }
}

/// Static arena slot coordinates for indices `0..6`.
///
/// - Player even slots (`0, 2, 4`) are the back column (`x = 165`).
/// - Player odd slots (`1, 3, 5`) are the front column (`x = 305`).
/// - Enemy even slots (`0, 2, 4`) are the front column (`x = 1060`).
/// - Enemy odd slots (`1, 3, 5`) are the back column (`x = 1200`).
pub const fn slot_position(team: ProjectileTeam, slot_index: u16) -> Option<Point> {
    if slot_index >= 6 {
        return None;
    }
    let row = (slot_index / 2) as usize;
    let is_odd = (slot_index % 2) == 1;
    let x = match (team, is_odd) {
        (ProjectileTeam::Player, false) => PLAYER_BACK_X,
        (ProjectileTeam::Player, true) => PLAYER_FRONT_X,
        (ProjectileTeam::Enemy, false) => ENEMY_FRONT_X,
        (ProjectileTeam::Enemy, true) => ENEMY_BACK_X,
    };
    Some(Point { x, y: SLOT_YS[row] })
}

/// Explicit per-frame real-time timing for Family E drag/accel and Bezier bomb spin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTiming {
    pub fps: f64,
    pub delta_time_us: f64,
}

impl FrameTiming {
    /// Deterministic ideal timing matching `clock.room_speed`.
    pub fn from_clock(clock: Clock) -> Self {
        let fps = clock.rate();
        Self {
            fps,
            delta_time_us: 1_000_000.0 / fps,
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
    /// Axis-aligned bounds model for non-precise `collision_circle`.
    pub fn intersects(self, center: Point, radius: f64) -> bool {
        let dx = center.x - center.x.clamp(self.min.x, self.max.x);
        let dy = center.y - center.y.clamp(self.min.y, self.max.y);
        dx * dx + dy * dy <= radius * radius
    }
}

/// Non-precise sprite bounding box metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteBBox {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub origin_x: i32,
    pub origin_y: i32,
}

impl SpriteBBox {
    /// Computes the axis-aligned world-space bounding box for `collision_circle`.
    pub fn world_bounds(
        self,
        position: Point,
        xscale: f64,
        yscale: f64,
        image_angle_deg: f64,
    ) -> Bounds {
        let l = f64::from(self.left - self.origin_x) * xscale;
        let r = f64::from(self.right - self.origin_x) * xscale;
        let t = f64::from(self.top - self.origin_y) * yscale;
        let b = f64::from(self.bottom - self.origin_y) * yscale;

        if image_angle_deg == 0.0 {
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
        let rad = image_angle_deg.to_radians();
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
}

/// 32-bit `float` angle calculation: `atan2(-dy, dx)` converted to degrees in `[0, 360)`.
pub fn point_direction_f32(x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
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

/// Built-in velocity step for a given `direction_deg` and `speed` (screen-space, Y down).
#[inline]
pub fn velocity_step(direction_deg: f64, speed: f64) -> Point {
    let rad = direction_deg.to_radians();
    Point {
        x: rad.cos() * speed,
        y: -rad.sin() * speed,
    }
}

#[inline]
fn lerp(a: f64, b: f64, factor: f64) -> f64 {
    a + (b - a) * factor
}

/// Random destination Y coordinate within `[180, 575]`.
pub fn destination(x: f64, rng: &mut impl Random) -> Point {
    Point {
        x,
        y: f64::from(draws::inclusive(rng, 180, 575)),
    }
}

/// Random impact sprite variant in `0..3`.
pub fn arrow_impact_sprite(rng: &mut impl Random) -> u32 {
    draws::irandom_core_single(rng, 3)
}

/// Impact effect X coordinate for `ArrowNew`.
pub fn arrow_new_impact_x(x_to: f64, rng: &mut impl Random) -> f64 {
    x_to - 47.0 + draws::irandom_range(rng, -5, 5) as f64
}

// ---------------------------------------------------------------------------
// Legacy / focused helpers preserved for existing callers & unit tests
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKind {
    Arrow,
    ArrowNew,
}

#[derive(Clone, Debug)]
pub struct Arrow {
    pub position: Point,
    target: Point,
    direction_deg: f64,
    speed: f64,
    velocity: Point,
    kind: ArrowKind,
}

impl Arrow {
    pub fn launch(
        kind: ArrowKind,
        position: Point,
        target: Point,
        base_speed: f64,
        clock: Clock,
    ) -> Option<Self> {
        let dx = target.x - position.x;
        let dy = target.y - position.y;
        let length = dx.hypot(dy);
        let speed = base_speed * clock.room_scale();
        if !length.is_finite() || length == 0.0 || !speed.is_finite() || speed < 0.0 {
            return None;
        }
        let direction_deg = point_direction_f32(position.x, position.y, target.x, target.y);
        let velocity = velocity_step(direction_deg, speed);
        Some(Self {
            kind,
            position,
            target,
            direction_deg,
            speed,
            velocity,
        })
    }

    pub fn direction_deg(&self) -> f64 {
        self.direction_deg
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn advance(&mut self) {
        self.position.x += self.velocity.x;
        self.position.y += self.velocity.y;
    }

    pub fn arrived(&self, bounds: Bounds) -> bool {
        bounds.intersects(
            self.target,
            match self.kind {
                ArrowKind::Arrow => 30.0,
                ArrowKind::ArrowNew => 40.0,
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    ArrowLauncher,
    Skybolt,
    Artillery,
    Razorleaf,
    WickedStaff,
    Bomb,
    ArsonBomb,
    BioBomb,
    HomeBrew,
    Molotov,
}

impl CurveKind {
    pub const fn completion_order(self) -> Completion {
        match self {
            Self::ArrowLauncher
            | Self::Skybolt
            | Self::Artillery
            | Self::Razorleaf
            | Self::WickedStaff => Completion::RequestAfterWrite,
            Self::Bomb | Self::ArsonBomb | Self::BioBomb | Self::HomeBrew | Self::Molotov => {
                Completion::RequestBeforeWrite
            }
        }
    }

    pub const fn collision_radius(self) -> f64 {
        match self {
            Self::HomeBrew | Self::Molotov => 10.0,
            _ => 30.0,
        }
    }

    /// True for curve kinds with a randomized vertical curve direction.
    pub const fn has_random_curve_dir(self) -> bool {
        matches!(self, Self::Artillery | Self::Razorleaf | Self::WickedStaff)
    }

    /// True for curve kinds that spin `image_angle` via `delta_time` instead of tangent angle.
    pub const fn uses_bomb_spin(self) -> bool {
        matches!(
            self,
            Self::Bomb | Self::ArsonBomb | Self::BioBomb | Self::HomeBrew | Self::Molotov
        )
    }

    /// True for curve kinds that overwrite `target_x` to `1025`/`330` on spawn and first arming tick.
    pub const fn overwrites_x_to(self) -> bool {
        !matches!(self, Self::Molotov)
    }

    /// Steady-state increment after the first arming tick (excluding `Razorleaf` dynamic deceleration).
    pub fn steady_increment(self, clock: Clock) -> f64 {
        let s = clock.room_scale();
        match self {
            Self::ArrowLauncher | Self::Skybolt | Self::Artillery => 0.015 * s,
            Self::Razorleaf => 0.04 * s,
            Self::WickedStaff => 0.02 * s,
            Self::Bomb | Self::ArsonBomb | Self::BioBomb => 0.01 * s,
            Self::HomeBrew => 0.012 * s,
            Self::Molotov => 0.012,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Flying,
    RequestBeforeWrite,
    RequestAfterWrite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveStep {
    pub position: Point,
    pub image_angle: f64,
    pub completion: Completion,
}

#[derive(Clone, Debug)]
pub struct Curve {
    start: Point,
    target: Point,
    strength: f64,
    curve_dir: f64,
    increment: f64,
    speed_end: Option<f64>,
    decel_per_step: f64,
    t: f64,
    kind: CurveKind,
}

impl Curve {
    pub fn draw_strength(rng: &mut impl Random) -> f64 {
        draws::random_range(rng, 0.5, 1.0)
    }

    pub fn draw_dir(kind: CurveKind, rng: &mut impl Random) -> f64 {
        if kind.has_random_curve_dir() {
            *draws::choose(rng, &[-1.0, 1.0]).expect("non-empty curve_dir choices")
        } else {
            -1.0
        }
    }

    /// Construct a post-launch-delay curve with default `curve_dir = -1.0`.
    /// For `Molotov` initial launch tick quirk or `Razorleaf` double-scaling, use
    /// [`Curve::set_speed`] or [`ActiveProjectile::spawn`].
    pub fn new(
        kind: CurveKind,
        start: Point,
        target: Point,
        strength: f64,
        clock: Clock,
    ) -> Option<Self> {
        Self::with_dir(kind, start, target, strength, -1.0, clock)
    }

    pub fn with_dir(
        kind: CurveKind,
        start: Point,
        target: Point,
        strength: f64,
        curve_dir: f64,
        clock: Clock,
    ) -> Option<Self> {
        if !(0.5..1.0).contains(&strength) || (curve_dir != -1.0 && curve_dir != 1.0) {
            return None;
        }
        let s = clock.room_scale();
        let increment = kind.steady_increment(clock);
        let (speed_end, decel_per_step) = if kind == CurveKind::Razorleaf {
            (Some(0.02 * s), 0.001 * s)
        } else {
            (None, 0.0)
        };
        Some(Self {
            kind,
            start,
            target,
            strength,
            curve_dir,
            increment,
            speed_end,
            decel_per_step,
            t: 0.0,
        })
    }

    /// Override the initial frame-0 speed (e.g. `Molotov` `0.012 * s`, `Artillery` `0.1 * s`,
    /// or `Razorleaf` `0.015 * s * s`).
    pub fn set_speed(&mut self, speed: f64) {
        self.increment = speed;
    }

    pub fn speed(&self) -> f64 {
        self.increment
    }

    pub fn t(&self) -> f64 {
        self.t
    }

    pub fn curve_dir(&self) -> f64 {
        self.curve_dir
    }

    /// Applies the first-arming adjustments (resets `start` to `current_pos`,
    /// overwrites `target.x` for kinds that do so, and resets speed where overridden).
    pub fn apply_arming_timer(&mut self, current_pos: Point, team: ProjectileTeam, clock: Clock) {
        self.start = current_pos;
        if self.kind.overwrites_x_to() {
            self.target.x = team.curve_target_x();
        }
        let s = clock.room_scale();
        match self.kind {
            CurveKind::ArrowLauncher | CurveKind::Skybolt | CurveKind::Artillery => {
                self.increment = 0.015 * s;
            }
            CurveKind::HomeBrew => {
                self.increment = 0.012 * s;
            }
            CurveKind::Molotov => {
                // Molotov initial launch tick uses room-scaled step before switching to fixed step.
                self.increment = 0.012;
            }
            CurveKind::Razorleaf
            | CurveKind::WickedStaff
            | CurveKind::Bomb
            | CurveKind::ArsonBomb
            | CurveKind::BioBomb => {}
        }
    }

    /// Advances `t` by one step and evaluates the quadratic Bezier curve.
    /// Caller performs `collision_circle(target, R)` pre-check BEFORE calling `step()`.
    pub fn step(&mut self) -> CurveStep {
        if let Some(speed_end) = self.speed_end
            && self.increment > speed_end
        {
            self.increment -= self.decel_per_step;
        }
        self.t += self.increment;
        let completion = if self.t < 1.0 {
            Completion::Flying
        } else {
            let order = self.kind.completion_order();
            if order == Completion::RequestAfterWrite {
                self.t = 1.0;
            }
            order
        };
        let t = self.t;
        let u = 1.0 - t;
        let cx = (self.start.x + self.target.x) * 0.5;
        let cy = (self.start.y + self.target.y) * 0.5 + 100.0 * self.strength * self.curve_dir;
        let x = u * u * self.start.x + 2.0 * u * t * cx + t * t * self.target.x;
        let y = u * u * self.start.y + 2.0 * u * t * cy + t * t * self.target.y;
        let dx = 2.0 * u * (cx - self.start.x) + 2.0 * t * (self.target.x - cx);
        let dy = 2.0 * u * (cy - self.start.y) + 2.0 * t * (self.target.y - cy);
        let image_angle = point_direction_f32(0.0, 0.0, dx, dy);
        CurveStep {
            position: Point { x, y },
            image_angle,
            completion,
        }
    }
}

// ---------------------------------------------------------------------------
// Complete 38-class unified projectile engine (5 physics families)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileFamily {
    Curve,
    Linear,
    Wave,
    Lerp,
    DragAccel,
}

/// All 38 projectile kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectileKind {
    // Family A: Quadratic Bezier Curve (10)
    ArrowLauncher,
    Skybolt,
    Artillery,
    Razorleaf,
    WickedStaff,
    Bomb,
    ArsonBomb,
    BioBomb,
    HomeBrew,
    Molotov,
    // Family B: Linear Velocity (14)
    Arrow,
    ArrowBat,
    ArrowDragon,
    ArrowNew,
    ArrowStorm,
    Dagger,
    DarkBall,
    Ice,
    MagicBall,
    Meteor,
    MythicBall,
    Rainbow,
    SkyboltLinear,
    BombCannon,
    // Family C: Sine-Wave Harmonic (2)
    Node,
    Wasp,
    // Family D: lerp Speed (5)
    Bite,
    Blob,
    Butterfly,
    Skull,
    Wind,
    // Family E: Real-fps Drag / Acceleration (7)
    Banana,
    Card,
    Hex,
    Moon,
    Snowflake,
    Star,
    DarkHand,
}

impl ProjectileKind {
    pub const ALL: [Self; 38] = [
        Self::ArrowLauncher,
        Self::Skybolt,
        Self::Artillery,
        Self::Razorleaf,
        Self::WickedStaff,
        Self::Bomb,
        Self::ArsonBomb,
        Self::BioBomb,
        Self::HomeBrew,
        Self::Molotov,
        Self::Arrow,
        Self::ArrowBat,
        Self::ArrowDragon,
        Self::ArrowNew,
        Self::ArrowStorm,
        Self::Dagger,
        Self::DarkBall,
        Self::Ice,
        Self::MagicBall,
        Self::Meteor,
        Self::MythicBall,
        Self::Rainbow,
        Self::SkyboltLinear,
        Self::BombCannon,
        Self::Node,
        Self::Wasp,
        Self::Bite,
        Self::Blob,
        Self::Butterfly,
        Self::Skull,
        Self::Wind,
        Self::Banana,
        Self::Card,
        Self::Hex,
        Self::Moon,
        Self::Snowflake,
        Self::Star,
        Self::DarkHand,
    ];

    pub const fn family(self) -> ProjectileFamily {
        match self {
            Self::ArrowLauncher
            | Self::Skybolt
            | Self::Artillery
            | Self::Razorleaf
            | Self::WickedStaff
            | Self::Bomb
            | Self::ArsonBomb
            | Self::BioBomb
            | Self::HomeBrew
            | Self::Molotov => ProjectileFamily::Curve,
            Self::Arrow
            | Self::ArrowBat
            | Self::ArrowDragon
            | Self::ArrowNew
            | Self::ArrowStorm
            | Self::Dagger
            | Self::DarkBall
            | Self::Ice
            | Self::MagicBall
            | Self::Meteor
            | Self::MythicBall
            | Self::Rainbow
            | Self::SkyboltLinear
            | Self::BombCannon => ProjectileFamily::Linear,
            Self::Node | Self::Wasp => ProjectileFamily::Wave,
            Self::Bite | Self::Blob | Self::Butterfly | Self::Skull | Self::Wind => {
                ProjectileFamily::Lerp
            }
            Self::Banana
            | Self::Card
            | Self::Hex
            | Self::Moon
            | Self::Snowflake
            | Self::Star
            | Self::DarkHand => ProjectileFamily::DragAccel,
        }
    }

    pub const fn curve_kind(self) -> Option<CurveKind> {
        match self {
            Self::ArrowLauncher => Some(CurveKind::ArrowLauncher),
            Self::Skybolt => Some(CurveKind::Skybolt),
            Self::Artillery => Some(CurveKind::Artillery),
            Self::Razorleaf => Some(CurveKind::Razorleaf),
            Self::WickedStaff => Some(CurveKind::WickedStaff),
            Self::Bomb => Some(CurveKind::Bomb),
            Self::ArsonBomb => Some(CurveKind::ArsonBomb),
            Self::BioBomb => Some(CurveKind::BioBomb),
            Self::HomeBrew => Some(CurveKind::HomeBrew),
            Self::Molotov => Some(CurveKind::Molotov),
            _ => None,
        }
    }

    pub const fn collision_radius(self) -> f64 {
        match self {
            Self::HomeBrew | Self::Molotov | Self::BombCannon => 10.0,
            Self::SkyboltLinear | Self::Blob => 20.0,
            Self::ArrowNew => 40.0,
            Self::Wasp => 50.0,
            Self::Node => 70.0,
            _ => 30.0,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::ArrowLauncher => "arrow_launcher",
            Self::Skybolt => "skybolt",
            Self::Artillery => "artillery",
            Self::Razorleaf => "razorleaf",
            Self::WickedStaff => "wicked_staff",
            Self::Bomb => "bomb",
            Self::ArsonBomb => "arson_bomb",
            Self::BioBomb => "bio_bomb",
            Self::HomeBrew => "home_brew",
            Self::Molotov => "molotov",
            Self::Arrow => "arrow",
            Self::ArrowBat => "arrow_bat",
            Self::ArrowDragon => "arrow_dragon",
            Self::ArrowNew => "arrow_new",
            Self::ArrowStorm => "arrow_storm",
            Self::Dagger => "dagger",
            Self::DarkBall => "dark_ball",
            Self::Ice => "ice",
            Self::MagicBall => "magic_ball",
            Self::Meteor => "meteor",
            Self::MythicBall => "mythic_ball",
            Self::Rainbow => "rainbow",
            Self::SkyboltLinear => "skybolt_linear",
            Self::BombCannon => "bomb_cannon",
            Self::Node => "node",
            Self::Wasp => "wasp",
            Self::Bite => "bite",
            Self::Blob => "blob",
            Self::Butterfly => "butterfly",
            Self::Skull => "skull",
            Self::Wind => "wind",
            Self::Banana => "banana",
            Self::Card => "card",
            Self::Hex => "hex",
            Self::Moon => "moon",
            Self::Snowflake => "snowflake",
            Self::Star => "star",
            Self::DarkHand => "dark_hand",
        }
    }

    pub fn from_slug(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.slug() == name)
    }

    /// True if collision impact selects a random hit effect variant.
    pub const fn chooses_hit_effect_on_collision(self) -> bool {
        matches!(
            self,
            Self::ArrowLauncher
                | Self::Arrow
                | Self::ArrowBat
                | Self::ArrowDragon
                | Self::ArrowStorm
                | Self::MythicBall
                | Self::Node
                | Self::Wasp
                | Self::Butterfly
                | Self::Banana
                | Self::Card
                | Self::Hex
                | Self::Snowflake
        )
    }
}

/// Family C state (`Node`, `Wasp`).
#[derive(Clone, Debug)]
pub struct WaveMotion {
    pub base_direction: f64,
    pub elapsed: f64,
    pub amplitude: f64,
    pub frequency: f64,
    pub oscillating: bool,
    /// Optional HSV tint generated on spawn for `Node`.
    pub node_hsv: Option<(i64, i64, i64)>,
}

/// Family D state (`Bite`, `Blob`, `Butterfly`, `Skull`, `Wind`).
#[derive(Clone, Copy, Debug)]
pub struct LerpMotion {
    pub target_speed: f64,
    pub base_factor: f64,
    pub is_homing_blob: bool,
}

/// Family E state (`Banana`, `Card`, `Hex`, `Moon`, `Snowflake`, `Star`, `DarkHand`).
#[derive(Clone, Copy, Debug)]
pub struct DragAccelMotion {
    /// For drag classes: minimum speed floor. For `DarkHand`: maximum speed cap (`25.0`).
    pub limit_speed: f64,
    /// `true` for `DarkHand` (`1.02` accel), `false` for drag (`0.98`).
    pub is_accel: bool,
    /// Degrees per `120 Hz` unit (`0.0` for `DarkHand`).
    pub spin: f64,
    /// Optional spawn variant index for `Card`.
    pub card_variant: Option<usize>,
}

/// Family-specific motion state stored inside [`ActiveProjectile`].
#[derive(Clone, Debug)]
pub enum ProjectileMotion {
    Curve(Curve),
    Linear { bomb_cannon_decel: bool },
    Wave(WaveMotion),
    Lerp(LerpMotion),
    DragAccel(DragAccelMotion),
}

/// Outcome of a single `ActiveProjectile::step` call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepResult {
    Flying,
    Impact {
        /// Position observed on destruction (previous frame's position for `BeforeWrite` curves).
        destroy_position: Point,
        /// `RequestBeforeWrite` or `RequestAfterWrite` for curves; `RequestAfterWrite` for collision hits.
        completion: Completion,
        /// Whether destruction damage/status resolution runs (`false` for `Blob`).
        triggers_destroy_damage: bool,
        /// Optional impact sprite index.
        impact_sprite: Option<u32>,
        /// Optional impact effect X coordinate for `ArrowNew`.
        arrow_new_effect_x: Option<f64>,
    },
    /// E.g., `Blob` whose parent item no longer exists.
    RemovedWithoutImpact,
}

/// Unified runtime projectile instance stepped per frame by `CombatEngine`.
#[derive(Clone, Debug)]
pub struct ActiveProjectile {
    pub kind: ProjectileKind,
    pub team: ProjectileTeam,
    pub position: Point,
    pub target: Point,
    pub speed: f64,
    pub direction_deg: f64,
    pub image_xscale: f64,
    pub image_yscale: f64,
    pub image_angle: f64,
    pub arming_timer: Option<u32>,
    pub bbox: Option<SpriteBBox>,
    pub motion: ProjectileMotion,
}

impl ActiveProjectile {
    /// Spawns a projectile with its initial launch field assignments.
    ///
    /// `base_speed` is scaled by `clock.room_scale()`. Curve kinds other than
    /// `Molotov` override `target.x` to the team curve target coordinate.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        kind: ProjectileKind,
        team: ProjectileTeam,
        origin: Point,
        mut target: Point,
        base_speed: f64,
        scale: f64,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        let s = clock.room_scale();
        let scaled_speed = base_speed * s;

        match kind.family() {
            ProjectileFamily::Curve => {
                let ckind = kind.curve_kind().expect("curve family has CurveKind");
                let strength = Curve::draw_strength(rng);
                let curve_dir = Curve::draw_dir(ckind, rng);
                if ckind.overwrites_x_to() {
                    target.x = team.curve_target_x();
                }
                let mut curve =
                    Curve::with_dir(ckind, origin, target, strength, curve_dir, clock)
                        .expect("draw_strength in [0.5, 1.0) and valid curve_dir");
                // Spawner overwrites speed with `projectile_speed * s`.
                curve.set_speed(scaled_speed);
                let direction_deg = point_direction_f32(origin.x, origin.y, target.x, target.y);
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    image_xscale: scale,
                    image_yscale: scale,
                    image_angle: direction_deg,
                    arming_timer: Some(1),
                    bbox: None,
                    motion: ProjectileMotion::Curve(curve),
                }
            }
            ProjectileFamily::Linear => {
                let direction_deg = point_direction_f32(origin.x, origin.y, target.x, target.y);
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    image_xscale: scale,
                    image_yscale: scale,
                    image_angle: direction_deg,
                    arming_timer: None,
                    bbox: None,
                    motion: ProjectileMotion::Linear {
                        bomb_cannon_decel: kind == ProjectileKind::BombCannon,
                    },
                }
            }
            ProjectileFamily::Wave => {
                let node_hsv = if kind == ProjectileKind::Node {
                    let h = draws::irandom(rng, 255);
                    let sat = draws::irandom_range(rng, 100, 150);
                    let val = draws::irandom_range(rng, 235, 255);
                    Some((h, sat, val))
                } else {
                    None
                };
                let (amplitude, frequency) = match kind {
                    ProjectileKind::Node => (30.0, 0.07),
                    ProjectileKind::Wasp => (10.0, 0.25),
                    _ => unreachable!(),
                };
                let direction_deg = point_direction_f32(origin.x, origin.y, target.x, target.y);
                let image_angle = if kind == ProjectileKind::Node {
                    0.0
                } else {
                    direction_deg
                };
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    image_xscale: scale,
                    image_yscale: scale,
                    image_angle,
                    arming_timer: Some(1),
                    bbox: None,
                    motion: ProjectileMotion::Wave(WaveMotion {
                        base_direction: direction_deg,
                        elapsed: 0.0,
                        amplitude,
                        frequency,
                        oscillating: false,
                        node_hsv,
                    }),
                }
            }
            ProjectileFamily::Lerp => {
                let direction_deg = point_direction_f32(origin.x, origin.y, target.x, target.y);
                let lerp_motion = match kind {
                    ProjectileKind::Bite => LerpMotion {
                        target_speed: 6.0,
                        base_factor: 0.03,
                        is_homing_blob: false,
                    },
                    ProjectileKind::Blob => LerpMotion {
                        target_speed: 3.0,
                        base_factor: 0.0,
                        is_homing_blob: true,
                    },
                    ProjectileKind::Butterfly => LerpMotion {
                        target_speed: 2.0,
                        base_factor: 0.1,
                        is_homing_blob: false,
                    },
                    ProjectileKind::Skull => LerpMotion {
                        target_speed: 6.0,
                        base_factor: 0.03,
                        is_homing_blob: false,
                    },
                    ProjectileKind::Wind => LerpMotion {
                        target_speed: 7.0,
                        base_factor: 0.03,
                        is_homing_blob: false,
                    },
                    _ => unreachable!(),
                };
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    image_xscale: scale,
                    image_yscale: scale,
                    image_angle: direction_deg,
                    arming_timer: None,
                    bbox: None,
                    motion: ProjectileMotion::Lerp(lerp_motion),
                }
            }
            ProjectileFamily::DragAccel => {
                let card_variant = if kind == ProjectileKind::Card {
                    draws::choose_index(rng, 5)
                } else {
                    None
                };
                let drag_accel = match kind {
                    ProjectileKind::Banana => DragAccelMotion {
                        limit_speed: 5.0,
                        is_accel: false,
                        spin: 7.0,
                        card_variant,
                    },
                    ProjectileKind::Card => DragAccelMotion {
                        limit_speed: 4.0,
                        is_accel: false,
                        spin: 10.0,
                        card_variant,
                    },
                    ProjectileKind::Hex => DragAccelMotion {
                        limit_speed: 4.0,
                        is_accel: false,
                        spin: 5.0,
                        card_variant,
                    },
                    ProjectileKind::Moon => DragAccelMotion {
                        limit_speed: 4.0,
                        is_accel: false,
                        spin: 10.0,
                        card_variant,
                    },
                    ProjectileKind::Snowflake => DragAccelMotion {
                        limit_speed: 4.0,
                        is_accel: false,
                        spin: 5.0,
                        card_variant,
                    },
                    ProjectileKind::Star => DragAccelMotion {
                        limit_speed: 4.0,
                        is_accel: false,
                        spin: 7.0,
                        card_variant,
                    },
                    ProjectileKind::DarkHand => DragAccelMotion {
                        limit_speed: 25.0,
                        is_accel: true,
                        spin: 0.0,
                        card_variant,
                    },
                    _ => unreachable!(),
                };
                let direction_deg = point_direction_f32(origin.x, origin.y, target.x, target.y);
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    image_xscale: scale,
                    image_yscale: scale,
                    image_angle: direction_deg,
                    arming_timer: None,
                    bbox: None,
                    motion: ProjectileMotion::DragAccel(drag_accel),
                }
            }
        }
    }

    /// Spawns `Razorleaf` with its double-scaling quirk: base speed is scaled by `s`
    /// once on item creation and a second time on launch (`0.015 * s^2`).
    pub fn spawn_razorleaf(
        team: ProjectileTeam,
        origin: Point,
        target: Point,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        let caller_speed = 0.015 * clock.room_scale();
        Self::spawn(
            ProjectileKind::Razorleaf,
            team,
            origin,
            target,
            caller_speed,
            1.5,
            clock,
            rng,
        )
    }

    /// Spawns `Molotov` with base speed `0.012`:
    /// initial launch tick runs at `0.012 * s`, then switches to unscaled `0.012`.
    pub fn spawn_molotov(
        team: ProjectileTeam,
        origin: Point,
        target: Point,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        Self::spawn(
            ProjectileKind::Molotov,
            team,
            origin,
            target,
            0.012,
            1.0,
            clock,
            rng,
        )
    }

    /// Spawns an Artillery slot bonus projectile (`base_speed = 0.1`, `scale = 1.0`).
    /// Resets speed to `0.015 * s` on frame 1.
    pub fn spawn_artillery_slot(
        team: ProjectileTeam,
        origin: Point,
        target: Point,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        Self::spawn(
            ProjectileKind::Artillery,
            team,
            origin,
            target,
            0.1,
            1.0,
            clock,
            rng,
        )
    }

    /// Decrements `arming_timer` during the scheduled phase and applies the first-arming update if it reaches `0`.
    pub fn advance_arming_timer(&mut self, clock: Clock) -> bool {
        let Some(remaining) = self.arming_timer else {
            return false;
        };
        if remaining > 1 {
            self.arming_timer = Some(remaining - 1);
            return false;
        }
        self.arming_timer = None;
        match &mut self.motion {
            ProjectileMotion::Curve(curve) => {
                curve.apply_arming_timer(self.position, self.team, clock);
                if curve.kind.overwrites_x_to() {
                    self.target.x = self.team.curve_target_x();
                }
                self.speed = curve.speed();
            }
            ProjectileMotion::Wave(wave) => {
                wave.base_direction = self.direction_deg;
                wave.oscillating = true;
            }
            _ => {}
        }
        true
    }

    /// Animation completion for `Butterfly` sets `speed = 10.0`.
    pub fn trigger_animation_end(&mut self) {
        if self.kind == ProjectileKind::Butterfly {
            self.speed = 10.0;
        }
    }

    /// Current transformed bounding box for collision checks.
    pub fn bounds(&self) -> Bounds {
        match self.bbox {
            Some(bbox) => bbox.world_bounds(
                self.position,
                self.image_xscale,
                self.image_yscale,
                self.image_angle,
            ),
            None => Bounds {
                min: self.position,
                max: self.position,
            },
        }
    }

    fn run_collision_impact_rng(&self, rng: &mut impl Random) -> (Option<u32>, Option<f64>) {
        match self.kind {
            ProjectileKind::ArrowNew => (None, Some(arrow_new_impact_x(self.target.x, rng))),
            ProjectileKind::MythicBall => {
                for _ in 0..6 {
                    let _ = draws::irandom_range(rng, -60, 60);
                    let _ = draws::random_range(rng, 0.5, 1.0);
                }
                (Some(arrow_impact_sprite(rng)), None)
            }
            ProjectileKind::Rainbow => {
                let _ = draws::random_range(rng, 1.0, 3.0);
                let _ = draws::random_range(rng, 0.3, 0.8);
                let _ = draws::choose_index(rng, 2);
                (None, None)
            }
            kind if kind.chooses_hit_effect_on_collision() => {
                (Some(arrow_impact_sprite(rng)), None)
            }
            _ => (None, None),
        }
    }

    /// Executes one simulation step (collision check -> motion update -> built-in movement).
    ///
    /// Pass `parent_pos = Some(pos)` for homing `Blob` projectiles (`None` triggers
    /// `RemovedWithoutImpact`).
    pub fn step(
        &mut self,
        clock: Clock,
        timing: FrameTiming,
        parent_pos: Option<Point>,
        rng: &mut impl Random,
    ) -> StepResult {
        // Family D `Blob` homing pre-check: destroys if parent no longer exists.
        if self.kind == ProjectileKind::Blob {
            let Some(p_pos) = parent_pos else {
                return StepResult::RemovedWithoutImpact;
            };
            self.target = p_pos;
            self.direction_deg =
                point_direction_f32(self.position.x, self.position.y, p_pos.x, p_pos.y);
        }

        // All 38 projectile kinds check collision circle around `(target_x, target_y, R)` at the top of the step.
        if self
            .bounds()
            .intersects(self.target, self.kind.collision_radius())
        {
            let (impact_sprite, arrow_new_effect_x) = self.run_collision_impact_rng(rng);
            return StepResult::Impact {
                destroy_position: self.position,
                completion: Completion::RequestAfterWrite,
                triggers_destroy_damage: self.kind != ProjectileKind::Blob,
                impact_sprite,
                arrow_new_effect_x,
            };
        }

        let s = clock.room_scale();
        match &mut self.motion {
            ProjectileMotion::Curve(curve) => {
                let prev_pos = self.position;
                let step = curve.step();
                self.speed = curve.speed();
                self.position = step.position;
                if curve.kind.uses_bomb_spin() {
                    self.image_angle += 4.0 * (timing.delta_time_us / 1_000_000.0) * 120.0;
                } else {
                    self.image_angle = step.image_angle;
                }
                match step.completion {
                    Completion::Flying => StepResult::Flying,
                    Completion::RequestBeforeWrite => StepResult::Impact {
                        destroy_position: prev_pos,
                        completion: Completion::RequestBeforeWrite,
                        triggers_destroy_damage: true,
                        impact_sprite: None,
                        arrow_new_effect_x: None,
                    },
                    Completion::RequestAfterWrite => StepResult::Impact {
                        destroy_position: self.position,
                        completion: Completion::RequestAfterWrite,
                        triggers_destroy_damage: true,
                        impact_sprite: None,
                        arrow_new_effect_x: None,
                    },
                }
            }
            ProjectileMotion::Linear { bomb_cannon_decel } => {
                if *bomb_cannon_decel {
                    if self.speed >= 10.0 {
                        self.speed -= 0.1 * s;
                    }
                    self.image_angle += 12.0 * s;
                } else if self.kind == ProjectileKind::Meteor {
                    self.image_angle = self.direction_deg;
                }
                let delta = velocity_step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
            ProjectileMotion::Wave(wave) => {
                if wave.oscillating {
                    wave.elapsed += s;
                    self.direction_deg = wave.base_direction
                        + wave.amplitude * (wave.elapsed * wave.frequency).sin();
                }
                if self.kind == ProjectileKind::Wasp {
                    self.image_angle = self.direction_deg;
                } else {
                    self.image_angle = 0.0;
                }
                let delta = velocity_step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
            ProjectileMotion::Lerp(lerp_m) => {
                let factor = if lerp_m.is_homing_blob {
                    // 60 FPS vs 120 FPS homing rate
                    if clock.room_speed.get() < 70 {
                        0.04
                    } else {
                        0.055
                    }
                } else {
                    lerp_m.base_factor * s
                };
                self.speed = lerp(self.speed, lerp_m.target_speed, factor);
                match self.kind {
                    ProjectileKind::Skull => {
                        self.image_angle = self.direction_deg;
                        let mag = self.image_yscale.abs();
                        self.image_yscale =
                            if self.direction_deg > 90.0 && self.direction_deg < 270.0 {
                                -mag
                            } else {
                                mag
                            };
                    }
                    ProjectileKind::Wind => {
                        self.image_angle = self.direction_deg;
                    }
                    _ => {}
                }
                let delta = velocity_step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
            ProjectileMotion::DragAccel(da) => {
                let fps_scale = 120.0 / timing.fps;
                if da.is_accel {
                    if self.speed < da.limit_speed {
                        self.speed *= 1.0 + (1.02 - 1.0) * fps_scale;
                    }
                } else {
                    if self.speed > da.limit_speed {
                        self.speed *= 1.0 - (1.0 - 0.98) * fps_scale;
                    }
                    self.image_angle += da.spin * (timing.delta_time_us / 1_000_000.0) * 120.0;
                }
                let delta = velocity_step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
        }
    }
}
