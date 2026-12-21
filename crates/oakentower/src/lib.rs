//! Public Rust API shared by the CLI and future WebAssembly bindings.
pub use oakentower_catalog as catalog;
pub use oakentower_combat as combat;
pub use oakentower_rng as rng;
pub use oakentower_shop as shop;
pub use shop::{scheduled_luck_gain, shop_odds};

/// A ten-second synthetic scenario for replay checks.
pub fn benchmark(seed: u64) -> combat::Report {
    let attack = combat::Attack {
        damage: 10,
        cooldown_ms: 500.try_into().unwrap(),
        crit_percent: 25,
    };
    combat::simulate(attack, 10_000.try_into().unwrap(), &mut rng::Seeded(seed)).unwrap()
}

#[test]
fn repeatable_benchmark() {
    assert_eq!(benchmark(42), benchmark(42));
    assert_eq!(benchmark(42).damage, 270);
    assert_eq!(benchmark(0).damage, 250);
}
