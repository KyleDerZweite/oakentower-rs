//! Reroll price, credits and the reroll itself.

use crate::lucky::{HOARD_SHOP, Stock, apply_effects, create_offers, roll_variant};
use crate::offer::roll_one_item;
use crate::{Shop, ShopContext, ShopError, TypeReads};
use oakentower_model::ProductRef;
use oakentower_rng::{Random, draws};

/// From this paid reroll of the day on, every reroll raises the price.
const PRICE_INCREASE_AFTER: u32 = 15;
const PRICE_INCREASE: f64 = 2.0;

/// Run-wide reroll bonuses. A reroll uses them up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RerollCredits {
    pub free: u32,
    /// Rerolls at half the price, rounded down. A free reroll uses one up too.
    pub half_price: u32,
    /// Guaranteed Lucky Rerolls. One is used up even if Luck would have hit.
    pub lucky: u32,
    /// The Dragon's Hoard encounter waits for the next reroll that is not lucky.
    pub dragons_hoard: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RerollResult {
    pub paid: f64,
    /// Number of the Lucky Shop, if the reroll opened one.
    pub lucky_shop: Option<u8>,
}

impl Shop {
    /// Gold the next reroll costs with these credits.
    pub fn reroll_price(&self, credits: &RerollCredits) -> f64 {
        if credits.free > 0 {
            0.0
        } else if credits.half_price > 0 {
            (self.reroll_price / 2.0).floor()
        } else {
            self.reroll_price
        }
    }

    /// Rerolls the shop. `luck` is the chance of a Lucky Shop in percent.
    ///
    /// The caller checks that the player can pay [`Shop::reroll_price`]. After an
    /// error, the shop, the credits and the random stream are partly updated.
    pub fn reroll(
        &mut self,
        rng: &mut impl Random,
        ctx: &ShopContext,
        reads: &mut TypeReads,
        credits: &mut RerollCredits,
        luck: u32,
    ) -> Result<RerollResult, ShopError> {
        let (result, repeated) = self.begin_reroll(rng, ctx, credits, luck)?;
        self.restock(rng, ctx, reads, result.lucky_shop, repeated)?;
        Ok(result)
    }

    /// Everything of a reroll before its offers, with the item of Mass Production if it applies.
    pub(crate) fn begin_reroll(
        &mut self,
        rng: &mut impl Random,
        ctx: &ShopContext,
        credits: &mut RerollCredits,
        luck: u32,
    ) -> Result<(RerollResult, Option<ProductRef>), ShopError> {
        coin_effect(rng);

        self.rerolls += 1;
        let repeated = if self.repeats_one_item(ctx) {
            Some(roll_one_item(rng, ctx, true)?)
        } else {
            None
        };

        let (paid, raised) = self.pay_reroll(credits);
        if raised {
            coin_effect(rng);
        }
        self.clear_for_reroll(ctx.modifiers.deep_freeze);

        // The Luck roll is made even if a guaranteed Lucky Reroll is left.
        let mut lucky = draws::int_up_to(rng, 99) < i64::from(luck);
        if credits.lucky > 0 {
            credits.lucky -= 1;
            lucky = true;
        }
        let number = if lucky {
            flash_effect(rng, ctx);
            (0..12).for_each(|_| particle_effect(rng));
            Some(roll_variant(rng, ctx))
        } else if std::mem::take(&mut credits.dragons_hoard) {
            Some(HOARD_SHOP)
        } else {
            None
        };

        let result = RerollResult {
            paid,
            lucky_shop: number,
        };
        Ok((result, repeated))
    }

    /// Pays for `count` rerolls without new offers. Returns the gold they cost.
    pub fn pay_rerolls(&mut self, credits: &mut RerollCredits, count: u32) -> f64 {
        self.rerolls += count;
        (0..count).map(|_| self.pay_reroll(credits).0).sum()
    }

