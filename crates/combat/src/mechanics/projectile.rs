//! Projectile motion.
//!
//! Each [`ProjectileKind`] belongs to one of five motion families: curved, linear,
//! wavy, easing toward a target speed, and constant acceleration or drag.
//! The names describe how a projectile looks or moves.
//!
//! Motion depends only on `Clock` and `FrameTiming`, never on wall-clock time.
//! `tick_scale` converts speeds given per 1/120 s to one tick.

use crate::timeline::tick::Clock;
use oakentower_rng::{Random, draws};

/// Arena dimensions (`1366 x 768`).
pub const ARENA_WIDTH: f64 = 1366.0;
pub const ARENA_HEIGHT: f64 = 768.0;
pub const ARENA_MID_X: f64 = ARENA_WIDTH / 2.0;

/// Tower center positions in the arena.
pub const PLAYER_TOWER_POS: Point = Point { x: 232.0, y: 425.0 };
pub const ENEMY_TOWER_POS: Point = Point {
    x: 1134.0,
    y: 426.0,
};

/// Arena slot column X coordinates.
pub const PLAYER_BACK_X: f64 = 165.0;
pub const PLAYER_FRONT_X: f64 = 305.0;
pub const ENEMY_FRONT_X: f64 = 1060.0;
pub const ENEMY_BACK_X: f64 = 1200.0;

/// Arena slot row Y coordinates (`140 px` spacing).
pub const SLOT_YS: [f64; 3] = [237.0, 377.0, 517.0];

/// Target X of projectiles that fly straight.
pub const PLAYER_LINEAR_TARGET_X: f64 = 1005.0;
pub const ENEMY_LINEAR_TARGET_X: f64 = 350.0;

/// Target X of projectiles that fly in an arc, except `ThrownBottle`.
pub const PLAYER_CURVE_TARGET_X: f64 = 1025.0;
pub const ENEMY_CURVE_TARGET_X: f64 = 330.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileTeam {
    Player = 1,
    Enemy = 2,
}

impl ProjectileTeam {
    /// Target X of projectiles that fly straight.
    pub const fn linear_target_x(self) -> f64 {
        match self {
            Self::Player => PLAYER_LINEAR_TARGET_X,
            Self::Enemy => ENEMY_LINEAR_TARGET_X,
        }
    }

    /// Target X of projectiles that fly in an arc, except `ThrownBottle`.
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

/// Frame duration used for acceleration, drag and spin.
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
    /// True if the box touches the circle around `center`.
    pub fn intersects(self, center: Point, radius: f64) -> bool {
        let dx = center.x - center.x.clamp(self.min.x, self.max.x);
        let dy = center.y - center.y.clamp(self.min.y, self.max.y);
        dx * dx + dy * dy <= radius * radius
    }
}

