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

#[test]
fn cast_and_destination_are_separate_draws() {
    let mut rng = crate::Well512::seeded(42);
    assert_eq!(inclusive(&mut rng, 180, 575), 572);
    assert_eq!(inclusive(&mut rng, 1, 100), 65);
    assert_eq!(inclusive(&mut rng, 575, 180), 405);
    assert_eq!(rng.snapshot().1, 10);
}
