//! How many shops it takes to find an item, for many independent samples.

use crate::offer::{ItemRolls, replacement, roll_rarity, salesman_sale};
use crate::{Offer, RerollCredits, Shop, ShopContext, ShopError, TypeReads};
use oakentower_model::ProductRef;
use oakentower_rng::{Jump, Random, Well512};

/// What to look for and how the player rerolls.
#[derive(Debug, Clone, Copy)]
pub struct SearchGoal<'a> {
    pub product: &'a ProductRef,
    /// Offered copies to find.
    pub copies: u32,
    /// Rerolls after the free shop of each day.
    pub rerolls_per_day: u32,
    /// Chance of a Lucky Shop per reroll in percent. The first shop of a day is never lucky.
    pub luck: u32,
    /// Shops after which a sample gives up.
    pub limit: u32,
}

/// Counts the shops until enough copies of a product were offered.
///
/// The offers are the same as from [`Shop::open_day`] and [`Shop::reroll`] with the
/// same random state. The search only skips the random words of pools that cannot
/// contain the product. The [`ShopContext`] stays the same for the whole search: the
/// day does not advance, and found copies do not count as owned.
pub struct ShopSearch<'a> {
    ctx: ShopContext<'a>,
    goal: SearchGoal<'a>,
    /// Jump over the shuffles of all pools.
    pools: Jump,
    /// Jump to the shuffle of a pool that contains the product.
    starts: [Option<Jump>; 4],
}

impl<'a> ShopSearch<'a> {
    /// Prepares the jumps, which takes some milliseconds. Reuse the search for all blocks.
    pub fn new(ctx: ShopContext<'a>, goal: SearchGoal<'a>) -> Result<Self, ShopError> {
        ctx.catalog.product(goal.product)?;
        let mut words = 0;
        let starts = ctx.pools.items.each_ref().map(|pool| {
            let start = pool.contains(goal.product).then(|| Jump::new(words));
            words += 16 * pool.len();
            start
        });
        Ok(Self {
            ctx,
            goal,
            pools: Jump::new(words),
            starts,
        })
    }

    /// Shops each sample needed, `None` if the limit came first.
    ///
    /// Every stream is the random state of one independent sample, so any split into
    /// blocks gives the same results.
    pub fn run(
        &self,
        streams: impl IntoIterator<Item = Well512>,
    ) -> Result<Vec<Option<u32>>, ShopError> {
        let mut rolls = ItemRolls::default();
        streams
            .into_iter()
            .map(|mut rng| self.sample(&mut rng, &mut rolls))
            .collect()
    }

    fn sample(&self, rng: &mut Well512, rolls: &mut ItemRolls) -> Result<Option<u32>, ShopError> {
        let mut shop = Shop::empty(&self.ctx.modifiers);
        let mut found = 0;
        for shops in 0..self.goal.limit {
            if found >= self.goal.copies {
                return Ok(Some(shops));
            }
            found += if shops % (self.goal.rerolls_per_day.saturating_add(1)) == 0 {
                shop = Shop::empty(&self.ctx.modifiers);
                self.open_day(rng, rolls)?
            } else {
                self.reroll(rng, rolls, &mut shop)?
            };
        }
        Ok((found >= self.goal.copies).then_some(self.goal.limit))
    }

    /// Copies in the first shop of a day.
    fn open_day(&self, rng: &mut Well512, rolls: &mut ItemRolls) -> Result<u32, ShopError> {
        if Shop::empty(&self.ctx.modifiers).repeats_one_item(&self.ctx) {
            let reads = &mut TypeReads::complete();
            let shop = Shop::open_day(rng, &self.ctx, reads, Vec::new())?;
            return Ok(self.copies_in(shop.offers()));
        }
        self.ordinary_offers(rng, rolls)
    }

    /// Copies in the shop after a reroll. `shop` only keeps the state between rerolls.
    fn reroll(
        &self,
        rng: &mut Well512,
        rolls: &mut ItemRolls,
        shop: &mut Shop,
    ) -> Result<u32, ShopError> {
        let credits = &mut RerollCredits::default();
        let (result, repeated) = shop.begin_reroll(rng, &self.ctx, credits, self.goal.luck)?;
        if result.lucky_shop.is_none() && repeated.is_none() {
            return self.ordinary_offers(rng, rolls);
        }
        let reads = &mut TypeReads::complete();
        shop.restock(rng, &self.ctx, reads, result.lucky_shop, repeated)?;
        Ok(self.copies_in(shop.offers()))
    }

