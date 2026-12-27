//! Track whether a different random stream could change combat, without skipping any draws.
use oakentower_rng::{Random, Well512};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    CriticalHit,
    Projectile,
    Target,
    Effect,
    Unclassified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub tick: u32,
    pub cause: Cause,
}

#[derive(Debug, Clone)]
pub struct CombatRandom {
    stream: Well512,
    pub(crate) tick: u32,
    pub(crate) first: Option<Decision>,
}

impl From<Well512> for CombatRandom {
    fn from(stream: Well512) -> Self {
        Self {
            stream,
            tick: 0,
            first: None,
        }
    }
}

impl Random for CombatRandom {
    fn next_u32(&mut self) -> u32 {
        self.decision(Cause::Unclassified).next_u32()
    }
}

impl CombatRandom {
    pub fn into_stream(self) -> Well512 {
        self.stream
    }
    pub fn snapshot(&self) -> ([u32; 16], usize) {
        self.stream.snapshot()
    }
    pub fn cursor(&self) -> usize {
        self.stream.cursor()
    }

    pub(crate) fn decision(&mut self, cause: Cause) -> &mut Well512 {
        self.first.get_or_insert(Decision {
            tick: self.tick,
            cause,
        });
        &mut self.stream
    }

    pub(crate) fn cosmetic(&mut self) -> &mut Well512 {
        &mut self.stream
    }

    pub(crate) fn pick(&mut self, count: usize) -> &mut Well512 {
        if count > 1 {
            self.decision(Cause::Target)
        } else {
            &mut self.stream
        }
    }

    pub(crate) fn opening_crit(&mut self, chance: f64) -> f64 {
        if chance > 0.0 && chance < 100.0 {
            self.decision(Cause::CriticalHit);
        }
        oakentower_rng::draws::float_range(&mut self.stream, 0.0, 100.0)
    }

    /// The melee and projectile roll is an integer from 1 through 100.
    pub(crate) fn crit(&mut self, chance: f64) -> &mut Well512 {
        if (1.0..100.0).contains(&chance) {
            self.decision(Cause::CriticalHit)
        } else {
            &mut self.stream
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mechanics::critical::crit_roll;
    #[test]
    fn only_forced_rolls_and_cosmetics_are_safe() {
        for chance in [0., 0.5, 1., 99., 100.] {
            let mut plain = Well512::seeded(10);
            let mut rng = CombatRandom::from(plain.clone());
            assert_eq!(
                crit_roll(rng.crit(chance), chance),
                crit_roll(&mut plain, chance)
            );
            assert_eq!(rng.snapshot(), plain.snapshot());
            assert_eq!(rng.first.is_some(), chance == 1. || chance == 99.);
        }
        let mut rng = CombatRandom::from(Well512::seeded(1));
        rng.cosmetic().next_u32();
        rng.pick(1).next_u32();
        assert_eq!(rng.first, None);
        rng.tick = 7;
        rng.pick(2).next_u32();
        rng.next_u32();
        assert_eq!(
            rng.first,
            Some(Decision {
                tick: 7,
                cause: Cause::Target
            })
        );
        let mut raw = CombatRandom::from(Well512::seeded(3));
        raw.next_u32();
        assert_eq!(raw.first.unwrap().cause, Cause::Unclassified);
    }
}
