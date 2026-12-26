//! The plain way to roll items: shuffles copies of whole pools and weighs every item again.
//! The tests compare the faster code with it.

use crate::{ShopContext, ShopError, TypeReads, shop_odds};
use oakentower_catalog::RunPools;
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::{Random, draws};

/// Shuffled copies of the four pools, drawn in Common, Rare, Epic, Legendary order.
pub(crate) fn shuffled_pools(rng: &mut impl Random, pools: &RunPools) -> [Vec<ProductRef>; 4] {
    let mut shuffled = pools.items.clone();
    for pool in &mut shuffled {
        draws::shuffle(rng, pool);
    }
    shuffled
}

/// Rolls the product of an ordinary offer.
pub(crate) fn roll_product(
    rng: &mut impl Random,
    ctx: &ShopContext,
    reads: &mut TypeReads,
) -> Result<ProductRef, ShopError> {
    const PRESENTS: [&str; 14] = [
        "green_present",
        "green_present",
        "purple_present",
        "purple_present",
        "blue_present",
        "shiny_present",
        "shiny_present",
        "fragile_present",
        "fragile_present",
        "red_present",
        "leftover_package",
        "leftover_package",
        "leftover_package",
        "special_present",
    ];

    let pools = shuffled_pools(rng, ctx.pools);
    let odds = shop_odds(ctx.level);
    let mut roll = draws::int_range(rng, 1, 100);
    let mut rarity = 3;
    for (index, chance) in odds.into_iter().enumerate() {
        if roll <= i64::from(chance) {
            rarity = index;
            break;
        }
        roll -= i64::from(chance);
    }

    let pool = &pools[rarity];
    let index = if ctx.level < 2 {
        draws::int_up_to(rng, pool.len() as i64 - 1) as usize
    } else {
        weighted_index(rng, ctx, reads, pool, odds[rarity])?
    };
    let mut product = pool[index].clone();

    if ctx.modifiers.trick_or_treat && draws::int_range(rng, 1, 11) == 1 {
        product = ProductRef::new(ProductKind::Candy, "candy_blueberry_burst");
    }
    if ctx.modifiers.presents
        && draws::int_range(rng, 1, 14) == 1
        && let Some(present) = draws::choose(rng, &PRESENTS)
    {
        product = ProductRef::new(ProductKind::Present, *present);
    }
    Ok(product)
}

/// Picks an item of the pool, preferring packs the player already owns items of.
fn weighted_index(
    rng: &mut impl Random,
    ctx: &ShopContext,
    reads: &mut TypeReads,
    pool: &[ProductRef],
    rarity_chance: u8,
) -> Result<usize, ShopError> {
    let n = pool.len() as f64;
    // Owned packs matter less the more likely the rarity is.
    let damping = (1.0 - 0.5 * (f64::from(rarity_chance) / 100.0 - 0.4)).clamp(0.7, 1.0);
    let full_boost = (1.7 - 1.0) * damping;

    let mut weights = Vec::with_capacity(pool.len());
    for item in pool {
        reads.read(rng, &item.id);
        let mut owned = 0;
        for pack in ctx.catalog.thematic_packs(item)? {
            owned += ctx.owned_of_pack(pack)?;
        }
        let share = 1.0 / n * (1.0 + full_boost * (f64::from(owned.min(4)) / 4.0));
        let share = share.min(0.999);
        weights.push(share * (n - 1.0) / (1.0 - share).max(1e-6));
    }

    let roll = draws::random(rng, weights.iter().sum());
    let mut reached = 0.0;
    for (index, weight) in weights.iter().enumerate() {
        reached += weight;
        if roll < reached - 1e-5 {
            return Ok(index);
        }
    }
    Ok(pool.len() - 1)
}

/// The one item that fills a whole shop.
///
/// Mass Production weighs the rarity by the shop level, the Lucky Shop does not.
pub(crate) fn roll_one_item(
    rng: &mut impl Random,
    ctx: &ShopContext,
    by_level: bool,
) -> Result<ProductRef, ShopError> {
    let mut pools = shuffled_pools(rng, ctx.pools);
    let mut rarity = draws::int_range(rng, 1, 4) as usize - 1;
    if by_level {
        let roll = draws::random(rng, 100.0);
        let mut reached = 0.0;
        rarity = 3;
        for (index, chance) in shop_odds(ctx.level).into_iter().enumerate() {
            reached += f64::from(chance);
            if roll < reached - 1e-5 {
                rarity = index;
                break;
            }
        }
    }
    pools[rarity]
        .pop()
        .ok_or(ShopError::EmptyPool("the rolled rarity"))
}

mod tests {
    use super::*;
    use crate::offer::{self, ItemRolls};
    use crate::{OwnedItem, ShopCatalog, ShopModifiers};
    use oakentower_catalog::Catalog;
    use oakentower_rng::{Seeded, Well512};

    #[test]
    fn faster_rolls_equal_the_plain_ones_in_random_setups() {
        let raw = Catalog::load_default().expect("load catalog");
        let catalog = ShopCatalog::from_catalog(&raw).expect("shop catalog");
        let items: Vec<_> = catalog
            .products
            .iter()
            .filter(|def| def.product.kind == ProductKind::Item)
            .map(|def| def.product.id.as_str())
            .collect();

        let mut setup = Seeded(1);
        let mut below = |n| draws::single_word_below(&mut setup, n);
        for case in 0..150 {
            let packs: Vec<_> = catalog.pools.packs.iter().map(|p| &p.pack).collect();
            let packs: Vec<_> = packs.into_iter().filter(|_| below(2) == 0).collect();
            let mut pools =
                RunPools::new(&catalog.pools, &packs, below(4) == 0).expect("run pools");
            pools.add_copies("hook", "Common", below(3) as u8);
            let owned: Vec<_> = (0..below(20))
                .map(|_| OwnedItem {
                    item: items[below(items.len() as u32) as usize].to_owned(),
                    star: below(3) as u8,
                })
                .collect();
            let ctx = ShopContext {
                catalog: &catalog,
                pools: &pools,
                level: below(9) as i32,
                day: 1 + below(15),
                owned: &owned,
                modifiers: ShopModifiers {
                    trick_or_treat: below(3) == 0,
                    presents: below(3) == 0,
                    ..Default::default()
                },
            };
            let mut reads = if below(2) == 0 {
                TypeReads::new_session()
            } else {
                TypeReads::complete()
            };
            let mut plain_reads = reads.clone();
            let mut rng = Well512::seed_masked(below(u32::MAX));
            let mut plain_rng = rng.clone();

            let mut rolls = ItemRolls::default();
            for _ in 0..8 {
                assert_eq!(
                    rolls.roll_product(&mut rng, &ctx, &mut reads),
                    roll_product(&mut plain_rng, &ctx, &mut plain_reads),
                    "case {case}"
                );
                assert_eq!((&rng, &reads), (&plain_rng, &plain_reads), "case {case}");
            }
            for by_level in [false, true] {
                assert_eq!(
                    offer::roll_one_item(&mut rng, &ctx, by_level),
                    roll_one_item(&mut plain_rng, &ctx, by_level)
                );
                assert_eq!(rng, plain_rng);
            }

            let mut list = pools.items[below(4) as usize].clone();
            let last = offer::shuffled_last(&mut rng, &list).cloned();
            draws::shuffle(&mut plain_rng, &mut list);
            assert_eq!((last.as_ref(), &rng), (list.last(), &plain_rng));
        }
    }
}
