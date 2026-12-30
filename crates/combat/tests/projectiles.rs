use oakentower_combat::{
    GameQuirk, QuirkSet,
    mechanics::{
        damage::*,
        flight::{drawn_outline, flight_profile},
        projectile::*,
    },
    status,
    timeline::tick::{Clock, Speed},
};
use oakentower_rng::{Random, Well512};

struct CountingRng<R> {
    inner: R,
    calls: usize,
}

impl<R> CountingRng<R> {
    fn new(inner: R) -> Self {
        Self { inner, calls: 0 }
    }
}

impl<R: Random> Random for CountingRng<R> {
    fn next_u32(&mut self) -> u32 {
        self.calls += 1;
        self.inner.next_u32()
    }
}

fn clock(rate: u32, speed: Speed) -> Clock {
    Clock {
        room_speed: rate.try_into().unwrap(),
        speed,
        quirks: QuirkSet::default(),
    }
}

fn arrival(x: f64, clock: Clock) -> u32 {
    let mut arrow = Arrow::launch(
        ArrowKind::Arrow,
        Point { x, y: 200. },
        Point { x: 900., y: 200. },
        10.,
        clock,
    )
    .unwrap();
    for tick in 0..200 {
        let p = arrow.position;
        if arrow.arrived(Bounds { min: p, max: p }) {
            return tick;
        }
        arrow.advance();
    }
    panic!("missed target")
}

#[test]
fn slot_distance_and_speed_change_event_order() {
    let normal = clock(120, Speed::Normal);
    let double = clock(120, Speed::Double);
    assert_eq!(arrival(400., normal), 47);
    assert_eq!(arrival(100., normal), 77);
    assert_eq!(arrival(100., double), 77);
    assert!(f64::from(arrival(100., normal)) < status::poison_or_shock_interval(normal));
    assert!(f64::from(arrival(100., double)) > status::poison_or_shock_interval(double));
    assert_eq!(status::burn_interval(double, [48., 40.]), 20.);
}

#[test]
fn slot_coords_and_regular_bow_invariance_1x_vs_2x() {
    // Verify arena slot geometry.
    assert_eq!(
        slot_position(Team::Player, 0),
        Some(Point { x: 165.0, y: 237.0 })
    );
    assert_eq!(
        slot_position(Team::Player, 1),
        Some(Point { x: 305.0, y: 237.0 })
    );
    assert_eq!(
        slot_position(Team::Player, 4),
        Some(Point { x: 165.0, y: 517.0 })
    );
    assert_eq!(
        slot_position(Team::Enemy, 0),
        Some(Point {
            x: 1060.0,
            y: 237.0
        })
    );
    assert_eq!(
        slot_position(Team::Enemy, 5),
        Some(Point {
            x: 1200.0,
            y: 517.0
        })
    );
    assert_eq!(slot_position(Team::Player, 6), None);

    // Regular Bow (arrow, scale 1.2, base speed 22.0)
    // horizontal flight to `target_x = 1005.0`.
    let travel_frames = |slot_idx: u16, clk: Clock| -> u32 {
        let mut rng = Well512::seeded(7);
        let origin = slot_position(Team::Player, slot_idx).unwrap();
        let target = Point {
            x: linear_target_x(Team::Player),
            y: origin.y,
        };
        let mut proj = ActiveProjectile::spawn(
            ProjectileKind::Arrow,
            Team::Player,
            origin,
            target,
            22.0,
            1.2,
            clk,
            &mut rng,
        );
        let timing = FrameTiming::from_clock(clk);
        for tick in 0..100 {
            if let StepResult::Impact { .. } = proj.step(clk, timing, None, &mut rng) {
                return tick;
            }
        }
        panic!("arrow missed target")
    };

    // 60 FPS: Back (x=165) = 19 frames, Front (x=305) = 16 frames (identical at 1x and 2x).
    assert_eq!(travel_frames(0, clock(60, Speed::Normal)), 19);
    assert_eq!(travel_frames(0, clock(60, Speed::Double)), 19);
    assert_eq!(travel_frames(1, clock(60, Speed::Normal)), 16);
    assert_eq!(travel_frames(1, clock(60, Speed::Double)), 16);

    // 120 FPS: Back (x=165) = 37 frames, Front (x=305) = 31 frames (identical at 1x and 2x).
    assert_eq!(travel_frames(0, clock(120, Speed::Normal)), 37);
    assert_eq!(travel_frames(0, clock(120, Speed::Double)), 37);
    assert_eq!(travel_frames(1, clock(120, Speed::Normal)), 31);
    assert_eq!(travel_frames(1, clock(120, Speed::Double)), 31);
}