    /// Uses up the credits of a reroll. Returns its price and whether the next one costs more.
    pub(crate) fn pay_reroll(&mut self, credits: &mut RerollCredits) -> (f64, bool) {
        let paid = self.reroll_price(credits);
        credits.free = credits.free.saturating_sub(1);
        credits.half_price = credits.half_price.saturating_sub(1);
        if paid > 0.0 {
            self.paid_rerolls += 1;
        }
        let raised = self.paid_rerolls >= PRICE_INCREASE_AFTER;
        if raised {
            self.reroll_price += PRICE_INCREASE;
        }
        (paid, raised)
    }

    /// Fills the free places, with the offers of a Lucky Shop if one is given.
    pub(crate) fn restock(
        &mut self,
        rng: &mut impl Random,
        ctx: &ShopContext,
        reads: &mut TypeReads,
        number: Option<u8>,
        repeated: Option<ProductRef>,
    ) -> Result<(), ShopError> {
        let lucky_shops = &ctx.catalog.lucky_shops;
        let shop = number
            .map(|n| lucky_shops.get(n).ok_or(ShopError::UnknownLuckyShop(n)))
            .transpose()?;
        let stock = Stock::prepare(rng, ctx, shop, repeated)?;
        if number == Some(HOARD_SHOP) {
            for _ in 0..25 {
                rng.next_u32();
                particle_effect(rng);
            }
            flash_effect(rng, ctx);
        }

        let (free, free_len) = self.free_places(ctx);
        let kept = self.offers.len();
        create_offers(
            rng,
            ctx,
            reads,
            stock,
            free[..free_len].iter().copied(),
            false,
            &mut self.offers,
        )?;
        if let Some(shop) = shop {
            apply_effects(rng, shop, &mut self.offers, kept);
        }
        Ok(())
    }
}

/// Flying coin of a payment, also shown for a free reroll.
fn coin_effect(rng: &mut impl Random) {
    draws::int_range(rng, 50, 70);
}

/// Direction, speed and size of a particle.
fn particle_effect(rng: &mut impl Random) {
    draws::int_range(rng, 0, 360);
    draws::int_range(rng, 7, 12);
    draws::float_range(rng, 1.0, 2.0);
}

