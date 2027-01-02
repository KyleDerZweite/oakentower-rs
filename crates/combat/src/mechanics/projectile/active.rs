//! A projectile in flight: launch, movement and hit check.

use oakentower_model::{SpriteBBox, Team};
use oakentower_rng::{Random, draws};

use super::arena::{
    Bounds, FrameTiming, Point, curve_target_x, direction_degrees_f32, heavy_arrow_impact_x, lerp,
    roll_impact_variant, velocity_step, world_bounds,
};
use super::curve::{Completion, Curve};
use super::kind::{ProjectileFamily, ProjectileKind};
use crate::mechanics::flight::HitOutline;
use crate::timeline::tick::Clock;

/// State of wavy projectiles (`WaveOrb`, `Wasp`).
#[derive(Clone, Debug)]
pub struct WaveMotion {
    pub base_direction: f64,
    pub elapsed: f64,
    pub amplitude: f64,
    pub frequency: f64,
    pub oscillating: bool,
}

/// Time between two wing beats of a `FlutteringShot`, at both speeds.
const WING_BEAT_SECONDS: f64 = 5.0 / 16.0;
/// Speed of a `FlutteringShot` right after a wing beat.
const WING_BEAT_SPEED: f64 = 10.0;

/// State of easing projectiles (`Bite`, `HomingOrb`, `FlutteringShot`, `FlippingShot`, `Wind`).
#[derive(Clone, Copy, Debug)]
pub struct LerpMotion {
    pub target_speed: f64,
    pub base_factor: f64,
    pub is_homing: bool,
    /// Seconds since the last wing beat of a `FlutteringShot`.
    pub since_wing_beat: f64,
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
    pub team: Team,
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
    /// Half the side of a spinning square outline, 0 for a point.
    pub half_size: f64,
    pub motion: ProjectileMotion,
    heading: Heading,
}

/// Sine and cosine of the last direction. Most projectiles never turn.
#[derive(Clone, Copy, Debug)]
struct Heading {
    direction_deg: f64,
    unit: Point,
}

impl Heading {
    fn new(direction_deg: f64) -> Self {
        Self {
            direction_deg,
            unit: velocity_step(direction_deg, 1.0),
        }
    }

    /// Same as [`velocity_step`].
    fn step(&mut self, direction_deg: f64, speed: f64) -> Point {
        if direction_deg.to_bits() != self.direction_deg.to_bits() {
            *self = Self::new(direction_deg);
        }
        Point {
            x: self.unit.x * speed,
            y: self.unit.y * speed,
        }
    }
}