    fn copies_in(&self, offers: &[Offer]) -> u32 {
        let hits = offers.iter().filter(|o| o.product == *self.goal.product);
        hits.map(|offer| u32::from(offer.copies)).sum()
    }

    fn ordinary_offers(&self, rng: &mut Well512, rolls: &mut ItemRolls) -> Result<u32, ShopError> {
        let mut found = 0;
        for _ in 0..self.ctx.shop_size() {
            found += u32::from(self.ordinary_offer(rng, rolls)?);
            salesman_sale(rng, &self.ctx.modifiers);
        }
        Ok(found)
    }

    /// Rolls an ordinary offer and returns whether it is the product.
    fn ordinary_offer(&self, rng: &mut Well512, rolls: &mut ItemRolls) -> Result<bool, ShopError> {
        let mut shuffle = rng.clone();
        rng.jump(&self.pools);
        let rarity = roll_rarity(rng, self.ctx.level);
        let hit = if let Some(start) = &self.starts[rarity] {
            shuffle.jump(start);
            rolls.shuffle_pool(&mut shuffle, &self.ctx, rarity);
            let reads = &mut TypeReads::complete();
            let place = rolls.pick(rng, &self.ctx, reads, rarity)?;
            self.ctx.pools.items[rarity][place] == *self.goal.product
        } else {
            // The words of a pick whose result does not matter.
            let words = if self.ctx.level < 2 { 2 } else { 1 };
            (0..words).for_each(|_| {
                rng.next_u32();
            });
            false
        };
        let replaced = replacement(rng, &self.ctx.modifiers);
        Ok(replaced.map_or(hit, |product| product == *self.goal.product))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OwnedItem, RunPools, ShopCatalog, ShopModifiers};
    use oakentower_catalog::Catalog;
    use oakentower_rng::Seeded;

    fn stream(sample: u64) -> Well512 {
        let mut source = Seeded(sample);
        Well512::restore(std::array::from_fn(|_| source.next_u32()), 0).expect("valid cursor")
    }

    fn shop_catalog() -> ShopCatalog {
        let raw = Catalog::load_default().expect("load catalog");
        ShopCatalog::from_catalog(&raw).expect("shop catalog")
    }

