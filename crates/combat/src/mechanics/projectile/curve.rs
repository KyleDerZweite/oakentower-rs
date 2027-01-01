//! Straight and curved flight on their own.

use oakentower_model::Team;
use oakentower_rng::{Random, draws};

use super::arena::{Bounds, Point, curve_target_x, direction_degrees_f32, velocity_step};
use crate::timeline::tick::Clock;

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
    pub(super) increment: f64,
    final_speed: Option<f64>,
    decel_per_step: f64,
    pub(super) t: f64,
    pub(super) kind: CurveKind,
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
    /// [`Curve::set_speed`] or [`ActiveProjectile::spawn`](super::ActiveProjectile::spawn).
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
    pub fn apply_launch_timer(&mut self, current_pos: Point, team: Team, clock: Clock) {
        self.start = current_pos;
        if self.kind.retargets_on_launch() {
            self.target.x = curve_target_x(team);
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
        self.step_inner(true)
    }

    pub(crate) fn step_inner(&mut self, compute_angle: bool) -> CurveStep {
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
        let draw_angle = if compute_angle {
            let dx = 2.0 * u * (cx - self.start.x) + 2.0 * t * (self.target.x - cx);
            let dy = 2.0 * u * (cy - self.start.y) + 2.0 * t * (self.target.y - cy);
            direction_degrees_f32(0.0, 0.0, dx, dy)
        } else {
            0.0
        };
        CurveStep {
            position: Point { x, y },
            draw_angle,
            completion,
        }
    }
}