#[test]
fn diagonal_motion_and_transformed_bounds() {
    let mut arrow = Arrow::launch(
        ArrowKind::HeavyArrow,
        Point { x: 0., y: 0. },
        Point { x: 30., y: 40. },
        5.,
        clock(60, Speed::Normal),
    )
    .unwrap();
    arrow.advance();
    // 32-bit float atan2 angle calculation keeps the diagonal step within 1e-6.
    assert!((arrow.position.x - 6.0).abs() < 1e-6);
    assert!((arrow.position.y - 8.0).abs() < 1e-6);
    // Exact point `(6, 8)` sits on the `R = 40` circle boundary (`24^2 + 32^2 = 40^2`).
    assert!(arrow.arrived(Bounds {
        min: Point { x: 6., y: 8. },
        max: Point { x: 6., y: 8. },
    }));
    // Transformed bounds at `arrow.position` intersect the target circle.
    let synthetic_bbox = SpriteBBox {
        width: 64,
        height: 24,
        left: 0,
        top: 0,
        right: 63,
        bottom: 23,
        origin_x: 32,
        origin_y: 12,
    };
    // Inclusive right/bottom edges add 1 px before scaling and rotating, making this box
    // `[-32, 32] x [-12, 12]` around its origin `(32, 12)`.
    let unrotated = world_bounds(synthetic_bbox, arrow.position, 2.0, 2.0, 0.0);
    assert!((unrotated.min.x - -58.0).abs() < 1e-6);
    assert!((unrotated.min.y - -16.0).abs() < 1e-6);
    assert!((unrotated.max.x - 70.0).abs() < 1e-6);
    assert!((unrotated.max.y - 32.0).abs() < 1e-6);

    // Along `(30, 40)` (`cos = 0.6, sin = -0.8`), half-extents are `(28.8, 32.8)`.
    let transformed = world_bounds(
        synthetic_bbox,
        arrow.position,
        1.0,
        1.0,
        arrow.direction_deg(),
    );
    assert!((transformed.min.x - -22.8).abs() < 1e-5);
    assert!((transformed.min.y - -24.8).abs() < 1e-5);
    assert!((transformed.max.x - 34.8).abs() < 1e-5);
    assert!((transformed.max.y - 40.8).abs() < 1e-5);
    assert!(arrow.arrived(transformed));
    assert!(!arrow.arrived(Bounds {
        min: Point { x: 0., y: 0. },
        max: Point { x: 5., y: 7. }
    }));
}

#[test]
fn all_projectile_kinds_have_specs_and_slug_roundtrip() {
    assert_eq!(ProjectileKind::ALL.len(), 38);
    let mut counts = [0usize; 5];
    for kind in ProjectileKind::ALL {
        let name = kind.slug();
        assert_eq!(ProjectileKind::from_slug(name), Some(kind));
        assert!(kind.collision_radius() >= 10.0);
        match kind.family() {
            ProjectileFamily::Curve => counts[0] += 1,
            ProjectileFamily::Linear => counts[1] += 1,
            ProjectileFamily::Wave => counts[2] += 1,
            ProjectileFamily::Lerp => counts[3] += 1,
            ProjectileFamily::DragAccel => counts[4] += 1,
        }
    }
    assert_eq!(counts, [10, 14, 2, 5, 7]);
}

#[test]
fn curves_keep_their_step_and_impact_order() {
    let start = Point { x: 0., y: 0. };
    let end = Point { x: 100., y: 0. };
    let run = |kind| {
        let mut curve = Curve::new(kind, start, end, 0.75, clock(60, Speed::Normal)).unwrap();
        for n in 1..=100 {
            let step = curve.step();
            if step.completion != Completion::Flying {
                return (n, step);
            }
            assert!(step.position.y < 0.);
        }
        panic!("no completion")
    };
    let (n, step) = run(CurveKind::ArcingArrow);
    assert_eq!(n, 34);
    assert_eq!(step.position, end);
    assert_eq!(step.completion, Completion::ImpactAfterMove);
    let (n, step) = run(CurveKind::HomeBrew);
    assert_eq!(n, 42);
    assert!(step.position.x > end.x);
    assert_eq!(step.completion, Completion::ImpactBeforeMove);
    assert_eq!(run(CurveKind::ThrownBottle).0, 84);

    // Verify all 10 curve kinds' impact order.
    for after in [
        CurveKind::ArcingArrow,
        CurveKind::Skybolt,
        CurveKind::Artillery,
        CurveKind::Razorleaf,
        CurveKind::WickedStaff,
    ] {
        assert_eq!(after.completion_order(), Completion::ImpactAfterMove);
    }
    for before in [
        CurveKind::Bomb,
        CurveKind::ArsonBomb,
        CurveKind::BioBomb,
        CurveKind::HomeBrew,
        CurveKind::ThrownBottle,
    ] {
        assert_eq!(before.completion_order(), Completion::ImpactBeforeMove);
    }
}

