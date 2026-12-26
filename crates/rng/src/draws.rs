use crate::Random;

/// Inclusive bounds. Even a single outcome consumes both words.
pub fn inclusive(rng: &mut impl Random, a: u32, b: u32) -> u32 {
    let low = u64::from(rng.next_u32());
    let high = u64::from(rng.next_u32() & 0x7fff_ffff);
    a.min(b) + (((high << 32) | low) % (u64::from(a.abs_diff(b)) + 1)) as u32
}

pub fn unit(rng: &mut impl Random) -> f64 {
    f64::from(rng.next_u32()) / 4294967296.0
}

/// Draws a signed 63-bit magnitude modulo `|bound|`, consuming exactly 2 `next_u32()` calls.
pub fn signed_below(rng: &mut impl Random, bound: i64) -> i64 {
    let lo = u64::from(rng.next_u32());
    let sign: i64 = if bound < 0 { -1 } else { 1 };
    let hi = u64::from(rng.next_u32());
    let val = ((hi << 32) | lo) & 0x7fff_ffff_ffff_ffff;
    let mag = bound.unsigned_abs();
    if mag == 0 {
        return 0;
    }
    ((val % mag) as i64).wrapping_mul(sign)
}

/// Inclusive integer draw between `0` and `n`, consuming 2 `next_u32()` calls.
pub fn int_up_to(rng: &mut impl Random, n: i64) -> i64 {
    let bound = if n < 0 {
        n.saturating_sub(1)
    } else {
        n.saturating_add(1)
    };
    signed_below(rng, bound)
}

/// Inclusive signed integer draw between `a` and `b`, consuming 2 `next_u32()` calls.
pub fn int_range(rng: &mut impl Random, a: i64, b: i64) -> i64 {
    let lo = a.min(b);
    let span = b.abs_diff(a).saturating_add(1) as i64;
    lo.wrapping_add(signed_below(rng, span))
}

/// Single-word draw in `0..n`, consuming 1 `next_u32()` call when `n > 0`.
pub fn single_word_below(rng: &mut impl Random, n: u32) -> u32 {
    if n == 0 { 0 } else { rng.next_u32() % n }
}

/// Selects an index in `0..len`, consuming 0 calls if `len == 0`, else 1 `next_u32()` call.
pub fn choose_index(rng: &mut impl Random, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let idx = single_word_below(rng, len as u32) as f32;
    Some((idx as usize).min(len - 1))
}

/// Selects a random element from `items`, consuming 0 calls on an empty slice, else 1 `next_u32()` call.
pub fn choose<'a, T>(rng: &mut impl Random, items: &'a [T]) -> Option<&'a T> {
    choose_index(rng, items.len()).map(|i| &items[i])
}

/// Shuffles `items` with `8 * len` random swaps, consuming `16 * len` `next_u32()` calls.
pub fn shuffle<T>(rng: &mut impl Random, items: &mut [T]) {
    let len = items.len() as u32;
    for _ in 0..8 * items.len() {
        let a = single_word_below(rng, len) as usize;
        let b = single_word_below(rng, len) as usize;
        items.swap(a, b);
    }
}

/// Floating-point draw in `[0, n)`, consuming 1 `next_u32()` call and skipping multiplication when `n == 1.0`.
pub fn random(rng: &mut impl Random, n: f64) -> f64 {
    let u = unit(rng);
    if n == 1.0 { u } else { u * n }
}