    fn context<'a>(
        catalog: &'a ShopCatalog,
        pools: &'a RunPools,
        owned: &'a [OwnedItem],
    ) -> ShopContext<'a> {
        ShopContext {
            catalog,
            pools,
            level: 4,
            day: 9,
            owned,
            modifiers: ShopModifiers::default(),
        }
    }

    /// The same search with the public functions of the shop. Also returns the random state.
    fn plain_sample(ctx: &ShopContext, goal: &SearchGoal, rng: &mut Well512) -> Option<u32> {
        let reads = &mut TypeReads::complete();
        let mut found = 0;
        let mut shops = 0;
        while shops < goal.limit {
            let mut shop = Shop::open_day(rng, ctx, reads, Vec::new()).expect("open shop");
            for rerolls in 0..=goal.rerolls_per_day {
                if rerolls > 0 {
                    let credits = &mut RerollCredits::default();
                    shop.reroll(rng, ctx, reads, credits, goal.luck)
                        .expect("reroll");
                }
                shops += 1;
                for offer in shop.offers() {
                    if offer.product == *goal.product {
                        found += u32::from(offer.copies);
                    }
                }
                if found >= goal.copies {
                    return Some(shops);
                }
                if shops == goal.limit {
                    break;
                }
            }
        }
        None
    }

    #[test]
    fn samples_equal_shops_opened_one_by_one() {
        let catalog = shop_catalog();
        let packs = ["dark", "goblin", "moon"];
        let pools = RunPools::new(&catalog.pools, &packs, false).expect("run pools");
        let owned = ["hook", "goblet"].map(|item| OwnedItem {
            item: item.into(),
            star: 1,
        });
        let plain = ShopModifiers::default();
        let events = ShopModifiers {
            eight_offers: true,
            mass_production: true,
            salesman: true,
            trick_or_treat: true,
            presents: true,
            deep_freeze: true,
            ..plain
        };
        let mut products: Vec<_> = pools.items.iter().map(|pool| pool[1].clone()).collect();
        products.push(ProductRef::potion("gold_vial"));
        products.push(ProductRef::new(
            oakentower_model::ProductKind::Present,
            "green_present",
        ));

        let (mut hits, mut misses) = (0, 0);
        for (level, day, modifiers, luck, rerolls_per_day) in [
            (1, 1, plain, 0, 0),
            (4, 9, plain, 0, 17),
            (5, 13, plain, 40, 3),
            (3, 3, events, 20, 4),
            (7, 9, events, 100, 2),
        ] {
            let ctx = ShopContext {
                level,
                day,
                modifiers,
                ..context(&catalog, &pools, &owned)
            };
            for product in &products {
                let goal = SearchGoal {
                    product,
                    copies: 2,
                    rerolls_per_day,
                    luck,
                    limit: 20,
                };
                let search = ShopSearch::new(ctx, goal).expect("search");
                for sample in 0..3 {
                    let mut rng = stream(sample);
                    let mut plain_rng = rng.clone();
                    let result = search.sample(&mut rng, &mut ItemRolls::default());
                    let expected = plain_sample(&ctx, &goal, &mut plain_rng);
                    assert_eq!(result, Ok(expected), "{product} level {level} day {day}");
                    assert_eq!(rng, plain_rng, "{product} level {level} day {day}");
                    match expected {
                        Some(_) => hits += 1,
                        None => misses += 1,
                    }
                }
            }
        }
        assert!(hits > 10 && misses > 10, "{hits} hits, {misses} misses");
    }

    #[test]
    fn search_with_luck_and_no_owned_items_skips_empty_roll2_shops() {
        let catalog = shop_catalog();
        let pools = RunPools::new(&catalog.pools, &["dark", "moon"], false).expect("run pools");
        let ctx = ShopContext {
            day: 5,
            ..context(&catalog, &pools, &[])
        };
        let goal = SearchGoal {
            product: &pools.items[3][0],
            copies: 2,
            rerolls_per_day: 5,
            luck: 100,
            limit: 18,
        };
        let search = ShopSearch::new(ctx, goal).expect("search");
        let mut saw_empty_roll2 = false;
        for sample in 0..25 {
            let mut rng = stream(sample);
            let mut plain_rng = rng.clone();
            let result = search.sample(&mut rng, &mut ItemRolls::default());
            let expected = plain_sample(&ctx, &goal, &mut plain_rng);
            assert_eq!(result, Ok(expected), "sample {sample}");
            assert_eq!(rng, plain_rng, "sample {sample}");

            let mut probe_rng = stream(sample);
            let reads = &mut TypeReads::complete();
            let mut shop = Shop::open_day(&mut probe_rng, &ctx, reads, Vec::new()).unwrap();
            for _ in 0..goal.rerolls_per_day {
                let credits = &mut RerollCredits::default();
                let res = shop
                    .reroll(&mut probe_rng, &ctx, reads, credits, goal.luck)
                    .unwrap();
                if res.lucky_shop == Some(2) {
                    assert!(shop.offers().is_empty());
                    saw_empty_roll2 = true;
                }
            }
        }
        assert!(saw_empty_roll2);
    }

    #[test]
    fn blocks_give_the_same_samples() {
        let catalog = shop_catalog();
        let pools = RunPools::new(&catalog.pools, &["dark"], false).expect("run pools");
        let product = &pools.items[0][0];
        let goal = SearchGoal {
            product,
            copies: 1,
            rerolls_per_day: 2,
            luck: 5,
            limit: 50,
        };
        let search = ShopSearch::new(context(&catalog, &pools, &[]), goal).expect("search");
        let all = search.run((0..30).map(stream)).expect("samples");
        let blocks = [0..11, 11..30].map(|block| search.run(block.map(stream)).expect("samples"));
        assert_eq!(blocks.concat(), all);
        assert_ne!(all[..15], all[15..]);
    }

    #[test]
    fn copies_and_limit_bound_the_result() {
        let catalog = shop_catalog();
        let pools = RunPools::new(&catalog.pools, &["dark"], false).expect("run pools");
        let run = |product: &ProductRef, copies, limit| {
            let goal = SearchGoal {
                product,
                copies,
                rerolls_per_day: 1,
                luck: 0,
                limit,
            };
            let search = ShopSearch::new(context(&catalog, &pools, &[]), goal)?;
            search.run((0..2).map(stream))
        };
        let common = &pools.items[0][0];
        assert_eq!(run(common, 0, 0), Ok(vec![Some(0); 2]));
        assert_eq!(run(common, 0, 9), Ok(vec![Some(0); 2]));
        assert_eq!(run(common, 1, 0), Ok(vec![None; 2]));
        // Shops without Luck never offer a potion.
        let vial = ProductRef::potion("gold_vial");
        assert_eq!(run(&vial, 1, 30), Ok(vec![None; 2]));
        let unknown = ProductRef::item("no_such_item");
        assert_eq!(
            run(&unknown, 1, 1),
            Err(ShopError::UnknownProduct(unknown.clone()))
        );
    }
}