fn flash_effect(rng: &mut impl Random, ctx: &ShopContext) {
    if !ctx.modifiers.flashes_off {
        draws::int_up_to(rng, 359);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OwnedItem, RunPools, ShopCatalog, ShopModifiers};
    use oakentower_catalog::Catalog;
    use oakentower_catalog::lucky_shops::{LOG_SHOP, LuckySource};
    use oakentower_rng::Seeded;
    use std::collections::BTreeMap;

    const PACKS: [&str; 8] = [
        "arcane", "dark", "dragon", "elven", "flame", "goblin", "holy", "moon",
    ];
    /// Words of a shuffle of all four pools of these packs.
    const SHUFFLES: usize = 16 * 117;

    struct Counting {
        inner: Seeded,
        words: usize,
    }

    impl Random for Counting {
        fn next_u32(&mut self) -> u32 {
            self.words += 1;
            self.inner.next_u32()
        }
    }

    fn counting(seed: u64) -> Counting {
        Counting {
            inner: Seeded(seed),
            words: 0,
        }
    }

    struct Setup {
        catalog: ShopCatalog,
        pools: RunPools,
        owned: Vec<OwnedItem>,
    }

    impl Setup {
        fn new() -> Self {
            let raw = Catalog::load_default().expect("load catalog");
            let catalog = ShopCatalog::from_catalog(&raw).expect("shop catalog");
            let pools = RunPools::new(&catalog.pools, &PACKS, false).expect("run pools");
            assert_eq!(pools.items.iter().map(Vec::len).sum::<usize>(), 117);
            let owned = vec![OwnedItem {
                item: "hook".into(),
                star: 1,
            }];
            Self {
                catalog,
                pools,
                owned,
            }
        }

        fn ctx(&self, level: i32, day: u32, modifiers: ShopModifiers) -> ShopContext<'_> {
            ShopContext {
                catalog: &self.catalog,
                pools: &self.pools,
                level,
                day,
                owned: &self.owned,
                modifiers,
            }
        }
    }

    fn open(rng: &mut impl Random, ctx: &ShopContext) -> Shop {
        Shop::open_day(rng, ctx, &mut TypeReads::complete(), Vec::new()).expect("open shop")
    }

    fn reroll(
        shop: &mut Shop,
        rng: &mut impl Random,
        ctx: &ShopContext,
        credits: &mut RerollCredits,
        luck: u32,
    ) -> RerollResult {
        shop.reroll(rng, ctx, &mut TypeReads::complete(), credits, luck)
            .expect("reroll")
    }

    fn ids(shop: &Shop) -> Vec<&str> {
        shop.offers()
            .iter()
            .map(|o| o.product.id.as_str())
            .collect()
    }

    #[test]
    fn without_owned_items_roll2_leaves_free_slots_empty() {
        let mut setup = Setup::new();
        setup.owned.clear();

        let plain = setup.ctx(1, 3, ShopModifiers::default());
        let mut shop = open(&mut counting(1), &plain);
        shop.clear_for_reroll(false);
        let mut rng = counting(7);
        let mut reads = TypeReads::new_session();
        let before_reads = reads.clone();
        shop.restock(
            &mut rng,
            &plain,
            &mut reads,
            Some(2),
            Some(ProductRef::item("hook")),
        )
        .unwrap();
        assert!(shop.offers().is_empty());
        assert_eq!(rng.words, 0);
        assert_eq!(reads, before_reads);

        let deep = setup.ctx(
            1,
            3,
            ShopModifiers {
                deep_freeze: true,
                ..ShopModifiers::default()
            },
        );
        let mut shop = open(&mut counting(1), &deep);
        assert!(shop.set_frozen(0, true));
        let frozen = shop.offers()[0].clone();
        shop.clear_for_reroll(true);
        let mut rng = counting(7);
        let mut reads = TypeReads::new_session();
        let before_reads = reads.clone();
        shop.restock(&mut rng, &deep, &mut reads, Some(2), None)
            .unwrap();
        assert_eq!(shop.offers(), &[frozen]);
        assert_eq!(rng.words, 0);
        assert_eq!(reads, before_reads);

        let reached = (0..500u64).any(|seed| {
            let mut rng = Seeded(seed);
            let mut shop = open(&mut rng, &plain);
            let mut credits = RerollCredits {
                lucky: 1,
                ..RerollCredits::default()
            };
            let result = reroll(&mut shop, &mut rng, &plain, &mut credits, 0);
            if result.lucky_shop != Some(2) {
                return false;
            }
            assert_eq!(result.paid, 3.0);
            assert_eq!(credits.lucky, 0);
            assert!(shop.offers().is_empty());
            // A follow-up ordinary reroll fills the shop again.
            reroll(&mut shop, &mut rng, &plain, &mut credits, 0);
            assert_eq!(shop.offers().len(), plain.shop_size());
            true
        });
        assert!(reached);
    }

    #[test]
    fn draw_counts_of_ordinary_shops() {
        let setup = Setup::new();
        let mut rng = counting(1);
        open(&mut rng, &setup.ctx(1, 1, ShopModifiers::default()));
        assert_eq!(rng.words, 7 * (SHUFFLES + 2 + 2 + 3));

        let mut rng = counting(1);
        let ctx = setup.ctx(2, 2, ShopModifiers::default());
        let mut shop = open(&mut rng, &ctx);
        assert_eq!(rng.words, 7 * (SHUFFLES + 2 + 1 + 3));

        // A paid reroll adds the coin and the Luck roll.
        rng.words = 0;
        reroll(&mut shop, &mut rng, &ctx, &mut RerollCredits::default(), 0);
        assert_eq!(rng.words, 2 + 2 + 7 * (SHUFFLES + 2 + 1 + 3));

        let modifiers = ShopModifiers {
            eight_offers: true,
            salesman: true,
            ..Default::default()
        };
        let mut rng = counting(1);
        let shop = open(&mut rng, &setup.ctx(2, 2, modifiers));
        assert_eq!(shop.offers().len(), 8);
        assert_eq!(rng.words, 8 * (SHUFFLES + 2 + 1 + 4));
    }

    #[test]
    fn a_new_session_reads_every_item_once() {
        let setup = Setup::new();
        let ctx = setup.ctx(7, 9, ShopModifiers::default());
        let mut reads = TypeReads::new_session();
        let mut rng = counting(3);
        for _ in 0..20 {
            Shop::open_day(&mut rng, &ctx, &mut reads, Vec::new()).expect("open shop");
        }
        let warm = 20 * 7 * (SHUFFLES + 2 + 1 + 3);
        assert_eq!(rng.words - warm, 2 * 117);
    }

    #[test]
    fn a_guaranteed_lucky_reroll_is_used_up_but_not_by_the_day_start() {
        let setup = Setup::new();
        let ctx = setup.ctx(3, 9, ShopModifiers::default());
        let mut credits = RerollCredits {
            lucky: 2,
            ..Default::default()
        };
        let mut rng = Seeded(5);
        let mut shop = open(&mut rng, &ctx);
        // Used up although 100 percent Luck would have been enough.
        assert!(
            reroll(&mut shop, &mut rng, &ctx, &mut credits, 100)
                .lucky_shop
                .is_some()
        );
        assert_eq!(credits.lucky, 1);
        assert!(
            reroll(&mut shop, &mut rng, &ctx, &mut credits, 0)
                .lucky_shop
                .is_some()
        );
        assert_eq!(credits.lucky, 0);
        assert_eq!(
            reroll(&mut shop, &mut rng, &ctx, &mut credits, 0).lucky_shop,
            None
        );
    }

    #[test]
    fn reroll_prices_and_credits() {
        let setup = Setup::new();
        let ctx = setup.ctx(1, 2, ShopModifiers::default());
        let mut rng = Seeded(7);
        let mut shop = open(&mut rng, &ctx);
        let mut credits = RerollCredits {
            free: 1,
            half_price: 2,
            ..Default::default()
        };
        // The free reroll also uses up a half-price one.
        let paid: Vec<_> = (0..3)
            .map(|_| reroll(&mut shop, &mut rng, &ctx, &mut credits, 0).paid)
            .collect();
        assert_eq!(paid, [0.0, 1.0, 3.0]);
        assert_eq!(credits, RerollCredits::default());

        // The 15th paid reroll still costs 3 and raises the price for the next one.
        let paid: Vec<_> = (0..15)
            .map(|_| reroll(&mut shop, &mut rng, &ctx, &mut credits, 0).paid)
            .collect();
        assert_eq!(paid[..13], [3.0; 13]);
        assert_eq!(paid[13..], [5.0, 7.0]);

        let modifiers = ShopModifiers {
            cheaper_rerolls: true,
            ..Default::default()
        };
        let shop = open(&mut rng, &setup.ctx(1, 3, modifiers));
        assert_eq!(shop.reroll_price(&credits), 2.0);
    }

    #[test]
    fn a_new_day_resets_the_reroll_price() {
        let setup = Setup::new();
        let mut rng = Seeded(29);
        let mut credits = RerollCredits::default();
        for day in [4, 5] {
            let ctx = setup.ctx(3, day, ShopModifiers::default());
            let mut shop = open(&mut rng, &ctx);
            let paid: Vec<_> = (0..17)
                .map(|_| reroll(&mut shop, &mut rng, &ctx, &mut credits, 0).paid)
                .collect();
            assert_eq!(paid[..15], [3.0; 15]);
            assert_eq!(paid[15..], [5.0, 7.0]);
        }
    }

    #[test]
    fn rarities_follow_the_shop_odds() {
        let setup = Setup::new();
        for level in [1, 4, 7] {
            let ctx = setup.ctx(level, 5, ShopModifiers::default());
            let mut rng = Seeded(level as u64);
            let mut counts = [0; 4];
            for _ in 0..400 {
                for offer in open(&mut rng, &ctx).offers() {
                    let rarity = setup
                        .pools
                        .items
                        .iter()
                        .position(|p| p.contains(&offer.product));
                    counts[rarity.expect("item of the run")] += 1;
                }
            }
            for (count, chance) in counts.into_iter().zip(crate::shop_odds(level)) {
                let expected = f64::from(chance) * 28.0;
                assert!(
                    (f64::from(count) - expected).abs() < 170.0,
                    "level {level}: {counts:?}"
                );
                assert!(chance > 0 || count == 0);
            }
        }
    }

    #[test]
    fn frozen_offers_survive_a_reroll_only_with_deep_freeze() {
        let setup = Setup::new();
        let plain = setup.ctx(3, 9, ShopModifiers::default());
        let deep = setup.ctx(
            3,
            9,
            ShopModifiers {
                deep_freeze: true,
                ..Default::default()
            },
        );
        let mut rng = counting(11);
        let mut shop = open(&mut rng, &plain);
        assert!(shop.set_frozen(4, true));
        assert!(shop.set_frozen(2, true));
        assert!(!shop.set_frozen(7, true));
        let kept = [shop.offers()[2].clone(), shop.offers()[4].clone()];
        assert_eq!(
            shop.frozen(),
            [kept[1].product.clone(), kept[0].product.clone()]
        );

        rng.words = 0;
        let mut credits = RerollCredits::default();
        reroll(&mut shop, &mut rng, &deep, &mut credits, 0);
        // Kept offers draw nothing.
        assert_eq!(rng.words, 4 + 5 * (SHUFFLES + 6));
        assert_eq!(shop.offers()[..2], kept);
        let mut places: Vec<_> = shop.offers().iter().map(|o| o.index).collect();
        places.sort_unstable();
        assert_eq!(places, [0, 1, 2, 3, 4, 5, 6]);

        // The product frozen last returns first and only draws its creation.
        rng.words = 0;
        let frozen = shop.frozen().to_vec();
        let next = Shop::open_day(&mut rng, &plain, &mut TypeReads::complete(), frozen.clone())
            .expect("open shop");
        assert_eq!(rng.words, 2 * 3 + 5 * (SHUFFLES + 6));
        assert_eq!(next.offers()[0].product, frozen[1]);
        assert_eq!(next.offers()[1].product, frozen[0]);

        reroll(&mut shop, &mut rng, &plain, &mut credits, 0);
        assert!(shop.frozen().is_empty());
        assert!(shop.offers().iter().all(|o| !o.frozen));
    }

    #[test]
    fn buying_removes_the_offer_and_returns_its_price() {
        let setup = Setup::new();
        let mut shop = open(&mut Seeded(2), &setup.ctx(3, 4, ShopModifiers::default()));
        let offer = shop.offers()[3].clone();
        shop.set_frozen(3, true);
        let bought = shop.buy(3).expect("offer");
        assert_eq!((bought.product, bought.price), (offer.product, offer.price));
        assert!(shop.buy(3).is_none());
        assert_eq!(shop.offers().len(), 6);
        assert!(shop.frozen().is_empty());
    }

    #[test]
    fn buying_a_potion_returns_all_offers_if_one_is_frozen() {
        let setup = Setup::new();
        let ctx = setup.ctx(3, 9, ShopModifiers::default());
        let mut plain = open(&mut Seeded(1), &ctx);
        plain.clear_for_reroll(false);
        // The first offer of this Lucky Shop is a potion.
        plain
            .restock(
                &mut Seeded(13),
                &ctx,
                &mut TypeReads::complete(),
                Some(13),
                None,
            )
            .expect("restock");
        let products = |shop: &Shop, places: &[usize]| {
            let offers = places.iter().map(|i| shop.offers()[*i].product.clone());
            offers.collect::<Vec<_>>()
        };

        let mut shop = plain.clone();
        shop.set_frozen(4, true);
        let rest = products(&shop, &[1, 2, 3, 4, 5, 6]);
        shop.buy(0).expect("potion");
        assert_eq!(shop.frozen(), rest);
        assert_eq!(shop.offers().iter().filter(|o| o.frozen).count(), 1);

        let mut shop = plain.clone();
        shop.buy(0).expect("potion");
        assert!(shop.frozen().is_empty());

        let mut shop = plain;
        shop.set_frozen(4, true);
        shop.set_frozen(5, true);
        let kept = products(&shop, &[5]);
        shop.buy(4).expect("item");
        assert_eq!(shop.frozen(), kept);
    }

    #[test]
    fn mass_production_repeats_one_item_for_three_shops() {
        let setup = Setup::new();
        let modifiers = ShopModifiers {
            mass_production: true,
            ..Default::default()
        };
        let ctx = setup.ctx(3, 3, modifiers);
        let mut rng = Seeded(17);
        let mut shop = open(&mut rng, &ctx);
        let same = |shop: &Shop| ids(shop).windows(2).all(|pair| pair[0] == pair[1]);
        assert!(same(&shop));
        let repeated: Vec<_> = (0..3)
            .map(|_| {
                reroll(&mut shop, &mut rng, &ctx, &mut RerollCredits::default(), 0);
                same(&shop)
            })
            .collect();
        assert_eq!(repeated, [true, true, false]);
        assert!(!same(&open(&mut rng, &setup.ctx(3, 4, modifiers))));
    }

    #[test]
    fn flash_sale_halves_the_shop_until_a_reroll() {
        let setup = Setup::new();
        for sale in [false, true] {
            let modifiers = ShopModifiers {
                flash_sale: sale,
                ..Default::default()
            };
            let ctx = setup.ctx(4, 9, modifiers);
            let mut rng = Seeded(9);
            let mut shop = open(&mut rng, &ctx);
            for offer in shop.offers() {
                let full = setup.catalog.product(&offer.product).unwrap().price;
                let price = if sale {
                    (full / 2.0).round_ties_even()
                } else {
                    full
                };
                assert_eq!((offer.on_sale, offer.price), (sale, price));
            }
            reroll(&mut shop, &mut rng, &ctx, &mut RerollCredits::default(), 0);
            assert!(shop.offers().iter().all(|o| !o.on_sale));
        }
    }

    #[test]
    fn variant_chances_by_day() {
        let setup = Setup::new();
        let count = |day| {
            let ctx = setup.ctx(3, day, ShopModifiers::default());
            let mut rng = Seeded(u64::from(day));
            let mut counts = BTreeMap::new();
            for _ in 0..8000 {
                *counts.entry(roll_variant(&mut rng, &ctx)).or_insert(0) += 1;
            }
            counts
        };
        let shop = |n| setup.catalog.lucky_shops.get(n).unwrap();

        let early = count(7);
        let numbers = early.keys().filter(|n| **n != LOG_SHOP);
        assert!(numbers.clone().all(|n| shop(*n).before_day_8));
        assert_eq!(numbers.count(), 25);
        assert!(
            early
                .iter()
                .all(|(n, c)| *n == LOG_SHOP || (230..410).contains(c))
        );

        let late = count(8);
        for chance in [25u8, 35, 40] {
            let hits: i32 = late
                .iter()
                .filter(|(n, _)| shop(**n).group_chance == Some(chance))
                .map(|(_, c)| c)
                .sum();
            let expected = i32::from(chance) * 80;
            assert!((hits - expected).abs() < 200, "{chance}: {hits}");
        }
        // Three percent on top of its own share.
        assert!(count(12)[&18] > late[&18] + 150);
    }

    #[test]
    fn every_lucky_shop_offers_what_its_record_says() {
        let setup = Setup::new();
        for eight_offers in [false, true] {
            let modifiers = ShopModifiers {
                eight_offers,
                ..Default::default()
            };
            let ctx = setup.ctx(3, 9, modifiers);
            for def in setup.catalog.lucky_shops.iter() {
                let mut shop = open(&mut Seeded(1), &ctx);
                shop.clear_for_reroll(false);
                let mut rng = Seeded(u64::from(def.number));
                let reads = &mut TypeReads::complete();
                let result = shop.restock(&mut rng, &ctx, reads, Some(def.number), None);
                result.unwrap_or_else(|err| panic!("{}: {err}", def.id));
                assert_eq!(shop.offers().len(), ctx.shop_size(), "{}", def.id);

                let special = if def.first_offer_only {
                    1
                } else {
                    ctx.shop_size()
                };
                for (place, offer) in shop.offers().iter().enumerate() {
                    let product = &offer.product;
                    let fits = match &def.source {
                        LuckySource::OwnedItems => product.id == "hook",
                        LuckySource::LegendaryItems => setup.pools.items[3].contains(product),
                        LuckySource::OneItem => *product == shop.offers()[0].product,
                        LuckySource::PackEssences => setup.pools.essences.contains(product),
                        LuckySource::Listed { products, .. } => products.contains(product),
                        LuckySource::Builds(builds) => builds.iter().any(|b| {
                            let mut entries = b.entries.iter().chain([&b.eighth_entry]);
                            entries.any(|e| e.0.contains(product))
                        }),
                        LuckySource::RandomPotions => {
                            product.kind == oakentower_model::ProductKind::Potion
                        }
                        LuckySource::Regular => {
                            setup.pools.items.iter().any(|p| p.contains(product))
                        }
                    };
                    assert!(place >= special || fits, "{}: {product}", def.id);
                    assert_eq!(offer.bonus, def.bonus);
                    assert_eq!(offer.copies, if def.number == 26 { 3 } else { 1 });
                }
                let free = shop.offers().iter().filter(|o| o.price == 0.0).count();
                let on_sale = shop.offers().iter().filter(|o| o.on_sale).count();
                let expected = match def.number {
                    1 => (0, ctx.shop_size()),
                    6 => (3, 3),
                    _ => (0, 0),
                };
                assert_eq!((free, on_sale), expected, "{}", def.id);
            }
        }
    }

    #[test]
    fn statically_verified_shops_have_the_checked_offers_and_odds() {
        const SHOPS: u32 = 2400;
        let setup = Setup::new();
        let restock = |number: u8, eight_offers: bool, seed: u32| {
            let modifiers = ShopModifiers {
                eight_offers,
                ..Default::default()
            };
            let ctx = setup.ctx(3, 9, modifiers);
            let mut shop = Shop::empty(&modifiers);
            let mut rng = Seeded(seed.into());
            let reads = &mut TypeReads::complete();
            shop.restock(&mut rng, &ctx, reads, Some(number), None)
                .expect("restock");
            for offer in shop.offers() {
                let base = setup.catalog.product(&offer.product).unwrap().price;
                assert_eq!((offer.price, offer.on_sale), (base, false));
            }
            shop
        };
        let assert_share = |count: u32, total: u32, chance: f64, what: &str| {
            let share = f64::from(count) / f64::from(total);
            let limit = 5.0 * (chance * (1.0 - chance) / f64::from(total)).sqrt();
            assert!((share - chance).abs() < limit, "{what}: {share}");
        };

        // Each offer draws from the whole list.
        let vault = [
            ("treasure_chest", 1),
            ("goblet", 1),
            ("value_potion", 1),
            ("excellence_flask", 1),
            ("beetle_potion", 1),
        ];
        let chronomancer = [
            ("time_vial", 1),
            ("time_tonic", 1),
            ("ink", 1),
            ("time_pendant", 2),
            ("dream_catcher", 2),
        ];
        for (number, weights) in [(12, vault), (17, chronomancer)] {
            let mut counts = BTreeMap::new();
            for seed in 0..SHOPS {
                for id in ids(&restock(number, false, seed)) {
                    *counts.entry(id.to_owned()).or_insert(0) += 1;
                }
            }
            assert_eq!(counts.len(), weights.len());
            let sum: u32 = weights.iter().map(|(_, weight)| weight).sum();
            for (id, weight) in weights {
                let chance = f64::from(weight) / f64::from(sum);
                assert_share(counts[id], 7 * SHOPS, chance, id);
            }
        }

        // Fixed lists are handed out from their end.
        let picks = [
            "dragons_call",
            "conjure_spear",
            "natures_call",
            "mace_study",
            "brew_today",
        ];
        let mut picked = [0; 5];
        for seed in 0..SHOPS {
            let shop = restock(23, true, seed);
            let mut slots = ids(&shop);
            slots.reverse();
            assert_eq!(slots[..6], ["jar_of_charges", "recharge_rod"].repeat(3));
            assert_eq!(slots[7], "jar_of_charges");
            let pick = picks.iter().position(|id| *id == slots[6]);
            picked[pick.expect("listed item")] += 1;
        }
        for (count, id) in picked.into_iter().zip(picks) {
            assert_share(count, SHOPS, 1.0 / 5.0, id);
        }

        let carmen = [
            "rainbow_potion",
            "liquid_luck",
            "rainbow_potion",
            "small_luck_potion",
            "rainbow_potion",
            "potion_of_appearance",
            "small_luck_potion",
            "rainbow_potion",
        ];
        for size in [7, 8] {
            let shop = restock(25, size == 8, 1);
            assert!(
                ids(&shop)
                    .into_iter()
                    .eq(carmen[..size].iter().rev().copied())
            );
        }

        let tailored = setup.catalog.lucky_shops.get(10).unwrap();
        let LuckySource::Builds(builds) = &tailored.source else {
            panic!("roll10 has builds");
        };
        assert_eq!(builds.len(), 12);
        let mut counts = [0; 12];
        for seed in 0..SHOPS {
            let shop = restock(10, true, seed);
            let build = builds.iter().position(|build| {
                let slots = build.entries.iter().chain([&build.eighth_entry]).rev();
                let offers = shop.offers().iter().map(|o| &o.product);
                offers.eq(slots.map(|entry| &entry.0[0]))
            });
            counts[build.expect("a whole build")] += 1;
        }
        for (index, count) in counts.into_iter().enumerate() {
            assert_share(count, SHOPS, 1.0 / 12.0, &format!("build {index}"));
        }
    }

    #[test]
    fn statically_verified_shops_have_the_checked_chances() {
        let setup = Setup::new();
        let chance = |day, number| {
            let credits = RerollCredits::default();
            let chances = crate::lucky_shop_chances(&setup.catalog, day, 100, &credits);
            let shop = chances.iter().find(|c| c.shop.number == number);
            shop.map_or(0.0, |c| c.chance_if_lucky)
        };
        // The Log shop replaces one in 1000 results.
        let close = |actual: f64, before_log: f64| (actual - before_log * 0.999).abs() < 1e-12;
        for (number, early, late) in [
            (10, 0.0, 0.35 / 11.0),
            (12, 1.0 / 25.0, 0.25 / 8.0),
            (17, 1.0 / 25.0, 0.4 / 14.0),
            (23, 1.0 / 25.0, 0.4 / 14.0),
            (25, 0.0, 0.25 / 8.0),
        ] {
            assert!(close(chance(7, number), early), "roll{number}");
            assert!(close(chance(8, number), late), "roll{number}");
        }
    }

    #[test]
    fn dragons_hoard_opens_on_the_next_reroll_without_luck() {
        let setup = Setup::new();
        let ctx = setup.ctx(3, 9, ShopModifiers::default());
        let mut rng = Seeded(23);
        let mut shop = open(&mut rng, &ctx);
        let mut credits = RerollCredits {
            lucky: 1,
            dragons_hoard: true,
            ..Default::default()
        };
        assert_ne!(
            reroll(&mut shop, &mut rng, &ctx, &mut credits, 0).lucky_shop,
            Some(HOARD_SHOP)
        );
        assert!(credits.dragons_hoard);
        assert_eq!(
            reroll(&mut shop, &mut rng, &ctx, &mut credits, 0).lucky_shop,
            Some(HOARD_SHOP)
        );
        assert!(!credits.dragons_hoard);
        // Builds are handed out from their end.
        assert_eq!(ids(&shop)[0], "vaultkeeper_potion");
        assert_eq!(ids(&shop)[6], "goblet");
    }

    #[test]
    fn screen_positions_start_with_the_second_column() {
        let row = |size, places: std::ops::Range<usize>| {
            places
                .map(|i| Shop::screen_position(i, size))
                .collect::<Vec<_>>()
        };
        assert_eq!(row(7, 0..4), [(0, 1), (0, 2), (0, 3), (0, 0)]);
        assert_eq!(row(7, 4..7), [(1, 0), (1, 1), (1, 2)]);
        assert_eq!(row(8, 4..8), [(1, 1), (1, 2), (1, 3), (1, 0)]);
    }
}