impl ActiveProjectile {
    /// Launches a projectile.
    ///
    /// `base_speed` is scaled by `clock.tick_scale()`. Curve kinds other than
    /// `ThrownBottle` aim at the fixed curve target X.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        kind: ProjectileKind,
        team: Team,
        origin: Point,
        target: Point,
        base_speed: f64,
        scale: f64,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        Self::spawn_then_aim(
            kind,
            team,
            origin,
            |_| target,
            base_speed,
            scale,
            clock,
            rng,
        )
    }

    /// Like [`Self::spawn`], for a target that is drawn from `rng`. The projectile makes its own
    /// random picks first, then `aim` runs, as in the game.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_then_aim<R: Random>(
        kind: ProjectileKind,
        team: Team,
        origin: Point,
        aim: impl FnOnce(&mut R) -> Point,
        base_speed: f64,
        scale: f64,
        clock: Clock,
        rng: &mut R,
    ) -> Self {
        let s = clock.tick_scale();
        let scaled_speed = base_speed * s;

        let curve_draws = kind.curve_kind().map(|ckind| {
            let strength = Curve::draw_strength(rng);
            (strength, Curve::draw_dir(ckind, rng))
        });
        if kind == ProjectileKind::WaveOrb {
            // Preserve the three HSV tint draws for PRNG stream parity.
            let _ = draws::int_up_to(rng, 255);
            let _ = draws::int_range(rng, 100, 150);
            let _ = draws::int_range(rng, 235, 255);
        }
        let card_variant = if kind == ProjectileKind::Card {
            draws::choose_index(rng, 5)
        } else {
            None
        };
        let mut target = aim(rng);

        match kind.family() {
            ProjectileFamily::Curve => {
                let ckind = kind.curve_kind().expect("curve family has CurveKind");
                let (strength, bend) = curve_draws.expect("curve family has draws");
                if ckind.retargets_on_launch() {
                    target.x = curve_target_x(team);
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
                    half_size: 0.0,
                    heading: Heading::new(direction_deg),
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
                    half_size: 0.0,
                    heading: Heading::new(direction_deg),
                    motion: ProjectileMotion::Linear {
                        slows_while_spinning: kind == ProjectileKind::SpinningBomb,
                    },
                }
            }
            ProjectileFamily::Wave => {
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
                    half_size: 0.0,
                    heading: Heading::new(direction_deg),
                    motion: ProjectileMotion::Wave(WaveMotion {
                        base_direction: direction_deg,
                        elapsed: 0.0,
                        amplitude,
                        frequency,
                        oscillating: false,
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
                        since_wing_beat: 0.0,
                    },
                    ProjectileKind::HomingOrb => LerpMotion {
                        target_speed: 3.0,
                        base_factor: 0.0,
                        is_homing: true,
                        since_wing_beat: 0.0,
                    },
                    ProjectileKind::FlutteringShot => LerpMotion {
                        target_speed: 2.0,
                        base_factor: 0.1,
                        is_homing: false,
                        since_wing_beat: 0.0,
                    },
                    ProjectileKind::FlippingShot => LerpMotion {
                        target_speed: 6.0,
                        base_factor: 0.03,
                        is_homing: false,
                        since_wing_beat: 0.0,
                    },
                    ProjectileKind::Wind => LerpMotion {
                        target_speed: 7.0,
                        base_factor: 0.03,
                        is_homing: false,
                        since_wing_beat: 0.0,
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
                    half_size: 0.0,
                    heading: Heading::new(direction_deg),
                    motion: ProjectileMotion::Lerp(lerp_motion),
                }
            }
            ProjectileFamily::DragAccel => {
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
                    half_size: 0.0,
                    heading: Heading::new(direction_deg),
                    motion: ProjectileMotion::DragAccel(drag_accel),
                }
            }
        }
    }

    /// Launches a `Razorleaf`, see [`ProjectileKind::fixed_launch`].
    pub fn spawn_razorleaf(
        team: Team,
        origin: Point,
        target: Point,
        clock: Clock,
        rng: &mut impl Random,
    ) -> Self {
        let kind = ProjectileKind::Razorleaf;
        let (speed, scale) = kind.fixed_launch(clock).expect("fixed launch");
        Self::spawn(kind, team, origin, target, speed, scale, clock, rng)
    }

    /// Launches the bonus projectile of an Artillery Slot, which is faster on its first tick.
    pub fn spawn_artillery_slot(
        team: Team,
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

    /// Tests hits with `outline` instead of the calibrated distance.
    pub fn set_outline(&mut self, outline: HitOutline) {
        self.bbox = Some(outline.bbox);
        self.scale_x = outline.scale;
        self.scale_y = outline.scale;
        self.hit_distance = self.kind.outline_radius();
    }

    /// Drifts for one tick at launch speed, without curving, accelerating or hitting.
    pub fn drift(&mut self) {
        let delta = self.heading.step(self.direction_deg, self.speed);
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
                    self.target.x = curve_target_x(self.team);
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

    /// Current outline for hit checks.
    pub fn bounds(&self) -> Bounds {
        match self.bbox {
            Some(bbox) => world_bounds(
                bbox,
                self.position,
                self.scale_x,
                self.scale_y,
                self.draw_angle,
            ),
            None => {
                let reach = if self.half_size == 0.0 {
                    0.0
                } else {
                    let (sin, cos) = self.draw_angle.to_radians().sin_cos();
                    self.half_size * (sin.abs() + cos.abs())
                };
                let Point { x, y } = self.position;
                Bounds {
                    min: Point {
                        x: x - reach,
                        y: y - reach,
                    },
                    max: Point {
                        x: x + reach,
                        y: y + reach,
                    },
                }
            }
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

    /// Conservative axis-aligned reach used for fast rejection in hit checks.
    #[inline]
    fn coarse_hit_limit(&self) -> f64 {
        match self.bbox {
            Some(bbox) => {
                let max_x = (f64::from(bbox.left - bbox.origin_x) * self.scale_x)
                    .abs()
                    .max((f64::from(bbox.right + 1 - bbox.origin_x) * self.scale_x).abs());
                let max_y = (f64::from(bbox.top - bbox.origin_y) * self.scale_y)
                    .abs()
                    .max((f64::from(bbox.bottom + 1 - bbox.origin_y) * self.scale_y).abs());
                max_x + max_y + self.hit_distance.abs() + 1.0
            }
            None if self.half_size == 0.0 => self.hit_distance.abs() + 1.0,
            // `|sin| + |cos| <= sqrt(2) < 1.5`.
            None => self.half_size.abs() * 1.5 + self.hit_distance.abs() + 1.0,
        }
    }

    /// Fast conservative rejection before computing rotated sprite bounds.
    #[inline]
    fn hits_target(&self) -> bool {
        let dx = (self.target.x - self.position.x).abs();
        let dy = (self.target.y - self.position.y).abs();
        match self.bbox {
            Some(bbox) => {
                let max_x = (f64::from(bbox.left - bbox.origin_x) * self.scale_x)
                    .abs()
                    .max((f64::from(bbox.right + 1 - bbox.origin_x) * self.scale_x).abs());
                let max_y = (f64::from(bbox.top - bbox.origin_y) * self.scale_y)
                    .abs()
                    .max((f64::from(bbox.bottom + 1 - bbox.origin_y) * self.scale_y).abs());
                let limit = max_x + max_y + self.hit_distance.abs() + 1.0;
                if dx > limit || dy > limit {
                    return false;
                }
            }
            None if self.half_size == 0.0 => {
                return dx * dx + dy * dy <= self.hit_distance * self.hit_distance;
            }
            None => {
                // `|sin| + |cos| <= sqrt(2) < 1.5`.
                let limit = self.half_size.abs() * 1.5 + self.hit_distance.abs() + 1.0;
                if dx > limit || dy > limit {
                    return false;
                }
            }
        }
        self.bounds().intersects(self.target, self.hit_distance)
    }

    /// Whether the next [`Self::step`] could end in anything but [`StepResult::Flying`].
    #[inline]
    pub fn may_hit_next(&self) -> bool {
        // The target of a homing orb changes with every step.
        if self.kind == ProjectileKind::HomingOrb {
            return true;
        }
        if let ProjectileMotion::Curve(curve) = &self.motion
            && curve.t + curve.increment >= 1.0
        {
            return true;
        }
        self.hits_target()
    }

    /// Whether the next `steps` calls to [`Self::step`] could end in anything but [`StepResult::Flying`].
    #[inline]
    pub(crate) fn may_hit_within(&self, steps: u32, clock: Clock, timing: FrameTiming) -> bool {
        if steps <= 1 {
            return self.may_hit_next();
        }
        self.may_hit_multi_step(steps, clock, timing)
    }

    #[inline(never)]
    fn may_hit_multi_step(&self, steps: u32, clock: Clock, timing: FrameTiming) -> bool {
        if self.may_hit_next() {
            return true;
        }
        if steps == 2 {
            let max_step = match &self.motion {
                ProjectileMotion::Linear { .. } | ProjectileMotion::Wave(_) => {
                    Some(self.speed.abs())
                }
                ProjectileMotion::Lerp(lerp_m) => Some(
                    self.speed
                        .abs()
                        .max(lerp_m.target_speed.abs())
                        .max(WING_BEAT_SPEED),
                ),
                ProjectileMotion::DragAccel(da) => Some(
                    self.speed.abs().max(da.limit_speed.abs())
                        * (1.0 + 0.02 * clock.tick_scale().abs()).max(1.0),
                ),
                ProjectileMotion::Curve(_) => None,
            };
            if let Some(max_step) = max_step {
                let bound = self.coarse_hit_limit() + max_step;
                if (self.position.x - self.target.x).abs() > bound
                    || (self.position.y - self.target.y).abs() > bound
                {
                    return false;
                }
            }
        }
        let mut preview = self.clone();
        for _ in 1..steps {
            if preview.advance_motion(clock, timing) != StepResult::Flying || preview.may_hit_next()
            {
                return true;
            }
        }
        false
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
        if self.hits_target() {
            let (impact_variant, impact_effect_x) = self.run_collision_impact_rng(rng);
            return StepResult::Impact {
                impact_position: self.position,
                completion: Completion::ImpactAfterMove,
                deals_impact_damage: self.kind != ProjectileKind::HomingOrb,
                impact_variant,
                impact_effect_x,
            };
        }

        self.advance_motion(clock, timing)
    }

    /// Moves a projectile after the caller has already verified it does not hit on this tick.
    pub(crate) fn advance_motion(&mut self, clock: Clock, timing: FrameTiming) -> StepResult {
        let s = clock.tick_scale();
        match &mut self.motion {
            ProjectileMotion::Curve(curve) => {
                let prev_pos = self.position;
                let spins = curve.kind.spins_in_flight();
                let step = curve.step_inner(!spins);
                self.speed = curve.speed();
                self.position = step.position;
                if spins {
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
                let delta = self.heading.step(self.direction_deg, self.speed);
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
                let delta = self.heading.step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
            ProjectileMotion::Lerp(lerp_m) => {
                if self.kind == ProjectileKind::FlutteringShot {
                    lerp_m.since_wing_beat += 1.0 / clock.rate();
                    if lerp_m.since_wing_beat >= WING_BEAT_SECONDS {
                        lerp_m.since_wing_beat -= WING_BEAT_SECONDS;
                        self.speed = WING_BEAT_SPEED;
                    }
                }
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
                let delta = self.heading.step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
            ProjectileMotion::DragAccel(da) => {
                if da.is_accel {
                    if self.speed < da.limit_speed {
                        self.speed *= 1.0 + (1.02 - 1.0) * s;
                    }
                } else {
                    if self.speed > da.limit_speed {
                        self.speed *= 1.0 - (1.0 - 0.98) * s;
                    }
                    self.draw_angle += da.spin * (timing.delta_time_us / 1_000_000.0) * 120.0;
                }
                let delta = self.heading.step(self.direction_deg, self.speed);
                self.position.x += delta.x;
                self.position.y += delta.y;
                StepResult::Flying
            }
        }
    }
}
