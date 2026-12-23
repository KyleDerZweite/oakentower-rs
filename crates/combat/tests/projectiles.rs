use oakentower_combat::{
    mechanics::{damage::*, projectile::*},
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
        slot_position(ProjectileTeam::Player, 0),
        Some(Point { x: 165.0, y: 237.0 })
    );
    assert_eq!(
        slot_position(ProjectileTeam::Player, 1),
        Some(Point { x: 305.0, y: 237.0 })
    );
    assert_eq!(
        slot_position(ProjectileTeam::Player, 4),
        Some(Point { x: 165.0, y: 517.0 })
    );
    assert_eq!(
        slot_position(ProjectileTeam::Enemy, 0),
        Some(Point {
            x: 1060.0,
            y: 237.0
        })
    );
    assert_eq!(
        slot_position(ProjectileTeam::Enemy, 5),
        Some(Point {
            x: 1200.0,
            y: 517.0
        })
    );
    assert_eq!(slot_position(ProjectileTeam::Player, 6), None);

    // Regular Bow (arrow, scale 1.2, base speed 22.0)
    // horizontal flight to `target_x = 1005.0`.
    let travel_frames = |slot_idx: u16, clk: Clock| -> u32 {
        let mut rng = Well512::seeded(7);
        let origin = slot_position(ProjectileTeam::Player, slot_idx).unwrap();
        let target = Point {
            x: ProjectileTeam::Player.linear_target_x(),
            y: origin.y,
        };
        let mut proj = ActiveProjectile::spawn(
            ProjectileKind::Arrow,
            ProjectileTeam::Player,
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
        ArrowKind::ArrowNew,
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
    let transformed = synthetic_bbox.world_bounds(arrow.position, 1.0, 1.0, arrow.direction_deg());
    assert!(arrow.arrived(transformed));
    assert!(!arrow.arrived(Bounds {
        min: Point { x: 0., y: 0. },
        max: Point { x: 5., y: 7. }
    }));
}

#[test]
fn all_38_projectile_kinds_have_specs_and_slug_roundtrip() {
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
fn curves_keep_class_specific_step_and_destroy_order() {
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
    let (n, step) = run(CurveKind::ArrowLauncher);
    assert_eq!(n, 34);
    assert_eq!(step.position, end);
    assert_eq!(step.completion, Completion::RequestAfterWrite);
    let (n, step) = run(CurveKind::HomeBrew);
    assert_eq!(n, 42);
    assert!(step.position.x > end.x);
    assert_eq!(step.completion, Completion::RequestBeforeWrite);
    assert_eq!(run(CurveKind::Molotov).0, 84);

    // Verify all 10 curve classes' completion ordering.
    for after in [
        CurveKind::ArrowLauncher,
        CurveKind::Skybolt,
        CurveKind::Artillery,
        CurveKind::Razorleaf,
        CurveKind::WickedStaff,
    ] {
        assert_eq!(after.completion_order(), Completion::RequestAfterWrite);
    }
    for before in [
        CurveKind::Bomb,
        CurveKind::ArsonBomb,
        CurveKind::BioBomb,
        CurveKind::HomeBrew,
        CurveKind::Molotov,
    ] {
        assert_eq!(before.completion_order(), Completion::RequestBeforeWrite);
    }
}

#[test]
fn curve_molotov_frame0_quirk_and_before_write_destroy_position() {
    let clk = clock(60, Speed::Normal);
    let timing = FrameTiming::from_clock(clk);
    let mut rng = Well512::seeded(11);
    let origin = Point { x: 165.0, y: 377.0 };
    let target = Point {
        x: 1005.0,
        y: 377.0,
    };

    // Initial launch tick runs at `0.012 * 2 = 0.024`, then the arming timer resets to `0.012`.
    let mut molotov =
        ActiveProjectile::spawn_molotov(ProjectileTeam::Player, origin, target, clk, &mut rng);
    // Molotov does NOT overwrite `target.x` to 1025.
    assert_eq!(molotov.target.x, 1005.0);
    assert!((molotov.speed - 0.024).abs() < 1e-12);

    // Shrink sprite scale to 0 so we test pure Bezier `t >= 1.0` arrival without early bbox hit.
    molotov.image_xscale = 0.0;
    molotov.image_yscale = 0.0;

    // Frame 0: steps at `0.024`.
    assert_eq!(
        molotov.step(clk, timing, None, &mut rng),
        StepResult::Flying
    );
    // Frame 1: arming timer fires before the step and resets speed to unscaled `0.012`.
    assert!(molotov.advance_arming_timer(clk));
    assert!((molotov.speed - 0.012).abs() < 1e-12);

    // Pure `t >= 1.0` completion without `collision_circle` is 1 + 82 = 83 steps
    // (0.024 + 82 * 0.012 = 1.008 >= 1.0). Test with a Curve directly to verify 83 vs 84.
    let mut curve = Curve::new(CurveKind::Molotov, origin, target, 0.75, clk).unwrap();
    curve.set_speed(0.012 * clk.room_scale());
    let mut steps = 0;
    let mut prev_pos = origin;
    let mut final_step = None;
    for tick in 0..100 {
        if tick == 1 {
            curve.apply_arming_timer(origin, ProjectileTeam::Player, clk);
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
    assert_eq!(final_s.completion, Completion::RequestBeforeWrite);
    // BeforeWrite reports the previous frame's position while final write overshoots.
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
        ProjectileTeam::Player,
        Point { x: 165.0, y: 377.0 },
        Point {
            x: 1005.0,
            y: 377.0,
        },
        clk60,
        &mut rng,
    );
    // 1 for `strength` + 1 for `curve_dir`.
    assert_eq!(rng.calls - before, 2);

    let before = rng.calls;
    let _bomb = ActiveProjectile::spawn(
        ProjectileKind::Bomb,
        ProjectileTeam::Player,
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
    // Fixed `curve_dir = -1`: 1 for `strength`.
    assert_eq!(rng.calls - before, 1);

    // `ArrowLauncher` checks collision circle around `(target_x, target_y, 30)` before advancing `t`.
    let mut launcher = ActiveProjectile::spawn(
        ProjectileKind::ArrowLauncher,
        ProjectileTeam::Player,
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
            destroy_position,
            impact_sprite,
            ..
        } => {
            // Did not advance `t` before destroying.
            assert_eq!(
                destroy_position,
                Point {
                    x: 1010.0,
                    y: 377.0
                }
            );
            assert!(impact_sprite.is_some());
        }
        other => panic!("expected collision impact, got {other:?}"),
    }

    // `Razorleaf` double-scaling quirk:
    // At 60 FPS (`s=2`): starts at `0.015 * 4 = 0.06`, decelerates by `0.002`/step down to `0.04`.
    let mut rl60 = ActiveProjectile::spawn_razorleaf(
        ProjectileTeam::Player,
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
    // Arming timer preserves speed for Razorleaf.
    assert!(rl60.advance_arming_timer(clk60));
    assert!((rl60.speed - 0.058).abs() < 1e-12);
    for _ in 0..12 {
        let _ = rl60.step(clk60, timing60, None, &mut rng);
    }
    assert!((rl60.speed - 0.04).abs() < 1e-12);

    // At 120 FPS (`s=1`): starts at `0.015 < speed_end (0.02)`, so no deceleration occurs.
    let timing120 = FrameTiming::from_clock(clk120);
    let mut rl120 = ActiveProjectile::spawn_razorleaf(
        ProjectileTeam::Player,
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
fn linear_arrow_new_impact_rng_and_bomb_cannon_decel() {
    let clk = clock(60, Speed::Normal);
    let timing = FrameTiming::from_clock(clk);
    let mut rng = CountingRng::new(Well512::seeded(42));

    // `ArrowNew` has R=40 and computes an impact effect X offset.
    let target = Point {
        x: 1005.0,
        y: 377.0,
    };
    let mut arrow_new = ActiveProjectile::spawn(
        ProjectileKind::ArrowNew,
        ProjectileTeam::Player,
        Point { x: 966.0, y: 377.0 }, // 39 px away -> within R=40
        target,
        20.0,
        1.0,
        clk,
        &mut rng,
    );
    let before = rng.calls;
    let res = arrow_new.step(clk, timing, None, &mut rng);
    assert_eq!(rng.calls - before, 2);
    match res {
        StepResult::Impact {
            impact_sprite,
            arrow_new_effect_x,
            ..
        } => {
            assert_eq!(impact_sprite, None);
            let fx_x = arrow_new_effect_x.expect("ArrowNew computes effect X");
            assert!((target.x - 52.0..=target.x - 42.0).contains(&fx_x));
        }
        other => panic!("expected ArrowNew impact, got {other:?}"),
    }

    // `BombCannon` decelerates by `0.1 * room_scale` down to `10.0` and spins `12 * room_scale`.
    let mut canon = ActiveProjectile::spawn(
        ProjectileKind::BombCannon,
        ProjectileTeam::Player,
        Point { x: 165.0, y: 377.0 },
        target,
        5.2, // scaled speed at 60 FPS = 10.4
        1.0,
        clk,
        &mut rng,
    );
    assert!((canon.speed - 10.4).abs() < 1e-12);
    let initial_angle = canon.image_angle;
    assert_eq!(canon.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((canon.speed - 10.2).abs() < 1e-12);
    assert!((canon.image_angle - (initial_angle + 24.0)).abs() < 1e-12);
    assert_eq!(canon.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((canon.speed - 10.0).abs() < 1e-12);
    // At 10.0, `speed >= 10.0` triggers one last decrement to 9.8, then stops decelerating.
    assert_eq!(canon.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((canon.speed - 9.8).abs() < 1e-12);
    assert_eq!(canon.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert!((canon.speed - 9.8).abs() < 1e-12);
}

#[test]
fn wave_node_and_wasp_harmonic_motion_and_rng() {
    let clk = clock(60, Speed::Normal);
    let timing = FrameTiming::from_clock(clk);
    let mut rng = CountingRng::new(Well512::seeded(99));
    let origin = Point { x: 165.0, y: 377.0 };
    let target = Point {
        x: 1005.0,
        y: 377.0,
    };

    // `Node`: 3 HSV draws on create (3 * 2 = 6 `next_u32()` calls), `image_angle = 0`, R=70.
    let before = rng.calls;
    let mut node = ActiveProjectile::spawn(
        ProjectileKind::Node,
        ProjectileTeam::Player,
        origin,
        target,
        12.0,
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(rng.calls - before, 6);
    assert_eq!(node.image_angle, 0.0);

    // Frame 0: `oscillating` is false, flies straight along `base_direction = 0`.
    assert_eq!(node.step(clk, timing, None, &mut rng), StepResult::Flying);
    assert_eq!(node.direction_deg, 0.0);

    // Frame 1: frame-1 arming step sets `oscillating = true`, then the step advances `elapsed += 2.0`.
    assert!(node.advance_arming_timer(clk));
    assert_eq!(node.step(clk, timing, None, &mut rng), StepResult::Flying);
    let expected_dir = 30.0 * (2.0_f64 * 0.07).sin();
    assert!((node.direction_deg - expected_dir).abs() < 1e-12);
    assert_eq!(node.image_angle, 0.0);

    // `Wasp`: 0 create draws, amp=10, freq=0.25, `image_angle = direction`, R=50.
    let before = rng.calls;
    let mut wasp = ActiveProjectile::spawn(
        ProjectileKind::Wasp,
        ProjectileTeam::Player,
        origin,
        target,
        12.0,
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(rng.calls - before, 0);
    assert!(wasp.advance_arming_timer(clk));
    assert_eq!(wasp.step(clk, timing, None, &mut rng), StepResult::Flying);
    let expected_wasp_dir = 10.0 * (2.0_f64 * 0.25).sin();
    assert!((wasp.direction_deg - expected_wasp_dir).abs() < 1e-12);
    assert!((wasp.image_angle - expected_wasp_dir).abs() < 1e-12);
}

#[test]
fn lerp_family_blob_homing_butterfly_and_skull_flip() {
    let clk60 = clock(60, Speed::Normal);
    let clk120 = clock(120, Speed::Normal);
    let timing60 = FrameTiming::from_clock(clk60);
    let timing120 = FrameTiming::from_clock(clk120);
    let mut rng = Well512::seeded(55);

    // `Blob` homing: `room_speed < 70 ? 0.04 : 0.055`, destroys with `RemovedWithoutImpact` if parent missing.
    let mut blob60 = ActiveProjectile::spawn(
        ProjectileKind::Blob,
        ProjectileTeam::Player,
        Point { x: 500.0, y: 377.0 },
        Point { x: 165.0, y: 377.0 },
        10.0, // scaled = 20.0
        1.0,
        clk60,
        &mut rng,
    );
    let parent = Point { x: 165.0, y: 377.0 };
    assert_eq!(
        blob60.step(clk60, timing60, Some(parent), &mut rng),
        StepResult::Flying
    );
    // lerp(20.0, 3.0, 0.04) = 19.32
    assert!((blob60.speed - 19.32).abs() < 1e-12);
    assert_eq!(
        blob60.step(clk60, timing60, None, &mut rng),
        StepResult::RemovedWithoutImpact
    );

    let mut blob120 = ActiveProjectile::spawn(
        ProjectileKind::Blob,
        ProjectileTeam::Player,
        Point { x: 500.0, y: 377.0 },
        parent,
        20.0, // scaled = 20.0 at 120 FPS
        1.0,
        clk120,
        &mut rng,
    );
    assert_eq!(
        blob120.step(clk120, timing120, Some(parent), &mut rng),
        StepResult::Flying
    );
    // lerp(20.0, 3.0, 0.055) = 19.065
    assert!((blob120.speed - 19.065).abs() < 1e-12);

    // When Blob reaches parent, `triggers_destroy_damage` is false.
    let mut blob_hit = ActiveProjectile::spawn(
        ProjectileKind::Blob,
        ProjectileTeam::Player,
        Point { x: 170.0, y: 377.0 },
        parent,
        10.0,
        1.0,
        clk60,
        &mut rng,
    );
    match blob_hit.step(clk60, timing60, Some(parent), &mut rng) {
        StepResult::Impact {
            triggers_destroy_damage,
            ..
        } => assert!(!triggers_destroy_damage),
        other => panic!("expected Blob return impact, got {other:?}"),
    }

    // `Butterfly` lerps toward 2.0 by `0.1 * s`, and animation end resets speed to 10.0.
    let mut butterfly = ActiveProjectile::spawn(
        ProjectileKind::Butterfly,
        ProjectileTeam::Player,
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
        butterfly.step(clk60, timing60, None, &mut rng),
        StepResult::Flying
    );
    // lerp(20.0, 2.0, 0.2) = 16.4
    assert!((butterfly.speed - 16.4).abs() < 1e-12);
    butterfly.trigger_animation_end();
    assert_eq!(butterfly.speed, 10.0);

    // `Skull` flying leftward (`direction = 180°`) flips `image_yscale` negative.
    let mut skull = ActiveProjectile::spawn(
        ProjectileKind::Skull,
        ProjectileTeam::Enemy,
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
        skull.step(clk60, timing60, None, &mut rng),
        StepResult::Flying
    );
    assert_eq!(skull.image_yscale, -1.0);
}

#[test]
fn drag_and_accel_family_uses_explicit_frame_timing() {
    let clk = clock(60, Speed::Normal);
    let timing_60 = FrameTiming {
        fps: 60.0,
        delta_time_us: 1_000_000.0 / 60.0,
    };
    let timing_120 = FrameTiming {
        fps: 120.0,
        delta_time_us: 1_000_000.0 / 120.0,
    };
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
        ProjectileTeam::Player,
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
    assert!((card.image_angle - 20.0).abs() < 1e-12);

    // At 120 FPS timing, drag and spin per frame are halved.
    let mut card_fast = ActiveProjectile::spawn(
        ProjectileKind::Card,
        ProjectileTeam::Player,
        origin,
        target,
        10.0,
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(
        card_fast.step(clk, timing_120, None, &mut rng),
        StepResult::Flying
    );
    assert!((card_fast.speed - 19.6).abs() < 1e-12);
    assert!((card_fast.image_angle - 10.0).abs() < 1e-12);

    // `DarkHand` accelerates by `1 + 0.02 * (120 / fps)` up to cap 25.0 with no spin.
    let mut hand = ActiveProjectile::spawn(
        ProjectileKind::DarkHand,
        ProjectileTeam::Player,
        origin,
        target,
        12.0, // scaled = 24.0
        1.0,
        clk,
        &mut rng,
    );
    assert_eq!(
        hand.step(clk, timing_60, None, &mut rng),
        StepResult::Flying
    );
    // 24.0 * 1.04 = 24.96 (< 25.0), no spin.
    assert!((hand.speed - 24.96).abs() < 1e-12);
    assert_eq!(hand.image_angle, 0.0);
    // Next step crosses 25.0 (`24.96 * 1.04 = 25.9584`), then stops accelerating.
    assert_eq!(
        hand.step(clk, timing_60, None, &mut rng),
        StepResult::Flying
    );
    let capped_speed = hand.speed;
    assert!(capped_speed >= 25.0);
    assert_eq!(
        hand.step(clk, timing_60, None, &mut rng),
        StepResult::Flying
    );
    assert_eq!(hand.speed, capped_speed);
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
    // Start at destination assignment. No other objects consume draws in this test.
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
            assert_eq!(arrow_impact_sprite(&mut rng), 2);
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
