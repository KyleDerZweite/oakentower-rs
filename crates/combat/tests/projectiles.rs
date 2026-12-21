use oakentower_combat::{
    mechanics::{damage::*, projectile::*},
    status,
    timeline::tick::{Clock, Speed},
};
use oakentower_rng::{Random, Well512};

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
    assert_eq!(arrow.position, Point { x: 6., y: 8. });
    assert!(arrow.arrived(Bounds {
        min: arrow.position,
        max: arrow.position
    }));
    assert!(!arrow.arrived(Bounds {
        min: Point { x: 0., y: 0. },
        max: Point { x: 5., y: 7. }
    }));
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
