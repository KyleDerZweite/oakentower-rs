//! Critical hit mechanics.

use oakentower_rng::{Random, draws};

/// Default critical hit multiplier.
pub const BASE_CRIT_MULTIPLIER: f64 = 2.0;

/// Result of a single critical hit roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CritRoll {
    /// Raw critical hit roll.
    pub roll: i64,
    /// `true` when `roll <= effective_crit`.
    pub is_crit: bool,
}

/// Rolls for a critical hit against `effective_crit`.
pub fn crit_roll(rng: &mut impl Random, effective_crit: f64) -> CritRoll {
    let roll = draws::int_range(rng, 1, 100);
    CritRoll {
        roll,
        is_crit: (roll as f64) <= effective_crit,
    }
}

/// Critical multiplier granted by a single Sapphire at `star`.
pub const fn sapphire_star_multiplier(star: u8) -> f64 {
    match star {
        0 => 2.5,
        1 => 3.0,
        2 => 3.5,
        _ => 6.0,
    }
}

/// Effective critical multiplier across active Sapphires.
pub fn sapphire_crit_multiplier(stars: impl IntoIterator<Item = u8>) -> f64 {
    stars
        .into_iter()
        .map(sapphire_star_multiplier)
        .fold(BASE_CRIT_MULTIPLIER, f64::max)
}

/// Multiplier of a critical Start of Combat growth. Weaker Sapphires count for more here.
pub fn opening_growth_multiplier(stars: impl IntoIterator<Item = u8>) -> f64 {
    stars
        .into_iter()
        .map(|star| 3.0 + f64::from(star.min(3)))
        .fold(BASE_CRIT_MULTIPLIER, f64::max)
}

/// Rounds `value * multiplier` using round-to-nearest-even.
pub fn scale_crit_value(value: f64, multiplier: f64) -> f64 {
    (value * multiplier).round_ties_even()
}

/// Consumes critical hit visual-effect RNG draws.
pub fn crit_vfx_rng_burn(rng: &mut impl Random) -> [i64; 3] {
    [
        draws::int_range(rng, 1, 360),
        draws::int_range(rng, 1, 360),
        draws::int_range(rng, 1, 360),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_rng::Well512;

    struct CountingRng<R> {
        inner: R,
        calls: usize,
    }

    impl<R: Random> Random for CountingRng<R> {
        fn next_u32(&mut self) -> u32 {
            self.calls += 1;
            self.inner.next_u32()
        }
    }

    #[test]
    fn crit_roll_consumes_two_draws_and_respects_boundaries() {
        let mut rng = CountingRng {
            inner: Well512::seeded(42),
            calls: 0,
        };
        for _ in 0..32 {
            let before = rng.calls;
            let never = crit_roll(&mut rng, 0.0);
            assert_eq!(rng.calls - before, 2);
            assert!((1..=100).contains(&never.roll));
            assert!(!never.is_crit);

            let always = crit_roll(&mut rng, 100.0);
            assert!(always.is_crit);

            let uncapped = crit_roll(&mut rng, 250.0);
            assert!(uncapped.is_crit);
        }
    }

    #[test]
    fn sapphire_crit_multiplier_takes_max() {
        assert_eq!(sapphire_crit_multiplier([]), 2.0);
        assert_eq!(sapphire_crit_multiplier([0]), 2.5);
        assert_eq!(sapphire_crit_multiplier([1]), 3.0);
        assert_eq!(sapphire_crit_multiplier([2]), 3.5);
        assert_eq!(sapphire_crit_multiplier([3]), 6.0);
        assert_eq!(sapphire_crit_multiplier([0, 2, 1]), 3.5);
        assert_eq!(sapphire_crit_multiplier([1, 3, 2]), 6.0);
    }

    #[test]
    fn crit_vfx_rng_burn_consumes_six_words_in_range() {
        let mut rng = CountingRng {
            inner: Well512::seeded(7),
            calls: 0,
        };
        let angles = crit_vfx_rng_burn(&mut rng);
        assert_eq!(rng.calls, 6);
        for a in angles {
            assert!((1..=360).contains(&a));
        }
    }
}
