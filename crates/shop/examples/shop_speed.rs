//! Measures shops per second on one core: `cargo run --release -p oakentower-shop --example shop_speed`.

use oakentower_catalog::Catalog;
use oakentower_rng::{Jump, Random, Well512, draws};
use oakentower_shop::{
    OwnedItem, RerollCredits, RunPools, SearchGoal, Shop, ShopCatalog, ShopContext, ShopModifiers,
    ShopSearch, TypeReads,
};
use std::hint::black_box;
use std::time::Instant;

const PACKS: [&str; 8] = [
    "arcane", "dark", "dragon", "elven", "flame", "goblin", "holy", "moon",
];

/// Prints the average time of `work`, which does `count` steps per call.
fn measure(name: &str, unit: &str, count: u32, mut work: impl FnMut()) {
    work();
    let start = Instant::now();
    let mut calls = 0;
    while start.elapsed().as_millis() < 500 {
        work();
        calls += 1;
    }
    let nanos = start.elapsed().as_nanos() as f64 / f64::from(calls * count);
    println!("{name:<42} {nanos:>10.1} ns per {unit}");
}

fn main() {
    let raw = Catalog::load_default().expect("load catalog");
    let catalog = ShopCatalog::from_catalog(&raw).expect("shop catalog");
    let pools = RunPools::new(&catalog.pools, &PACKS, false).expect("run pools");
    let owned: Vec<_> = ["hook", "goblet", "moon_knife"]
        .map(|item| OwnedItem {
            item: item.into(),
            star: 0,
        })
        .into();
    let ctx = |level| ShopContext {
        catalog: &catalog,
        pools: &pools,
        level,
        day: 9,
        owned: &owned,
        modifiers: ShopModifiers::default(),
    };
    let mut rng = Well512::seeded(1);

    measure("random word", "word", 1000, || {
        for _ in 0..1000 {
            black_box(rng.next_u32());
        }
    });
    let all = Jump::new(16 * 117);
    measure("jump over 1872 words", "offer", 1, || {
        rng.jump(black_box(&all))
    });
    measure("building that jump", "jump", 1, || {
        black_box(Jump::new(16 * 117));
    });
    let mut places: Vec<u16> = (0..117).collect();
    measure("shuffle of 117 places", "offer", 1, || {
        draws::shuffle(&mut rng, black_box(&mut places));
    });
    for level in [1, 5] {
        let ctx = ctx(level);
        let mut reads = TypeReads::complete();
        let mut shop = Shop::open_day(&mut rng, &ctx, &mut reads, Vec::new()).expect("shop");
        for luck in [0, 100] {
            measure(
                &format!("reroll, level {level}, Luck {luck}"),
                "shop",
                1,
                || {
                    let credits = &mut RerollCredits::default();
                    shop.reroll(&mut rng, &ctx, &mut reads, credits, luck)
                        .expect("reroll");
                },
            );
        }
    }

    let streams: Vec<_> = (0..10)
        .map(|_| {
            Well512::restore(std::array::from_fn(|_| rng.next_u32()), 0).expect("valid cursor")
        })
        .collect();
    // More copies than 100 shops offer, so that every sample runs to the limit.
    for level in [1, 5] {
        for (pool, rarity) in pools
            .items
            .iter()
            .zip(["Common", "Rare", "Epic", "Legendary"])
        {
            let goal = SearchGoal {
                product: &pool[0],
                copies: u32::MAX,
                rerolls_per_day: 5,
                luck: 5,
                limit: 100,
            };
            let search = ShopSearch::new(ctx(level), goal).expect("search");
            measure(
                &format!("search, level {level}, {rarity}"),
                "shop",
                1000,
                || {
                    black_box(search.run(streams.clone()).expect("samples"));
                },
            );
        }
    }
}
