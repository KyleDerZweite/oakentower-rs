//! Synthetic benchmark with one periodic attacker.
use oakentower_rng::Random;
use std::num::NonZeroU32;

#[derive(Debug, Clone, Copy)]
pub struct Attack {
    pub damage: u32,
    pub cooldown_ms: NonZeroU32,
    pub crit_percent: u8,
}

#[derive(Debug, PartialEq)]
pub struct Report {
    pub hits: u32,
    pub damage: u128,
    pub dps: f64,
}

/// First hit after one cooldown. Include hits exactly at the deadline.
/// Critical hits deal double damage.
pub fn simulate(
    attack: Attack,
    duration_ms: NonZeroU32,
    rng: &mut impl Random,
) -> Result<Report, &'static str> {
    if attack.crit_percent > 100 {
        return Err("crit_percent exceeds 100");
    }
    let hits = duration_ms.get() / attack.cooldown_ms;
    let threshold = (u64::from(attack.crit_percent) << 32) / 100;
    let mut damage = 0u128;
    for _ in 0..hits {
        let crit = u64::from(rng.next_u32()) < threshold;
        damage += u128::from(attack.damage) * if crit { 2 } else { 1 };
    }
    Ok(Report {
        hits,
        damage,
        dps: damage as f64 * 1000.0 / f64::from(duration_ms.get()),
    })
}

#[test]
fn deadline_and_crit_boundaries() {
    let mut rng = oakentower_rng::Seeded(0);
    let mut a = Attack {
        damage: 12,
        cooldown_ms: NonZeroU32::new(500).unwrap(),
        crit_percent: 0,
    };
    let ms = |n| NonZeroU32::new(n).unwrap();
    assert_eq!(simulate(a, ms(499), &mut rng).unwrap().hits, 0);
    assert_eq!(
        simulate(a, ms(1000), &mut rng).unwrap(),
        Report {
            hits: 2,
            damage: 24,
            dps: 24.0
        }
    );
    a.crit_percent = 100;
    assert_eq!(simulate(a, ms(1000), &mut rng).unwrap().damage, 48);
    a.crit_percent = 101;
    assert!(simulate(a, ms(1000), &mut rng).is_err());
}