#[test]
fn thrown_bottle_launch_speed_and_impact_before_move() {
    let clk = clock(60, Speed::Normal);
    let timing = FrameTiming::from_clock(clk);
    let mut rng = Well512::seeded(11);
    let origin = Point { x: 165.0, y: 377.0 };
    let target = Point {
        x: 1005.0,
        y: 377.0,
    };

    // Initial launch tick runs at `0.012 * 2 = 0.024`, then the launch timer resets to `0.012`.
    let mut thrown_bottle =
        ActiveProjectile::spawn_thrown_bottle(Team::Player, origin, target, clk, &mut rng);
    // ThrownBottle does not aim at x = 1025.
    assert_eq!(thrown_bottle.target.x, 1005.0);
    assert!((thrown_bottle.speed - 0.024).abs() < 1e-12);

    // Shrink the outline to 0 so we test pure Bezier `t >= 1.0` arrival without an early hit.
    thrown_bottle.scale_x = 0.0;
    thrown_bottle.scale_y = 0.0;

    // Frame 0: steps at `0.024`.
    assert_eq!(
        thrown_bottle.step(clk, timing, None, &mut rng),
        StepResult::Flying
    );
    // Frame 1: launch timer fires before the step and resets speed to unscaled `0.012`.
    assert!(thrown_bottle.advance_launch_timer(clk));
    assert!((thrown_bottle.speed - 0.012).abs() < 1e-12);

    // Pure `t >= 1.0` completion without a hit check is 1 + 82 = 83 steps
    // (0.024 + 82 * 0.012 = 1.008 >= 1.0). Test with a Curve directly to verify 83 vs 84.
    let mut curve = Curve::new(CurveKind::ThrownBottle, origin, target, 0.75, clk).unwrap();
    curve.set_speed(0.012 * clk.tick_scale());
    let mut steps = 0;
    let mut prev_pos = origin;
    let mut final_step = None;
    for tick in 0..100 {
        if tick == 1 {
            curve.apply_launch_timer(origin, Team::Player, clk);
        }
        let s = curve.step();
        steps += 1;
        if s.completion != Completion::Flying {
            final_step = Some((prev_pos, s));
            break;
        }
        prev_pos = s.position;
    }
    assert_eq!(steps, 83);
    let (prev_pos, final_s) = final_step.unwrap();
    assert_eq!(final_s.completion, Completion::ImpactBeforeMove);
    // ImpactBeforeMove reports the previous frame's position because the last move overshoots.
    assert!(prev_pos.x < target.x);
    assert!(final_s.position.x > target.x);
}

#[test]
fn curve_random_dir_collision_precheck_and_razorleaf_decel() {
    let clk60 = clock(60, Speed::Normal);
    let clk120 = clock(120, Speed::Normal);
    let timing60 = FrameTiming::from_clock(clk60);
    let mut rng = CountingRng::new(Well512::seeded(123));

    // `Artillery`, `Razorleaf`, `WickedStaff` use a randomized vertical curve direction.
    let before = rng.calls;
    let _art = ActiveProjectile::spawn_artillery_slot(
        Team::Player,
        Point { x: 165.0, y: 377.0 },
        Point {
            x: 1005.0,
            y: 377.0,
        },
        clk60,
        &mut rng,
    );
    // 1 for `strength` + 1 for `bend`.
    assert_eq!(rng.calls - before, 2);

    let before = rng.calls;
    let _bomb = ActiveProjectile::spawn(
        ProjectileKind::Bomb,
        Team::Player,
        Point { x: 165.0, y: 377.0 },
        Point {
            x: 1005.0,
            y: 377.0,
        },
        0.01,
        1.0,
        clk60,
        &mut rng,
    );
    // Fixed `bend = -1`: 1 for `strength`.
    assert_eq!(rng.calls - before, 1);

    // `ArcingArrow` checks collision circle around `(target_x, target_y, 30)` before advancing `t`.
    let mut launcher = ActiveProjectile::spawn(
        ProjectileKind::ArcingArrow,
        Team::Player,
        Point {
            x: 1010.0,
            y: 377.0,
        }, // already within R=30 of curve_target_x=1025
        Point {
            x: 1005.0,
            y: 377.0,
        },
        0.015,
        1.0,
        clk60,
        &mut rng,
    );
    let before = rng.calls;
    let res = launcher.step(clk60, timing60, None, &mut rng);
    assert_eq!(rng.calls - before, 1);
    match res {
        StepResult::Impact {
            impact_position,
            impact_variant,
            ..
        } => {
            // Did not advance `t` before the impact.
            assert_eq!(
                impact_position,
                Point {
                    x: 1010.0,
                    y: 377.0
                }
            );
            assert!(impact_variant.is_some());
        }
        other => panic!("expected collision impact, got {other:?}"),
    }

    // `Razorleaf` launch speed:
    // At 60 FPS (`s=2`): starts at `0.015 * 4 = 0.06`, decelerates by `0.002`/step down to `0.04`.
    let mut rl60 = ActiveProjectile::spawn_razorleaf(
        Team::Player,
        Point { x: 165.0, y: 377.0 },
        Point {
            x: 1005.0,
            y: 377.0,
        },
        clk60,
        &mut rng,
    );
    assert!((rl60.speed - 0.06).abs() < 1e-12);
    assert_eq!(
        rl60.step(clk60, timing60, None, &mut rng),
        StepResult::Flying
    );
    assert!((rl60.speed - 0.058).abs() < 1e-12);
    // Launch timer keeps the speed for Razorleaf.
    assert!(rl60.advance_launch_timer(clk60));
    assert!((rl60.speed - 0.058).abs() < 1e-12);
    for _ in 0..12 {
        let _ = rl60.step(clk60, timing60, None, &mut rng);
    }
    assert!((rl60.speed - 0.04).abs() < 1e-12);

    // At 120 FPS (`s=1`): starts at `0.015 < final_speed (0.02)`, so no deceleration occurs.
    let timing120 = FrameTiming::from_clock(clk120);
    let mut rl120 = ActiveProjectile::spawn_razorleaf(
        Team::Player,
        Point { x: 165.0, y: 377.0 },
        Point {
            x: 1005.0,
            y: 377.0,
        },
        clk120,
        &mut rng,
    );
    assert!((rl120.speed - 0.015).abs() < 1e-12);
    assert_eq!(
        rl120.step(clk120, timing120, None, &mut rng),
        StepResult::Flying
    );
    assert!((rl120.speed - 0.015).abs() < 1e-12);
}

