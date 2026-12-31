//! Combat mechanics, `v0.6.5.6` frame engine, `.otfr` replay adapter, and the
//! independent synthetic benchmark.

pub mod accounting;
pub mod accuracy;
pub mod config;
pub mod effects;
pub mod fixture;
pub mod mechanics;
pub mod quirks;
pub mod replay;
pub mod resolver;
pub mod result;
pub mod seeds;
pub mod setup;
pub mod state;
pub mod status;
pub mod timeline;
pub mod trace;
pub mod visuals;

pub use accounting::{
    CombatSummary, FightReward, ItemRewardPool, ItemTotals, ItemTransform, PermanentGain,
    PermanentStats, PotionRewardPool, SideSummary, SourceDamage,
};
pub use accuracy::{Accuracy, HpAccuracy};
pub use config::{DEFAULT_MAX_TICKS, SimConfig};
pub use fixture::{observation_to_fight_record, verify_observation, verify_observation_file};
pub use quirks::{GameQuirk, QuirkInfo, QuirkSet};
pub use replay::{CombatReplaySimulator, verify_otfr_file, verify_otfr_file_with_catalog};
pub use resolver::CombatEngine;
pub use result::CombatResult;
pub use seeds::{Estimate, SeedSummary, simulate_seeds};
pub use setup::SetupError;
pub use state::{CombatItem, CombatProjectile, CombatState, TowerCombatState};
pub use visuals::particle_carry;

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
    simulate_with_hits(attack, duration_ms, rng, |_| {})
}

#[derive(Debug, PartialEq, Eq)]
pub struct Hit {
    pub time_ms: u32,
    pub draw: u32,
    pub crit: bool,
    pub damage: u64,
}

/// Report hits in execution order without buffering or drawing extra randomness.
pub fn simulate_with_hits(
    attack: Attack,
    duration_ms: NonZeroU32,
    rng: &mut impl Random,
    mut observe: impl FnMut(Hit),
) -> Result<Report, &'static str> {
    if attack.crit_percent > 100 {
        return Err("crit_percent exceeds 100");
    }
    let hits = duration_ms.get() / attack.cooldown_ms;
    let threshold = (u64::from(attack.crit_percent) << 32) / 100;
    let mut damage = 0u128;
    for index in 1..=hits {
        let draw = rng.next_u32();
        let crit = u64::from(draw) < threshold;
        let amount = u64::from(attack.damage) * if crit { 2 } else { 1 };
        damage += u128::from(amount);
        observe(Hit {
            time_ms: index * attack.cooldown_ms.get(),
            draw,
            crit,
            damage: amount,
        });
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
