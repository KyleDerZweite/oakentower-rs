//! The potion shop of Granny's encounter.

use crate::lucky::random_potion;
use crate::offer::create_offer;
use crate::{Offer, ShopContext, ShopError};
use oakentower_rng::Random;

/// Granny always offers seven potions. The Stock perk does not add one.
const POTIONS: usize = 7;

/// The potion shop, open next to the ordinary shop of the day.
///
/// It has no rerolls and no freezing. It neither changes the frozen offers nor
/// the rerolls of the ordinary shop, which opens after the player left.
#[derive(Debug, Clone, PartialEq)]
pub struct PotionShop {
    pub(crate) offers: Vec<Offer>,
    pub(crate) stealing: bool,
}

impl PotionShop {
    /// Draws the potions like the Lucky Shop with random potions.
    ///
    /// A thief sees the same kind of offers, but all of them are free.
    pub fn open(
        rng: &mut impl Random,
        ctx: &ShopContext,
        stealing: bool,
    ) -> Result<Self, ShopError> {
        let offers = (0..POTIONS)
            .map(|index| {
                let potion = random_potion(rng, ctx)?;
                let mut offer = create_offer(rng, ctx, index, potion, false)?;
                if stealing {
                    offer.price = 0.0;
                }
                Ok(offer)
            })
            .collect::<Result<_, ShopError>>()?;
        Ok(Self { offers, stealing })
    }

    /// Offers that are left. Empty once a thief took a potion.
    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    /// Takes a potion. Its `price` is what the player pays.
    ///
    /// A thief gets one potion, then the shop closes.
    pub fn take(&mut self, index: usize) -> Option<Offer> {
        let place = self.offers.iter().position(|o| o.index == index)?;
        let offer = self.offers.remove(place);
        if self.stealing {
            self.offers.clear();
        }
        Some(offer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RunPools, ShopCatalog, ShopModifiers};
    use oakentower_catalog::Catalog;
    use oakentower_model::ProductKind;
    use oakentower_rng::{Seeded, Well512, draws};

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

    fn with_context(modifiers: ShopModifiers, test: impl Fn(&ShopContext)) {
        let raw = Catalog::load_default().expect("load catalog");
        let catalog = ShopCatalog::from_catalog(&raw).expect("shop catalog");
        let pools = RunPools::new(&catalog.pools, &["dark", "moon"], false).expect("run pools");
        test(&ShopContext {
            catalog: &catalog,
            pools: &pools,
            level: 5,
            day: 6,
            owned: &[],
            modifiers,
        });
    }

    #[test]
    fn a_customer_can_buy_all_seven_potions_at_their_price() {
        let modifiers = ShopModifiers {
            eight_offers: true,
            ..Default::default()
        };
        with_context(modifiers, |ctx| {
            let mut shop = PotionShop::open(&mut Seeded(3), ctx, false).expect("open");
            assert_eq!(shop.offers().len(), 7);
            for index in (0..7).rev() {
                let offer = shop.take(index).expect("offer");
                assert_eq!(offer.product.kind, ProductKind::Potion);
                let def = ctx.catalog.product(&offer.product).expect("potion");
                assert_eq!(offer.price, def.price);
                assert_eq!(shop.take(index), None);
            }
            assert!(shop.offers().is_empty());
        });
    }

    #[test]
    fn a_thief_gets_one_potion_from_the_same_offers() {
        with_context(ShopModifiers::default(), |ctx| {
            let bought = PotionShop::open(&mut Seeded(8), ctx, false).expect("open");
            let mut shop = PotionShop::open(&mut Seeded(8), ctx, true).expect("open");
            for (offer, priced) in shop.offers().iter().zip(bought.offers()) {
                assert_eq!((&offer.product, offer.price), (&priced.product, 0.0));
            }
            assert!(shop.take(2).is_some());
            assert!(shop.offers().is_empty());
            assert_eq!(shop.take(3), None);
        });
    }

    #[test]
    fn an_empty_essence_pool_gives_a_gold_vial_without_another_draw() {
        struct Words(std::array::IntoIter<u32, 5>);
        impl Random for Words {
            fn next_u32(&mut self) -> u32 {
                self.0.next().expect("unexpected draw")
            }
        }

        with_context(ShopModifiers::default(), |ctx| {
            let pools = RunPools::default();
            let ctx = ShopContext {
                pools: &pools,
                ..*ctx
            };
            // Miss Crownforge, roll 80, then choose Essences.
            let mut rng = Words([0, 0, 80, 0, 1].into_iter());
            let potion = random_potion(&mut rng, &ctx).unwrap();
            assert_eq!(potion, oakentower_model::ProductRef::potion("gold_vial"));
            assert_eq!(rng.0.len(), 0);
        });
    }

    #[test]
    fn draw_counts() {
        for salesman in [false, true] {
            let modifiers = ShopModifiers {
                salesman,
                ..Default::default()
            };
            with_context(modifiers, |ctx| {
                let mut rng = Counting {
                    inner: Seeded(21),
                    words: 0,
                };
                PotionShop::open(&mut rng, ctx, false).expect("open");

                let mut expected = Counting {
                    inner: Seeded(21),
                    words: 0,
                };
                let lists = &ctx.catalog.pools;
                for _ in 0..7 {
                    assert_ne!(draws::int_range(&mut expected, 1, 500), 500);
                    let list = match draws::int_up_to(&mut expected, 99) {
                        ..50 => &lists.vials,
                        50..80 => &lists.regular_potions,
                        80..95 if draws::single_word_below(&mut expected, 2) == 0 => {
                            &lists.lesser_potions
                        }
                        80..95 => &ctx.pools.essences,
                        _ => &lists.major_potions,
                    };
                    // The shuffle, then the three words of the animation.
                    let words = 16 * list.len() + 3 + usize::from(salesman);
                    (0..words).for_each(|_| {
                        expected.next_u32();
                    });
                }
                assert_eq!(rng.words, expected.words);
            });
        }
    }

    #[test]
    fn a_restored_state_continues_after_the_last_potion() {
        with_context(ShopModifiers::default(), |ctx| {
            let mut paid = Well512::seeded(5);
            let mut stolen = paid.clone();
            PotionShop::open(&mut paid, ctx, false).expect("open");
            PotionShop::open(&mut stolen, ctx, true).expect("open");
            assert_eq!(paid, stolen);
        });
    }
}