/// Rectangular outline of a projectile image.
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
    /// Axis-aligned box around the scaled and rotated outline.
    pub fn world_bounds(
        self,
        position: Point,
        xscale: f64,
        yscale: f64,
        draw_angle_deg: f64,
    ) -> Bounds {
        let l = f64::from(self.left - self.origin_x) * xscale;
        let r = f64::from(self.right - self.origin_x) * xscale;
        let t = f64::from(self.top - self.origin_y) * yscale;
        let b = f64::from(self.bottom - self.origin_y) * yscale;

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

/// Random impact effect in `0..3`.
pub fn roll_impact_variant(rng: &mut impl Random) -> u32 {
    draws::single_word_below(rng, 3)
}

/// Impact effect X coordinate for `HeavyArrow`.
pub fn heavy_arrow_impact_x(target_x: f64, rng: &mut impl Random) -> f64 {
    target_x - 47.0 + draws::int_range(rng, -5, 5) as f64
}

// ---------------------------------------------------------------------------
// Standalone arrow and curve motion
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKind {
    Arrow,
    HeavyArrow,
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
        let speed = base_speed * clock.tick_scale();
        if !length.is_finite() || length == 0.0 || !speed.is_finite() || speed < 0.0 {
            return None;
        }
        let direction_deg = direction_degrees_f32(position.x, position.y, target.x, target.y);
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
                ArrowKind::HeavyArrow => 40.0,
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    ArcingArrow,
    Skybolt,
    Artillery,
    Razorleaf,
    WickedStaff,
    Bomb,
    ArsonBomb,
    BioBomb,
    HomeBrew,
    ThrownBottle,
}

impl CurveKind {
    pub const fn completion_order(self) -> Completion {
        match self {
            Self::ArcingArrow
            | Self::Skybolt
            | Self::Artillery
            | Self::Razorleaf
            | Self::WickedStaff => Completion::ImpactAfterMove,
            Self::Bomb | Self::ArsonBomb | Self::BioBomb | Self::HomeBrew | Self::ThrownBottle => {
                Completion::ImpactBeforeMove
            }
        }
    }

    pub const fn collision_radius(self) -> f64 {
        match self {
            Self::HomeBrew | Self::ThrownBottle => 10.0,
            _ => 30.0,
        }
    }

    /// True for curve kinds with a randomized vertical curve direction.
    pub const fn has_random_bend(self) -> bool {
        matches!(self, Self::Artillery | Self::Razorleaf | Self::WickedStaff)
    }

    /// True for curve kinds that spin instead of pointing along the curve.
    pub const fn spins_in_flight(self) -> bool {
        matches!(
            self,
            Self::Bomb | Self::ArsonBomb | Self::BioBomb | Self::HomeBrew | Self::ThrownBottle
        )
    }

    /// True for curve kinds that aim at the fixed curve target X.
    pub const fn retargets_on_launch(self) -> bool {
        !matches!(self, Self::ThrownBottle)
    }

    /// Curve progress per tick after launch. `Razorleaf` slows down to half of it.
    pub fn steady_increment(self, clock: Clock) -> f64 {
        match self {
            Self::ThrownBottle => self.base_increment(),
            _ => self.base_increment() * clock.tick_scale(),
        }
    }

    /// Curve progress per 1/120 s.
    pub const fn base_increment(self) -> f64 {
        match self {
            Self::ArcingArrow | Self::Skybolt | Self::Artillery => 0.015,
            Self::Razorleaf => 0.04,
            Self::WickedStaff => 0.026,
            Self::Bomb | Self::ArsonBomb | Self::BioBomb => 0.008,
            Self::HomeBrew | Self::ThrownBottle => 0.012,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Flying,
    ImpactBeforeMove,
    ImpactAfterMove,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveStep {
    pub position: Point,
    pub draw_angle: f64,
    pub completion: Completion,
}

#[derive(Clone, Debug)]
pub struct Curve {
    start: Point,
    target: Point,
    strength: f64,
    bend: f64,
    increment: f64,
    final_speed: Option<f64>,
    decel_per_step: f64,
    t: f64,
    kind: CurveKind,
}

impl Curve {
    pub fn draw_strength(rng: &mut impl Random) -> f64 {
        draws::float_range(rng, 0.5, 1.0)
    }

    pub fn draw_dir(kind: CurveKind, rng: &mut impl Random) -> f64 {
        if kind.has_random_bend() {
            *draws::choose(rng, &[-1.0, 1.0]).expect("non-empty bend choices")
        } else {
            -1.0
        }
    }

    /// Creates a curve that bends upward (`bend = -1.0`).
    /// `ThrownBottle` and `Razorleaf` launch at a different speed. Set it with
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
        bend: f64,
        clock: Clock,
    ) -> Option<Self> {
        if !(0.5..1.0).contains(&strength) || (bend != -1.0 && bend != 1.0) {
            return None;
        }
        let s = clock.tick_scale();
        let increment = kind.steady_increment(clock);
        let (final_speed, decel_per_step) = if kind == CurveKind::Razorleaf {
            (Some(0.02 * s), 0.001 * s)
        } else {
            (None, 0.0)
        };
        Some(Self {
            kind,
            start,
            target,
            strength,
            bend,
            increment,
            final_speed,
            decel_per_step,
            t: 0.0,
        })
    }

    /// Sets the launch speed.
    pub fn set_speed(&mut self, speed: f64) {
        self.increment = speed;
    }

    pub fn speed(&self) -> f64 {
        self.increment
    }

    pub fn t(&self) -> f64 {
        self.t
    }

    pub fn bend(&self) -> f64 {
        self.bend
    }

    /// Switches from launch speed to flight speed and restarts the curve at `current_pos`.
    pub fn apply_launch_timer(&mut self, current_pos: Point, team: ProjectileTeam, clock: Clock) {
        self.start = current_pos;
        if self.kind.retargets_on_launch() {
            self.target.x = team.curve_target_x();
        }
        let s = clock.tick_scale();
        match self.kind {
            CurveKind::ArcingArrow | CurveKind::Skybolt | CurveKind::Artillery => {
                self.increment = 0.015 * s;
            }
            CurveKind::HomeBrew => {
                self.increment = 0.012 * s;
            }
            CurveKind::ThrownBottle => {
                // Flight speed per tick does not depend on the tick rate.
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
    /// Check for a hit before calling this.
    pub fn step(&mut self) -> CurveStep {
        if let Some(final_speed) = self.final_speed
            && self.increment > final_speed
        {
            self.increment -= self.decel_per_step;
        }
        self.t += self.increment;
        let completion = if self.t < 1.0 {
            Completion::Flying
        } else {
            let order = self.kind.completion_order();
            if order == Completion::ImpactAfterMove {
                self.t = 1.0;
            }
            order
        };
        let t = self.t;
        let u = 1.0 - t;
        let cx = (self.start.x + self.target.x) * 0.5;
        let cy = (self.start.y + self.target.y) * 0.5 + 100.0 * self.strength * self.bend;
        let x = u * u * self.start.x + 2.0 * u * t * cx + t * t * self.target.x;
        let y = u * u * self.start.y + 2.0 * u * t * cy + t * t * self.target.y;
        let dx = 2.0 * u * (cx - self.start.x) + 2.0 * t * (self.target.x - cx);
        let dy = 2.0 * u * (cy - self.start.y) + 2.0 * t * (self.target.y - cy);
        let draw_angle = direction_degrees_f32(0.0, 0.0, dx, dy);
        CurveStep {
            position: Point { x, y },
            draw_angle,
            completion,
        }
    }
}

// ---------------------------------------------------------------------------
// All projectile kinds
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileFamily {
    Curve,
    Linear,
    Wave,
    Lerp,
    DragAccel,
}

/// Projectile kinds, grouped by motion family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectileKind {
    // Curved
    ArcingArrow,
    Skybolt,
    Artillery,
    Razorleaf,
    WickedStaff,
    Bomb,
    ArsonBomb,
    BioBomb,
    HomeBrew,
    ThrownBottle,
    // Linear
    Arrow,
    BatShot,
    DragonShot,
    HeavyArrow,
    StormShot,
    Dagger,
    ShadowOrb,
    Ice,
    GlowingOrb,
    FallingShot,
    BurstOrb,
    Rainbow,
    StraightSkybolt,
    SpinningBomb,
    // Wavy
    WaveOrb,
    Wasp,
    // Easing toward a target speed
    Bite,
    HomingOrb,
    FlutteringShot,
    FlippingShot,
    Wind,
    // Acceleration or drag
    Banana,
    Card,
    Hex,
    Moon,
    Snowflake,
    Star,
    AcceleratingShot,
}

impl ProjectileKind {
    pub const ALL: [Self; 38] = [
        Self::ArcingArrow,
        Self::Skybolt,
        Self::Artillery,
        Self::Razorleaf,
        Self::WickedStaff,
        Self::Bomb,
        Self::ArsonBomb,
        Self::BioBomb,
        Self::HomeBrew,
        Self::ThrownBottle,
        Self::Arrow,
        Self::BatShot,
        Self::DragonShot,
        Self::HeavyArrow,
        Self::StormShot,
        Self::Dagger,
        Self::ShadowOrb,
        Self::Ice,
        Self::GlowingOrb,
        Self::FallingShot,
        Self::BurstOrb,
        Self::Rainbow,
        Self::StraightSkybolt,
        Self::SpinningBomb,
        Self::WaveOrb,
        Self::Wasp,
        Self::Bite,
        Self::HomingOrb,
        Self::FlutteringShot,
        Self::FlippingShot,
        Self::Wind,
        Self::Banana,
        Self::Card,
        Self::Hex,
        Self::Moon,
        Self::Snowflake,
        Self::Star,
        Self::AcceleratingShot,
    ];

    pub const fn family(self) -> ProjectileFamily {
        match self {
            Self::ArcingArrow
            | Self::Skybolt
            | Self::Artillery
            | Self::Razorleaf
            | Self::WickedStaff
            | Self::Bomb
            | Self::ArsonBomb
            | Self::BioBomb
            | Self::HomeBrew
            | Self::ThrownBottle => ProjectileFamily::Curve,
            Self::Arrow
            | Self::BatShot
            | Self::DragonShot
            | Self::HeavyArrow
            | Self::StormShot
            | Self::Dagger
            | Self::ShadowOrb
            | Self::Ice
            | Self::GlowingOrb
            | Self::FallingShot
            | Self::BurstOrb
            | Self::Rainbow
            | Self::StraightSkybolt
            | Self::SpinningBomb => ProjectileFamily::Linear,
            Self::WaveOrb | Self::Wasp => ProjectileFamily::Wave,
            Self::Bite
            | Self::HomingOrb
            | Self::FlutteringShot
            | Self::FlippingShot
            | Self::Wind => ProjectileFamily::Lerp,
            Self::Banana
            | Self::Card
            | Self::Hex
            | Self::Moon
            | Self::Snowflake
            | Self::Star
            | Self::AcceleratingShot => ProjectileFamily::DragAccel,
        }
    }

    pub const fn curve_kind(self) -> Option<CurveKind> {
        match self {
            Self::ArcingArrow => Some(CurveKind::ArcingArrow),
            Self::Skybolt => Some(CurveKind::Skybolt),
            Self::Artillery => Some(CurveKind::Artillery),
            Self::Razorleaf => Some(CurveKind::Razorleaf),
            Self::WickedStaff => Some(CurveKind::WickedStaff),
            Self::Bomb => Some(CurveKind::Bomb),
            Self::ArsonBomb => Some(CurveKind::ArsonBomb),
            Self::BioBomb => Some(CurveKind::BioBomb),
            Self::HomeBrew => Some(CurveKind::HomeBrew),
            Self::ThrownBottle => Some(CurveKind::ThrownBottle),
            _ => None,
        }
    }

    /// Launch speed of a kind when an item does not set its own.
    ///
    /// Curved kinds count progress along the curve, all others pixels per 1/120 s.
    pub const fn default_speed(self) -> f64 {
        match self.curve_kind() {
            Some(curve) => curve.base_increment(),
            None => 22.0,
        }
    }

    /// Hit distance of a kind when an item does not set its own.
    pub const fn collision_radius(self) -> f64 {
        match self {
            Self::HomeBrew | Self::ThrownBottle | Self::SpinningBomb => 10.0,
            Self::StraightSkybolt | Self::HomingOrb => 20.0,
            Self::HeavyArrow => 40.0,
            Self::Wasp => 50.0,
            Self::WaveOrb => 70.0,
            _ => 30.0,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::ArcingArrow => "arcing_arrow",
            Self::Skybolt => "skybolt",
            Self::Artillery => "artillery",
            Self::Razorleaf => "razorleaf",
            Self::WickedStaff => "wicked_staff",
            Self::Bomb => "bomb",
            Self::ArsonBomb => "arson_bomb",
            Self::BioBomb => "bio_bomb",
            Self::HomeBrew => "home_brew",
            Self::ThrownBottle => "thrown_bottle",
            Self::Arrow => "arrow",
            Self::BatShot => "bat_shot",
            Self::DragonShot => "dragon_shot",
            Self::HeavyArrow => "heavy_arrow",
            Self::StormShot => "storm_shot",
            Self::Dagger => "dagger",
            Self::ShadowOrb => "shadow_orb",
            Self::Ice => "ice",
            Self::GlowingOrb => "glowing_orb",
            Self::FallingShot => "falling_shot",
            Self::BurstOrb => "burst_orb",
            Self::Rainbow => "rainbow",
            Self::StraightSkybolt => "straight_skybolt",
            Self::SpinningBomb => "spinning_bomb",
            Self::WaveOrb => "wave_orb",
            Self::Wasp => "wasp",
            Self::Bite => "bite",
            Self::HomingOrb => "homing_orb",
            Self::FlutteringShot => "fluttering_shot",
            Self::FlippingShot => "flipping_shot",
            Self::Wind => "wind",
            Self::Banana => "banana",
            Self::Card => "card",
            Self::Hex => "hex",
            Self::Moon => "moon",
            Self::Snowflake => "snowflake",
            Self::Star => "star",
            Self::AcceleratingShot => "accelerating_shot",
        }
    }

    pub fn from_slug(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.slug() == name)
    }

    /// True if collision impact selects a random hit effect variant.
    pub const fn chooses_hit_effect_on_collision(self) -> bool {
        matches!(
            self,
            Self::ArcingArrow
                | Self::Arrow
                | Self::BatShot
                | Self::DragonShot
                | Self::StormShot
                | Self::BurstOrb
                | Self::WaveOrb
                | Self::Wasp
                | Self::FlutteringShot
                | Self::Banana
                | Self::Card
                | Self::Hex
                | Self::Snowflake
        )
    }
}

/// State of wavy projectiles (`WaveOrb`, `Wasp`).
#[derive(Clone, Debug)]
pub struct WaveMotion {
    pub base_direction: f64,
    pub elapsed: f64,
    pub amplitude: f64,
    pub frequency: f64,
    pub oscillating: bool,
    /// Random color (hue, saturation, value) of a `WaveOrb`.
    pub tint_hsv: Option<(i64, i64, i64)>,
}

/// State of easing projectiles (`Bite`, `HomingOrb`, `FlutteringShot`, `FlippingShot`, `Wind`).
#[derive(Clone, Copy, Debug)]
pub struct LerpMotion {
    pub target_speed: f64,
    pub base_factor: f64,
    pub is_homing: bool,
}

/// State of accelerating and slowing projectiles (`Banana`, `Card`, `Hex`, `Moon`, `Snowflake`, `Star`, `AcceleratingShot`).
#[derive(Clone, Copy, Debug)]
pub struct DragAccelMotion {
    /// Maximum speed of `AcceleratingShot`, minimum speed of all others.
    pub limit_speed: f64,
    /// `true` for `AcceleratingShot` (`1.02` accel), `false` for drag (`0.98`).
    pub is_accel: bool,
    /// Degrees per `120 Hz` unit (`0.0` for `AcceleratingShot`).
    pub spin: f64,
    /// Which card face a `Card` shows.
    pub card_variant: Option<usize>,
}

/// Motion state stored inside [`ActiveProjectile`].
#[derive(Clone, Debug)]
pub enum ProjectileMotion {
    Curve(Curve),
    Linear { slows_while_spinning: bool },
    Wave(WaveMotion),
    Lerp(LerpMotion),
    DragAccel(DragAccelMotion),
}

/// Outcome of a single `ActiveProjectile::step` call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepResult {
    Flying,
    Impact {
        /// Position at impact. Before the last move for `ImpactBeforeMove`.
        impact_position: Point,
        /// Whether the impact counts before or after the last move.
        completion: Completion,
        /// Whether the impact deals damage (`false` for `HomingOrb`).
        deals_impact_damage: bool,
        /// Impact effect, if the kind has several.
        impact_variant: Option<u32>,
        /// X position of the impact effect of a `HeavyArrow`.
        impact_effect_x: Option<f64>,
    },
    /// A `HomingOrb` whose item is gone.
    RemovedWithoutImpact,
}

/// A projectile in flight. `CombatEngine` moves it once per tick.
#[derive(Clone, Debug)]
pub struct ActiveProjectile {
    pub kind: ProjectileKind,
    pub team: ProjectileTeam,
    pub position: Point,
    pub target: Point,
    pub speed: f64,
    pub direction_deg: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub draw_angle: f64,
    pub launch_timer: Option<u32>,
    pub bbox: Option<SpriteBBox>,
    /// The projectile hits once its center, or its outline if it has one, is this close to the target.
    pub hit_distance: f64,
    pub motion: ProjectileMotion,
}

impl ActiveProjectile {
    /// Launches a projectile.
    ///
    /// `base_speed` is scaled by `clock.tick_scale()`. Curve kinds other than
    /// `ThrownBottle` aim at the fixed curve target X.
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
        let s = clock.tick_scale();
        let scaled_speed = base_speed * s;

        match kind.family() {
            ProjectileFamily::Curve => {
                let ckind = kind.curve_kind().expect("curve family has CurveKind");
                let strength = Curve::draw_strength(rng);
                let bend = Curve::draw_dir(ckind, rng);
                if ckind.retargets_on_launch() {
                    target.x = team.curve_target_x();
                }
                let mut curve = Curve::with_dir(ckind, origin, target, strength, bend, clock)
                    .expect("draw_strength in [0.5, 1.0) and valid bend");
                curve.set_speed(scaled_speed);
                let direction_deg = direction_degrees_f32(origin.x, origin.y, target.x, target.y);
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    scale_x: scale,
                    scale_y: scale,
                    draw_angle: direction_deg,
                    launch_timer: Some(1),
                    bbox: None,
                    hit_distance: kind.collision_radius(),
                    motion: ProjectileMotion::Curve(curve),
                }
            }
            ProjectileFamily::Linear => {
                let direction_deg = direction_degrees_f32(origin.x, origin.y, target.x, target.y);
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    scale_x: scale,
                    scale_y: scale,
                    draw_angle: direction_deg,
                    launch_timer: None,
                    bbox: None,
                    hit_distance: kind.collision_radius(),
                    motion: ProjectileMotion::Linear {
                        slows_while_spinning: kind == ProjectileKind::SpinningBomb,
                    },
                }
            }
            ProjectileFamily::Wave => {
                let tint_hsv = if kind == ProjectileKind::WaveOrb {
                    let h = draws::int_up_to(rng, 255);
                    let sat = draws::int_range(rng, 100, 150);
                    let val = draws::int_range(rng, 235, 255);
                    Some((h, sat, val))
                } else {
                    None
                };
                let (amplitude, frequency) = match kind {
                    ProjectileKind::WaveOrb => (30.0, 0.07),
                    ProjectileKind::Wasp => (10.0, 0.25),
                    _ => unreachable!(),
                };
                let direction_deg = direction_degrees_f32(origin.x, origin.y, target.x, target.y);
                let draw_angle = if kind == ProjectileKind::WaveOrb {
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
                    scale_x: scale,
                    scale_y: scale,
                    draw_angle,
                    launch_timer: Some(1),
                    bbox: None,
                    hit_distance: kind.collision_radius(),
                    motion: ProjectileMotion::Wave(WaveMotion {
                        base_direction: direction_deg,
                        elapsed: 0.0,
                        amplitude,
                        frequency,
                        oscillating: false,
                        tint_hsv,
                    }),
                }
            }
            ProjectileFamily::Lerp => {
                let direction_deg = direction_degrees_f32(origin.x, origin.y, target.x, target.y);
                let lerp_motion = match kind {
                    ProjectileKind::Bite => LerpMotion {
                        target_speed: 6.0,
                        base_factor: 0.03,
                        is_homing: false,
                    },
                    ProjectileKind::HomingOrb => LerpMotion {
                        target_speed: 3.0,
                        base_factor: 0.0,
                        is_homing: true,
                    },
                    ProjectileKind::FlutteringShot => LerpMotion {
                        target_speed: 2.0,
                        base_factor: 0.1,
                        is_homing: false,
                    },
                    ProjectileKind::FlippingShot => LerpMotion {
                        target_speed: 6.0,
                        base_factor: 0.03,
                        is_homing: false,
                    },
                    ProjectileKind::Wind => LerpMotion {
                        target_speed: 7.0,
                        base_factor: 0.03,
                        is_homing: false,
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
                    scale_x: scale,
                    scale_y: scale,
                    draw_angle: direction_deg,
                    launch_timer: None,
                    bbox: None,
                    hit_distance: kind.collision_radius(),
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
                    ProjectileKind::AcceleratingShot => DragAccelMotion {
                        limit_speed: 25.0,
                        is_accel: true,
                        spin: 0.0,
                        card_variant,
                    },
                    _ => unreachable!(),
                };
                let direction_deg = direction_degrees_f32(origin.x, origin.y, target.x, target.y);
                Self {
                    kind,
                    team,
                    position: origin,
                    target,
                    speed: scaled_speed,
                    direction_deg,
                    scale_x: scale,
                    scale_y: scale,
                    draw_angle: direction_deg,
                    launch_timer: None,
                    bbox: None,
                    hit_distance: kind.collision_radius(),
                    motion: ProjectileMotion::DragAccel(drag_accel),
                }
            }
        }
    }

    /// Launches a `Razorleaf`. Its launch speed grows with the square of the tick scale.
    pub fn spawn_razorleaf(
        team: ProjectileTeam,
        origin: Point,
        target: Point,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        let caller_speed = 0.015 * clock.tick_scale();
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

    /// Launches a `ThrownBottle`, which is faster on its first tick.
    pub fn spawn_thrown_bottle(
        team: ProjectileTeam,
        origin: Point,
        target: Point,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        Self::spawn(
            ProjectileKind::ThrownBottle,
            team,
            origin,
            target,
            0.012,
            1.0,
            clock,
            rng,
        )
    }

    /// Launches the bonus projectile of an Artillery Slot, which is faster on its first tick.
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

    /// Drifts for one tick at launch speed, without curving, accelerating or hitting.
    pub fn drift(&mut self) {
        let delta = velocity_step(self.direction_deg, self.speed);
        self.position.x += delta.x;
        self.position.y += delta.y;
    }

    /// Decrements `launch_timer` and switches to flight motion when it reaches `0`.
    pub fn advance_launch_timer(&mut self, clock: Clock) -> bool {
        let Some(remaining) = self.launch_timer else {
            return false;
        };
        if remaining > 1 {
            self.launch_timer = Some(remaining - 1);
            return false;
        }
        self.launch_timer = None;
        match &mut self.motion {
            ProjectileMotion::Curve(curve) => {
                curve.apply_launch_timer(self.position, self.team, clock);
                if curve.kind.retargets_on_launch() {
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

    /// A `FlutteringShot` speeds up after each wing beat.
    pub fn trigger_animation_end(&mut self) {
        if self.kind == ProjectileKind::FlutteringShot {
            self.speed = 10.0;
        }
    }

    /// Current outline for hit checks.
    pub fn bounds(&self) -> Bounds {
        match self.bbox {
            Some(bbox) => {
                bbox.world_bounds(self.position, self.scale_x, self.scale_y, self.draw_angle)
            }
            None => Bounds {
                min: self.position,
                max: self.position,
            },
        }
    }

    fn run_collision_impact_rng(&self, rng: &mut impl Random) -> (Option<u32>, Option<f64>) {
        match self.kind {
            ProjectileKind::HeavyArrow => (None, Some(heavy_arrow_impact_x(self.target.x, rng))),
            ProjectileKind::BurstOrb => {
                for _ in 0..6 {
                    let _ = draws::int_range(rng, -60, 60);
                    let _ = draws::float_range(rng, 0.5, 1.0);
                }
                (Some(roll_impact_variant(rng)), None)
            }
            ProjectileKind::Rainbow => {
                let _ = draws::float_range(rng, 1.0, 3.0);
                let _ = draws::float_range(rng, 0.3, 0.8);
                let _ = draws::choose_index(rng, 2);
                (None, None)
            }
            kind if kind.chooses_hit_effect_on_collision() => {
                (Some(roll_impact_variant(rng)), None)
            }
            _ => (None, None),
        }
    }

    /// Advances one tick: checks for a hit, then moves.
    ///
    /// `home` is the position a `HomingOrb` returns to. Without it the orb disappears.
    pub fn step(
        &mut self,
        clock: Clock,
        timing: FrameTiming,
        home: Option<Point>,
        rng: &mut impl Random,
    ) -> StepResult {
        // A homing orb follows its item.
        if self.kind == ProjectileKind::HomingOrb {
            let Some(p_pos) = home else {
                return StepResult::RemovedWithoutImpact;
            };
            self.target = p_pos;
            self.direction_deg =
                direction_degrees_f32(self.position.x, self.position.y, p_pos.x, p_pos.y);
        }

        // A projectile hits when its outline touches the circle around the target.
        if self.bounds().intersects(self.target, self.hit_distance) {
            let (impact_variant, impact_effect_x) = self.run_collision_impact_rng(rng);
            return StepResult::Impact {
                impact_position: self.position,
                completion: Completion::ImpactAfterMove,
                deals_impact_damage: self.kind != ProjectileKind::HomingOrb,
                impact_variant,
                impact_effect_x,
            };
        }

        let s = clock.tick_scale();
        match &mut self.motion {
            ProjectileMotion::Curve(curve) => {
                let prev_pos = self.position;
                let step = curve.step();
                self.speed = curve.speed();
                self.position = step.position;
                if curve.kind.spins_in_flight() {
                    self.draw_angle += 4.0 * (timing.delta_time_us / 1_000_000.0) * 120.0;
                } else {
                    self.draw_angle = step.draw_angle;
                }
                match step.completion {
                    Completion::Flying => StepResult::Flying,
                    Completion::ImpactBeforeMove => StepResult::Impact {
                        impact_position: prev_pos,
                        completion: Completion::ImpactBeforeMove,
                        deals_impact_damage: true,
                        impact_variant: None,
                        impact_effect_x: None,
                    },
                    Completion::ImpactAfterMove => StepResult::Impact {
                        impact_position: self.position,
                        completion: Completion::ImpactAfterMove,
                        deals_impact_damage: true,
                        impact_variant: None,
                        impact_effect_x: None,
                    },
                }
            }
            ProjectileMotion::Linear {
                slows_while_spinning,
            } => {
                if *slows_while_spinning {
                    if self.speed >= 10.0 {
                        self.speed -= 0.1 * s;
                    }
                    self.draw_angle += 12.0 * s;
                } else if self.kind == ProjectileKind::FallingShot {
                    self.draw_angle = self.direction_deg;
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
                    self.draw_angle = self.direction_deg;
                } else {
                    self.draw_angle = 0.0;
                }
                let delta = velocity_step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
            ProjectileMotion::Lerp(lerp_m) => {
                let factor = if lerp_m.is_homing {
                    // The rate depends on the tick rate, but not proportionally.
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
                    ProjectileKind::FlippingShot => {
                        self.draw_angle = self.direction_deg;
                        let mag = self.scale_y.abs();
                        self.scale_y = if self.direction_deg > 90.0 && self.direction_deg < 270.0 {
                            -mag
                        } else {
                            mag
                        };
                    }
                    ProjectileKind::Wind => {
                        self.draw_angle = self.direction_deg;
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
                    self.draw_angle += da.spin * (timing.delta_time_us / 1_000_000.0) * 120.0;
                }
                let delta = velocity_step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
        }
    }
}