/// Floating-point draw between `a` and `b`, consuming 1 `next_u32()` call.
pub fn float_range(rng: &mut impl Random, a: f64, b: f64) -> f64 {
    let lo = a.min(b);
    lo + unit(rng) * (b - a).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Well512;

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

    #[test]
    fn cast_and_destination_are_separate_draws() {
        let mut rng = Well512::seeded(42);
        assert_eq!(inclusive(&mut rng, 180, 575), 572);
        assert_eq!(inclusive(&mut rng, 1, 100), 65);
        assert_eq!(inclusive(&mut rng, 575, 180), 405);
        assert_eq!(rng.snapshot().1, 10);
    }

    #[test]
    fn int_range_matches_inclusive_for_non_negative_and_handles_signed() {
        let mut a = Well512::seeded(42);
        let mut b = Well512::seeded(42);
        assert_eq!(
            int_range(&mut a, 180, 575),
            i64::from(inclusive(&mut b, 180, 575))
        );
        assert_eq!(
            int_range(&mut a, 1, 100),
            i64::from(inclusive(&mut b, 1, 100))
        );
        assert_eq!(
            int_range(&mut a, 575, 180),
            i64::from(inclusive(&mut b, 575, 180))
        );

        let mut rng = CountingRng::new(Well512::seeded(42));
        for _ in 0..256 {
            let before = rng.calls;
            let v = int_range(&mut rng, -5, 5);
            assert_eq!(rng.calls - before, 2);
            assert!((-5..=5).contains(&v));
        }

        // Swapped bounds produce the exact same value.
        let mut forward = Well512::seeded(99);
        let mut reversed = Well512::seeded(99);
        assert_eq!(
            int_range(&mut forward, -5, 5),
            int_range(&mut reversed, 5, -5)
        );

        // Equal bounds still consume 2 draws.
        let mut rng = CountingRng::new(Well512::seeded(7));
        assert_eq!(int_range(&mut rng, -3, -3), -3);
        assert_eq!(rng.calls, 2);
    }

    #[test]
    fn int_up_to_and_signed_below_consume_two_draws_and_respect_sign() {
        let mut rng = CountingRng::new(Well512::seeded(123));
        for _ in 0..64 {
            let before = rng.calls;
            let pos = int_up_to(&mut rng, 10);
            assert_eq!(rng.calls - before, 2);
            assert!((0..=10).contains(&pos));

            let before = rng.calls;
            let neg = int_up_to(&mut rng, -10);
            assert_eq!(rng.calls - before, 2);
            assert!((-10..=0).contains(&neg));
        }

        // bound == 0 still consumes 2 words and returns 0.
        let mut rng = CountingRng::new(Well512::seeded(1));
        assert_eq!(signed_below(&mut rng, 0), 0);
        assert_eq!(rng.calls, 2);
    }

    #[test]
    fn single_word_below_and_choose_draw_counts() {
        let mut rng = CountingRng::new(Well512::seeded(42));
        let empty: &[i32] = &[];
        assert_eq!(choose(&mut rng, empty), None);
        assert_eq!(choose_index(&mut rng, 0), None);
        assert_eq!(single_word_below(&mut rng, 0), 0);
        assert_eq!(rng.calls, 0);

        let items = ["a", "b", "c"];
        let mut raw = Well512::seeded(42);
        for _ in 0..32 {
            let before = rng.calls;
            let picked = choose(&mut rng, &items).copied().unwrap();
            assert_eq!(rng.calls - before, 1);
            let expected = items[(raw.next_u32() % 3) as usize];
            assert_eq!(picked, expected);
        }
    }

    #[test]
    fn shuffle_keeps_the_items_and_draws_sixteen_words_each() {
        let mut rng = CountingRng::new(Well512::seeded(42));
        let mut items: Vec<u32> = (0..11).collect();
        shuffle(&mut rng, &mut items);
        assert_eq!(rng.calls, 176);
        assert_ne!(items, (0..11).collect::<Vec<_>>());
        items.sort_unstable();
        assert_eq!(items, (0..11).collect::<Vec<_>>());

        shuffle(&mut rng, &mut [0u32; 0]);
        assert_eq!(rng.calls, 176);
    }

    #[test]
    fn random_and_random_range_consume_one_draw() {
        let mut rng = CountingRng::new(Well512::seeded(42));
        let mut ref_rng = Well512::seeded(42);

        let r1 = random(&mut rng, 1.0);
        assert_eq!(rng.calls, 1);
        assert_eq!(r1.to_bits(), unit(&mut ref_rng).to_bits());

        let r2 = random(&mut rng, 5.0);
        assert_eq!(rng.calls, 2);
        assert_eq!(r2.to_bits(), (unit(&mut ref_rng) * 5.0).to_bits());

        let r3 = float_range(&mut rng, 0.5, 1.0);
        assert_eq!(rng.calls, 3);
        assert_eq!(r3.to_bits(), (0.5 + unit(&mut ref_rng) * 0.5).to_bits());

        // Reversed bounds produce the exact same value.
        let mut fwd = Well512::seeded(77);
        let mut rev = Well512::seeded(77);
        assert_eq!(
            float_range(&mut fwd, 0.5, 1.0).to_bits(),
            float_range(&mut rev, 1.0, 0.5).to_bits()
        );
    }
}
