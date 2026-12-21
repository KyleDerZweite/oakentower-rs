//! Movement and arrival are separate operations. The caller supplies the
//! projectile's transformed bounds at the class Step, before impact effects.
use crate::timeline::tick::Clock;
use oakentower_rng::{Random, draws};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    /// Axis-aligned bounds model for non-precise collision_circle.
    pub fn intersects(self, center: Point, radius: f64) -> bool {
        let dx = center.x - center.x.clamp(self.min.x, self.max.x);
        let dy = center.y - center.y.clamp(self.min.y, self.max.y);
        dx * dx + dy * dy <= radius * radius
    }
}

/// Draw only at the destination assignment, after class Create.
pub fn destination(x: f64, rng: &mut impl Random) -> Point {
    Point {
        x,
        y: f64::from(draws::inclusive(rng, 180, 575)),
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ArrowKind {
    Arrow,
    ArrowNew,
}

#[derive(Clone, Debug)]
pub struct Arrow {
    pub position: Point,
    target: Point,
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
        Some(Self {
            kind,
            position,
            target,
            velocity: Point {
                x: dx / length * speed,
                y: dy / length * speed,
            },
        })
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

#[derive(Clone, Copy, Debug)]
pub enum CurveKind {
    ArrowLauncher,
    Skybolt,
    Bomb,
    HomeBrew,
    Molotov,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Completion {
    Flying,
    RequestBeforeWrite,
    RequestAfterWrite,
}

#[derive(Clone, Copy, Debug)]
pub struct CurveStep {
    pub position: Point,
    pub completion: Completion,
}

#[derive(Clone, Debug)]
pub struct Curve {
    start: Point,
    target: Point,
    strength: f64,
    increment: f64,
    t: f64,
    kind: CurveKind,
}

impl Curve {
    pub fn draw_strength(rng: &mut impl Random) -> f64 {
        0.5 + 0.5 * draws::unit(rng)
    }

    /// Use the actual endpoints after the class's Alarm 1 adjustments.
    pub fn new(
        kind: CurveKind,
        start: Point,
        target: Point,
        strength: f64,
        clock: Clock,
    ) -> Option<Self> {
        if !(0.5..1.0).contains(&strength) {
            return None;
        }
        let increment = match kind {
            CurveKind::ArrowLauncher | CurveKind::Skybolt => 0.015 * clock.room_scale(),
            CurveKind::Bomb => 0.01 * clock.room_scale(),
            CurveKind::HomeBrew => 0.012 * clock.room_scale(),
            CurveKind::Molotov => 0.012,
        };
        Some(Self {
            kind,
            start,
            target,
            strength,
            increment,
            t: 0.0,
        })
    }

    /// The caller orders the position write relative to the destroy request.
    pub fn step(&mut self) -> CurveStep {
        self.t += self.increment;
        let completion = if self.t < 1.0 {
            Completion::Flying
        } else if matches!(self.kind, CurveKind::ArrowLauncher | CurveKind::Skybolt) {
            self.t = 1.0;
            Completion::RequestAfterWrite
        } else {
            Completion::RequestBeforeWrite
        };
        let t = self.t;
        let u = 1.0 - t;
        let coord = |start: f64, end: f64, offset: f64| {
            u * u * start + 2.0 * u * t * ((start + end) / 2.0 + offset) + t * t * end
        };
        CurveStep {
            position: Point {
                x: coord(self.start.x, self.target.x, 0.0),
                y: coord(self.start.y, self.target.y, -100.0 * self.strength),
            },
            completion,
        }
    }
}

/// Ordinary Arrow Step chooses its impact sprite before requesting Destroy.
/// Arrow New uses a different effect and must not consume this choice.
pub fn arrow_impact_sprite(rng: &mut impl Random) -> u32 {
    rng.next_u32() % 3
}