#[test]
fn heavy_arrow_impact_and_spinning_bomb_deceleration() {
    let clk = clock(60, Speed::Normal);
    let timing = FrameTiming::from_clock(clk);
    let mut rng = CountingRng::new(Well512::seeded(42));

    // `HeavyArrow` has R=40 and computes an impact effect X offset.
    let target = Point {
        x: 1005.0,
        y: 377.0,
    };
    let mut heavy_arrow = ActiveProjectile::spawn(
        ProjectileKind::HeavyArrow,
        Team::Player,
        Point { x: 966.0, y: 377.0 }, // 39 px away -> within R=40
        target,
        20.0,
        1.0,
        clk,
        &mut rng,
    );
    let before = rng.calls;
    let res = heavy_arrow.step(clk, timing, None, &mut rng);
    assert_eq!(rng.calls - before, 2);
    match res {
        StepResult::Impact {
            impact_variant,
            impact_effect_x,
            ..
        } => {
            assert_eq!(impact_variant, None);
            let fx_x = impact_effect_x.expect("HeavyArrow computes effect X");
            assert!((target.x - 52.0..=target.x - 42.0).contains(&fx_x));
        }
        other => panic!("expected HeavyArrow impact, got {other:?}"),
    }

    // `SpinningBomb` decelerates by `0.1 * tick_scale` down to `10.0` and spins `12 * tick_scale`.
    let mut bomb = ActiveProjectile::spawn(
        ProjectileKind::SpinningBomb,
        Team::Player,
        Point { x: 165.0, y: 377.0 },
        target,
        5.2, // scaled speed at 60 FPS = 10.4
        1.0,
        clk,
        &mut rng,
    );
    assert!((bomb.speed - 10.4).abs() < 1e-12);
    let initial_angle = bomb.draw_angle;
    assert_eq!(bomb.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((bomb.speed - 10.2).abs() < 1e-12);
    assert!((bomb.draw_angle - (initial_angle + 24.0)).abs() < 1e-12);
    assert_eq!(bomb.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((bomb.speed - 10.0).abs() < 1e-12);
    // At 10.0, `speed >= 10.0` triggers one last decrement to 9.8, then stops decelerating.
    assert_eq!(bomb.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((bomb.speed - 9.8).abs() < 1e-12);
    assert_eq!(bomb.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((bomb.speed - 9.8).abs() < 1e-12);
}

#[test]
fn wave_orb_and_wasp_motion_and_rng() {
    let clk = clock(60, Speed::Normal);
    let timing = FrameTiming::from_clock(clk);
    let mut rng = CountingRng::new(Well512::seeded(99));
    let origin = Point { x: 165.0, y: 377.0 };
    let target = Point {
        x: 1005.0,
        y: 377.0,
    };

    // `WaveOrb`: 3 HSV draws on launch (3 * 2 = 6 `next_u32()` calls), `draw_angle = 0`, R=70.
    let before = rng.calls;
    let mut wave_orb = ActiveProjectile::spawn(
        ProjectileKind::WaveOrb,
        Team::Player,
        origin,
        target,
        12.0,
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(rng.calls - before, 6);
    assert_eq!(wave_orb.draw_angle, 0.0);

    // Frame 0: `oscillating` is false, flies straight along `base_direction = 0`.
    assert_eq!(
        wave_orb.step(clk, timing, None, &mut rng),
        StepResult::Flying
    );
    assert_eq!(wave_orb.direction_deg, 0.0);

    // Frame 1: the launch timer sets `oscillating = true`, then the step advances `elapsed += 2.0`.
    assert!(wave_orb.advance_launch_timer(clk));
    assert_eq!(
        wave_orb.step(clk, timing, None, &mut rng),
        StepResult::Flying
    );
    let expected_dir = 30.0 * (2.0_f64 * 0.07).sin();
    assert!((wave_orb.direction_deg - expected_dir).abs() < 1e-12);
    assert_eq!(wave_orb.draw_angle, 0.0);

    // `Wasp`: 0 launch draws, amp=10, freq=0.25, `draw_angle = direction`, R=50.
    let before = rng.calls;
    let mut wasp = ActiveProjectile::spawn(
        ProjectileKind::Wasp,
        Team::Player,
        origin,
        target,
        12.0,
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(rng.calls - before, 0);
    assert!(wasp.advance_launch_timer(clk));
    assert_eq!(wasp.step(clk, timing, None, &mut rng), StepResult::Flying);
    let expected_wasp_dir = 10.0 * (2.0_f64 * 0.25).sin();
    assert!((wasp.direction_deg - expected_wasp_dir).abs() < 1e-12);
    assert!((wasp.draw_angle - expected_wasp_dir).abs() < 1e-12);
}

#[test]
fn homing_orb_fluttering_shot_and_flipping_shot() {
    let clk60 = clock(60, Speed::Normal);
    let clk120 = clock(120, Speed::Normal);
    let timing60 = FrameTiming::from_clock(clk60);
    let timing120 = FrameTiming::from_clock(clk120);
    let mut rng = Well512::seeded(55);

    // `HomingOrb` homing: `room_speed < 70 ? 0.04 : 0.055`, disappears without its item.
    let mut orb60 = ActiveProjectile::spawn(
        ProjectileKind::HomingOrb,
        Team::Player,
        Point { x: 500.0, y: 377.0 },
        Point { x: 165.0, y: 377.0 },
        10.0, // scaled = 20.0
        1.0,
        clk60,
        &mut rng,
    );
    let home = Point { x: 165.0, y: 377.0 };
    assert_eq!(
        orb60.step(clk60, timing60, Some(home), &mut rng),
        StepResult::Flying
    );
    // lerp(20.0, 3.0, 0.04) = 19.32
    assert!((orb60.speed - 19.32).abs() < 1e-12);
    assert_eq!(
        orb60.step(clk60, timing60, None, &mut rng),
        StepResult::RemovedWithoutImpact
    );

    let mut orb120 = ActiveProjectile::spawn(
        ProjectileKind::HomingOrb,
        Team::Player,
        Point { x: 500.0, y: 377.0 },
        home,
        20.0, // scaled = 20.0 at 120 FPS
        1.0,
        clk120,
        &mut rng,
    );
    assert_eq!(
        orb120.step(clk120, timing120, Some(home), &mut rng),
        StepResult::Flying
    );
    // lerp(20.0, 3.0, 0.055) = 19.065
    assert!((orb120.speed - 19.065).abs() < 1e-12);

    // When a HomingOrb reaches its item, `deals_impact_damage` is false.
    let mut orb_hit = ActiveProjectile::spawn(
        ProjectileKind::HomingOrb,
        Team::Player,
        Point { x: 170.0, y: 377.0 },
        home,
        10.0,
        1.0,
        clk60,
        &mut rng,
    );
    match orb_hit.step(clk60, timing60, Some(home), &mut rng) {
        StepResult::Impact {
            deals_impact_damage,
            ..
        } => assert!(!deals_impact_damage),
        other => panic!("expected HomingOrb return impact, got {other:?}"),
    }

    // `FlutteringShot` lerps toward 2.0 by `0.1 * s`, and a wing beat sets speed to 10.0.
    let mut fluttering_shot = ActiveProjectile::spawn(
        ProjectileKind::FlutteringShot,
        Team::Player,
        Point { x: 165.0, y: 377.0 },
        Point {
            x: 1005.0,
            y: 377.0,
        },
        10.0, // scaled = 20.0 at 60 FPS
        1.0,
        clk60,
        &mut rng,
    );
    assert_eq!(
        fluttering_shot.step(clk60, timing60, None, &mut rng),
        StepResult::Flying
    );
    // lerp(20.0, 2.0, 0.2) = 16.4
    assert!((fluttering_shot.speed - 16.4).abs() < 1e-12);
    // The wings beat every 18.75 ticks. The step after a beat starts at speed 10.
    let mut speeds = vec![];
    for _ in 2..=38 {
        fluttering_shot.step(clk60, timing60, None, &mut rng);
        speeds.push(fluttering_shot.speed);
    }
    let beats: Vec<usize> = (0..speeds.len())
        .filter(|&i| (speeds[i] - 8.4).abs() < 1e-9)
        .map(|i| i + 2)
        .collect();
    assert_eq!(beats, [19, 38]);

    // `FlippingShot` flying leftward (`direction = 180°`) flips `scale_y` negative.
    let mut flipping_shot = ActiveProjectile::spawn(
        ProjectileKind::FlippingShot,
        Team::Enemy,
        Point {
            x: 1060.0,
            y: 377.0,
        },
        Point { x: 350.0, y: 377.0 },
        10.0,
        1.0,
        clk60,
        &mut rng,
    );
    assert_eq!(
        flipping_shot.step(clk60, timing60, None, &mut rng),
        StepResult::Flying
    );
    assert_eq!(flipping_shot.scale_y, -1.0);
}

#[test]
fn drag_and_acceleration_follow_the_tick_rate() {
    let clk = clock(60, Speed::Normal);
    let clk_120 = clock(120, Speed::Normal);
    let timing_60 = FrameTiming::from_clock(clk);
    let timing_120 = FrameTiming::from_clock(clk_120);
    let mut rng = CountingRng::new(Well512::seeded(77));
    let origin = Point { x: 165.0, y: 377.0 };
    let target = Point {
        x: 1005.0,
        y: 377.0,
    };

    // `Card` selects a spawn variant, drags toward min=4, and spins 10 * dt * 120.
    let before = rng.calls;
    let mut card = ActiveProjectile::spawn(
        ProjectileKind::Card,
        Team::Player,
        origin,
        target,
        10.0, // scaled = 20.0
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(rng.calls - before, 1);
    assert_eq!(
        card.step(clk, timing_60, None, &mut rng),
        StepResult::Flying
    );
    // 20.0 * (1 - 0.02 * 2) = 19.2; spin = 10 * (1/60) * 120 = 20 deg.
    assert!((card.speed - 19.2).abs() < 1e-12);
    assert!((card.draw_angle - 20.0).abs() < 1e-12);

    // At 120 ticks per second, speed, drag and spin per tick are halved.
    let mut card_fast = ActiveProjectile::spawn(
        ProjectileKind::Card,
        Team::Player,
        origin,
        target,
        10.0,
        1.0,
        clk_120,
        &mut rng,
    );
    assert_eq!(
        card_fast.step(clk_120, timing_120, None, &mut rng),
        StepResult::Flying
    );
    assert!((card_fast.speed - 9.8).abs() < 1e-12);
    assert!((card_fast.draw_angle - 10.0).abs() < 1e-12);

    // `AcceleratingShot` accelerates by `1 + 0.02 * (120 / tick rate)` up to cap 25.0 with no spin.
    let mut shot = ActiveProjectile::spawn(
        ProjectileKind::AcceleratingShot,
        Team::Player,
        origin,
        target,
        12.0, // scaled = 24.0
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(
        shot.step(clk, timing_60, None, &mut rng),
        StepResult::Flying
    );
    // 24.0 * 1.04 = 24.96 (< 25.0), no spin.
    assert!((shot.speed - 24.96).abs() < 1e-12);
    assert_eq!(shot.draw_angle, 0.0);
    // Next step crosses 25.0 (`24.96 * 1.04 = 25.9584`), then stops accelerating.
    assert_eq!(
        shot.step(clk, timing_60, None, &mut rng),
        StepResult::Flying
    );
    let capped_speed = shot.speed;
    assert!(capped_speed >= 25.0);
    assert_eq!(
        shot.step(clk, timing_60, None, &mut rng),
        StepResult::Flying
    );
    assert_eq!(shot.speed, capped_speed);
}

#[test]
fn impact_roll_precedes_bleed_bonus_and_shield_absorption() {
    let mut rng = Well512::seeded(42);
    let payload = ProjectileDamage {
        damage: 5.,
        crit_percent: 100.,
    };
    let impact = payload.impact(&mut rng, 2.5, 3., Rounding::NearestEven);
    assert_eq!(impact.requested, 15.);
    let mut target = Health {
        hp: 10.,
        shield: 7.,
    };
    target.direct(impact.requested, 0.);
    assert_eq!(target, Health { hp: 2., shield: 0. });
    target.direct(5., 0.);
    assert_eq!(target.hp, -3.);
    let zero = ProjectileDamage {
        damage: 0.,
        crit_percent: 0.,
    }
    .impact(&mut rng, 2., 3., Rounding::NearestEven);
    assert_eq!(zero.requested, 0.);
    assert_eq!(zero.roll, 65);
    assert_eq!(rng.next_u32(), 3202350501);
}

#[test]
fn ordinary_arrow_from_destination_draw_to_hp_write() {
    // Start at destination assignment. Nothing else consumes draws in this test.
    let mut rng = Well512::seeded(42);
    let target = destination(900., &mut rng);
    assert_eq!(target.y, 572.);
    let mut arrow = Arrow::launch(
        ArrowKind::Arrow,
        Point { x: 800., y: 572. },
        target,
        10.,
        clock(120, Speed::Normal),
    )
    .unwrap();
    let payload = ProjectileDamage {
        damage: 12.,
        crit_percent: 38.,
    };
    let mut health = Health {
        hp: 100.,
        shield: 10.,
    };
    for tick in 0..=7 {
        let p = arrow.position;
        let arrived = arrow.arrived(Bounds { min: p, max: p });
        assert_eq!(arrived, tick == 7);
        if arrived {
            assert_eq!(roll_impact_variant(&mut rng), 2);
            let hit = payload.impact(&mut rng, 2., 0., Rounding::NearestEven);
            assert_eq!(hit.roll, 38);
            health.direct(hit.requested, 0.);
            break;
        }
        arrow.advance();
    }
    assert_eq!(
        health,
        Health {
            hp: 86.,
            shield: 0.
        }
    );
    assert_eq!(rng.snapshot().1, 11);
}

/// Ticks from cast to hit for each slot and every target height.
fn flight_ticks_for_slots(slug: &str, team: Team, slots: &[u16], quirks: QuirkSet) -> Vec<u32> {
    let profile = flight_profile(slug).unwrap();
    let clk = Clock {
        quirks,
        ..clock(60, Speed::Double)
    };
    let timing = FrameTiming::from_clock(clk);
    let mut ticks = Vec::new();
    for &slot in slots {
        for y in 180..=575 {
            let mut rng = Well512::seeded(y);
            let target = Point {
                x: linear_target_x(team),
                y: f64::from(y),
            };
            let mut shot = ActiveProjectile::spawn(
                profile.kind,
                team,
                slot_position(team, slot).unwrap(),
                target,
                profile.speed,
                1.0,
                clk,
                &mut rng,
            );
            shot.hit_distance = profile.hit_distance;
            if clk.quirks.has(GameQuirk::SpinChangesHitDistance) {
                shot.set_outline(drawn_outline(slug, profile.kind));
            }
            // The projectile only drifts on the tick of its cast.
            shot.drift();
            let mut flight = 1;
            shot.advance_launch_timer(clk);
            while shot.step(clk, timing, None, &mut rng) == StepResult::Flying {
                flight += 1;
            }
            ticks.push(flight);
        }
    }
    ticks.sort_unstable();
    ticks
}

/// Ticks from cast to hit for every row of a column and every target height.
fn flight_ticks(slug: &str, team: Team, slots: [u16; 3]) -> Vec<u32> {
    flight_ticks_for_slots(slug, team, &slots, QuirkSet::default())
}

#[test]
fn spinning_outlines_reach_recorded_snowflakes_and_bio_bomb_flights() {
    let with_quirk = QuirkSet::default();
    let without_quirk = with_quirk.without(GameQuirk::SpinChangesHitDistance);

    // Bio Bomb from Player slot 0: recorded 58 and 59 ticks.
    let mut bio_on = flight_ticks_for_slots("bio_bomb", Team::Player, &[0], with_quirk);
    bio_on.dedup();
    assert_eq!(bio_on, [58, 59]);
    let mut bio_off = flight_ticks_for_slots("bio_bomb", Team::Player, &[0], without_quirk);
    bio_off.dedup();
    assert_eq!(bio_off, [58]);

    // Snowflakes from Enemy slot 3: recorded 56 ticks.
    let snow_on = flight_ticks_for_slots("snowflakes", Team::Enemy, &[3], with_quirk);
    assert!(snow_on.contains(&56), "expected 56 in {snow_on:?}");
    let snow_off = flight_ticks_for_slots("snowflakes", Team::Enemy, &[3], without_quirk);
    assert!(!snow_off.contains(&56), "unexpected 56 in {snow_off:?}");
}

#[test]
fn flight_times_cover_the_hits_seen_in_recorded_fights() {
    use Team::{Enemy, Player};
    let (left, right) = ([0, 2, 4], [1, 3, 5]);
    // (item, team, column, earliest, latest and median recorded hit)
    let recorded = [
        // 53 hits from the front and 9 from the back.
        ("dread", Player, right, 39, 47, 39),
        ("dread", Player, left, 57, 63, 59),
        // Two hits from each column.
        ("molten_bow", Enemy, left, 16, 17, 16),
        ("molten_bow", Enemy, right, 19, 19, 19),
        // 9 hits from the middle row.
        ("war_bow", Enemy, left, 17, 18, 17),
        // 23 hits from the middle row, all after 23 ticks.
        ("bat_wing", Enemy, right, 23, 23, 23),
    ];
    for (slug, team, column, first, last, median) in recorded {
        let ticks = flight_ticks(slug, team, column);
        let (min, max) = (ticks[0], ticks[ticks.len() - 1]);
        let middle = ticks[ticks.len() / 2];
        println!("{slug} {column:?}: {min}..={max}, median {middle}");
        assert!(min <= first && max >= last, "{slug}: {min}..={max}");
        assert!(middle.abs_diff(median) <= 1, "{slug}: median {middle}");
    }
}

#[test]
fn curved_flight_times_are_within_one_tick_of_recorded_hits() {
    use Team::{Enemy, Player};
    let (left, right) = ([0, 2, 4], [1, 3, 5]);
    let recorded = [
        ("wicked_staff", Enemy, left, 19),
        ("wicked_staff", Enemy, right, 20),
        ("launcher", Player, left, 32),
        ("skybolt", Player, left, 33),
    ];
    for (slug, team, column, hit) in recorded {
        let ticks = flight_ticks(slug, team, column);
        println!(
            "{slug} {column:?}: {}..={}",
            ticks[0],
            ticks[ticks.len() - 1]
        );
        for flight in ticks {
            assert!(flight.abs_diff(hit) <= 1, "{slug} {column:?}: {flight}");
        }
    }
}

#[test]
fn a_regular_bow_hits_48_px_before_its_target_without_the_outline() {
    // 840 px at 44 px per tick: 18 moves leave exactly 48 px, and the hit is checked before
    // the next move. Only the target at the height of the slot is that close.
    let quirks = QuirkSet::default().without(GameQuirk::SpinChangesHitDistance);
    let ticks = flight_ticks_for_slots("regular_bow", Team::Player, &[2], quirks);
    assert_eq!(ticks[0], 18);
    // The arrow tip with its radius reaches only 40.8 px.
    assert_eq!(flight_ticks("regular_bow", Team::Player, [2, 2, 2])[0], 19);
}

#[test]
fn an_artillery_bolt_with_its_outline_uses_the_plain_radius() {
    let clk = clock(60, Speed::Double);
    let origin = Point { x: 300.0, y: 400.0 };
    let mut rng = Well512::seeded(1);
    let mut bolt =
        ActiveProjectile::spawn_artillery_slot(Team::Player, origin, origin, clk, &mut rng);
    assert_eq!(bolt.hit_distance, 43.0);
    bolt.set_outline(drawn_outline("", ProjectileKind::Artillery));
    assert_eq!(bolt.hit_distance, 30.0);
}

#[test]
fn a_projectile_makes_its_random_picks_before_it_is_aimed() {
    let clk = clock(60, Speed::Double);
    let origin = Point { x: 300.0, y: 400.0 };
    // Strength and bend of a curve, tint of a wave orb, face of a card.
    for (kind, picks) in [
        (ProjectileKind::Artillery, true),
        (ProjectileKind::ArcingArrow, true),
        (ProjectileKind::WaveOrb, true),
        (ProjectileKind::Card, true),
        (ProjectileKind::Arrow, false),
    ] {
        let mut rng = CountingRng::new(Well512::seeded(2));
        let mut before_aim = 0;
        ActiveProjectile::spawn_then_aim(
            kind,
            Team::Player,
            origin,
            |rng: &mut CountingRng<Well512>| {
                before_aim = rng.calls;
                origin
            },
            0.015,
            1.0,
            clk,
            &mut rng,
        );
        assert!(
            (before_aim > 0) == picks && before_aim == rng.calls,
            "{kind:?}: {before_aim} of {} words",
            rng.calls
        );
    }
}

#[test]
fn only_ranged_items_have_a_flight_profile() {
    let profile = flight_profile("war_bow").unwrap();
    assert_eq!(profile.kind, ProjectileKind::Arrow);
    assert_eq!((profile.speed, profile.hit_distance), (20.0, 48.0));
    assert_eq!(flight_profile("bone_club"), None);
}

#[test]
fn a_projectile_follows_a_changed_direction() {
    let clk = clock(60, Speed::Double);
    let mut rng = Well512::seeded(3);
    let origin = Point { x: 300.0, y: 400.0 };
    let target = Point {
        x: 1005.0,
        y: 200.0,
    };
    let kind = ProjectileKind::Arrow;
    let mut arrow =
        ActiveProjectile::spawn(kind, Team::Player, origin, target, 22.0, 1.0, clk, &mut rng);
    for direction in [arrow.direction_deg, arrow.direction_deg, 0.0, 271.5] {
        arrow.direction_deg = direction;
        let before = arrow.position;
        let delta = velocity_step(direction, arrow.speed);
        arrow.step(clk, FrameTiming::from_clock(clk), None, &mut rng);
        assert_eq!(arrow.position.x, before.x + delta.x);
        assert_eq!(arrow.position.y, before.y + delta.y);
    }
}

#[test]
fn rotated_outlines_of_launcher_and_home_brew_change_the_hit_tick() {
    let with_quirk = QuirkSet::default();
    let without_quirk = with_quirk.without(GameQuirk::SpinChangesHitDistance);
    let ticks = |slug, team, slot, quirks| {
        let mut ticks = flight_ticks_for_slots(slug, team, &[slot], quirks);
        ticks.dedup();
        ticks
    };
    for (slug, team, slot, outline, fixed) in [
        ("launcher", Team::Player, 0, vec![33], vec![33]),
        ("launcher", Team::Enemy, 1, vec![33, 34], vec![33]),
        ("home_brew", Team::Player, 0, vec![39, 40], vec![40]),
        ("home_brew", Team::Player, 1, vec![39], vec![39, 40]),
        ("home_brew", Team::Enemy, 1, vec![39, 40], vec![40]),
    ] {
        assert_eq!(
            ticks(slug, team, slot, with_quirk),
            outline,
            "{slug} {slot}"
        );
        assert_eq!(
            ticks(slug, team, slot, without_quirk),
            fixed,
            "{slug} {slot}"
        );
    }
    let radius = |slug| flight_profile(slug).unwrap().kind.outline_radius();
    assert_eq!((radius("launcher"), radius("home_brew")), (30.0, 10.0));
}
