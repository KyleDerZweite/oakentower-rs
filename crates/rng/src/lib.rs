//! Explicit random streams for deterministic simulation.

pub mod draws;
mod jump;
mod well512;
pub use jump::Jump;
pub use well512::Well512;

pub trait Random {
    fn next_u32(&mut self) -> u32;
}

/// SplitMix64 for repeatable scenarios, independent of the game client.
#[derive(Clone, Debug)]
pub struct Seeded(pub u64);

impl Random for Seeded {
    fn next_u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 32) as u32
    }
}

#[test]
fn seed_zero_reference_stream() {
    let mut rng = Seeded(0);
    assert_eq!(rng.next_u32(), 0xe220a839);
    assert_eq!(rng.next_u32(), 0x6e789e6a);
}
