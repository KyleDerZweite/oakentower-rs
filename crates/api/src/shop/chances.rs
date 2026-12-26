//! Chances of offers and Lucky Shops, without a draw. The formulas are in `oakentower-shop`.

use super::{LuckyShop, Shop, ShopSetup};
use crate::{ApiError, Product, Request};
use oakentower_catalog::SHOP_RARITIES;
use oakentower_catalog::lucky_shops::LuckySource;
use oakentower_model::{ProductKind, ProductRef};
use oakentower_shop::{
    PRESENT_ONE_IN, PRESENTS, RerollCredits, TREAT, TREAT_ONE_IN, lucky_shop_chances, shop_odds,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopChancesRequest {
    pub setup: ShopSetup,
}

impl Request for ShopChancesRequest {}

/// All chances go from 0 to 1.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShopChances {
    /// Rarity of an ordinary offer, before an encounter replaces it.
    pub rarities: Vec<RarityChance>,
    /// Products of an ordinary offer. The first shop of a day and rerolls without a Lucky Shop
    /// have only such offers, next to frozen ones.
    pub offers: Vec<OfferChance>,
    /// The item that fills the first three shops of day 3 with Mass Production, instead of
    /// `offers`. `null` on other days and without the perk.
    pub repeated_item: Option<Vec<OfferChance>>,
    /// Lucky Shops the next reroll can open.
    pub lucky_shops: Vec<LuckyChance>,
    /// One of them sells owned items and `owned` is empty, so the next reroll can fail with
    /// `empty_pool`.
    pub needs_owned_item: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RarityChance {
    pub rarity: &'static str,
    pub chance: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OfferChance {
    pub product: Product,
    /// Chance of one offer.
    pub chance: f64,
    /// Chance that at least one offer of a whole shop is this product.
    pub in_shop: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LuckyChance {
    pub shop: LuckyShop,
    /// Chance that the next reroll opens it, with the Luck and the credits of the setup.
    pub chance: f64,
    /// Chance once the reroll is lucky.
    pub chance_if_lucky: f64,
}

impl Shop {
    /// Chances with this setup. Shuffled lists count as evenly mixed, which is off by less than
    /// one in a million.
    pub fn chances(&self, request: &ShopChancesRequest) -> Result<ShopChances, ApiError> {
        let setup = &request.setup;
        self.check_setup(setup)?;
        let odds = shop_odds(setup.level.into());

        let mut offers = Chances::default();
        let mut repeated = Chances::default();
        self.with_context(setup, |ctx| {
            for (rarity, (pool, odds)) in ctx.pools.items.iter().zip(odds).enumerate() {
                let chance = f64::from(odds) / 100.0;
                let weights = ctx.item_weights(rarity)?;
                let total: f64 = weights.iter().sum();
                for (item, weight) in pool.iter().zip(weights) {
                    offers.add(item, chance * weight / total);
                    repeated.add(item, chance / pool.len() as f64);
                }
            }
            Ok(())
        })?;
        // Both encounters replace the rolled item, the present last.
        if setup.modifiers.trick_or_treat {
            let treat = ProductRef::new(ProductKind::Candy, TREAT);
            offers.replace(1.0 / f64::from(TREAT_ONE_IN), [(treat, 1.0)]);
        }
        if setup.modifiers.presents {
            let presents = PRESENTS.iter().enumerate().filter_map(|(place, id)| {
                let entries = PRESENTS.iter().filter(|other| *other == id).count();
                let first = !PRESENTS[..place].contains(id);
                let share = entries as f64 / PRESENTS.len() as f64;
                first.then(|| (ProductRef::new(ProductKind::Present, *id), share))
            });
            offers.replace(1.0 / f64::from(PRESENT_ONE_IN), presents);
        }

        let size = setup.shop_size();
        let mass_production = setup.modifiers.mass_production && setup.day == 3;
        Ok(ShopChances {
            rarities: SHOP_RARITIES
                .into_iter()
                .zip(odds)
                .map(|(rarity, chance)| RarityChance {
                    rarity,
                    chance: f64::from(chance) / 100.0,
                })
                .collect(),
            offers: offers.finish(|chance| 1.0 - missing(chance, size)),
            repeated_item: mass_production.then(|| repeated.finish(|chance| chance)),
            lucky_shops: self.lucky_chances(setup),
            needs_owned_item: self.needs_owned_item(setup, &(&setup.credits).into()),
        })
    }

    /// Whether a reroll with these credits can open the Lucky Shop of owned items without any.
    pub(super) fn needs_owned_item(&self, setup: &ShopSetup, credits: &RerollCredits) -> bool {
        let (day, luck) = (setup.day.into(), setup.luck.into());
        setup.owned.is_empty()
            && lucky_shop_chances(&self.catalog, day, luck, credits)
                .iter()
                .any(|lucky| lucky.chance > 0.0 && lucky.shop.source == LuckySource::OwnedItems)
    }

    fn lucky_chances(&self, setup: &ShopSetup) -> Vec<LuckyChance> {
        let credits = (&setup.credits).into();
        lucky_shop_chances(&self.catalog, setup.day.into(), setup.luck.into(), &credits)
            .into_iter()
            .map(|lucky| LuckyChance {
                shop: lucky.shop.into(),
                chance: lucky.chance,
                chance_if_lucky: lucky.chance_if_lucky,
            })
            .collect()
    }
}

/// Chance that none of `offers` independent offers is a product. Plain products give the same
/// digits on every platform, `powi` does not promise that.
fn missing(chance: f64, offers: usize) -> f64 {
    (0..offers).map(|_| 1.0 - chance).product()
}

/// Chances per product in the order of their first entry.
#[derive(Default)]
struct Chances(Vec<(ProductRef, f64)>);

impl Chances {
    fn add(&mut self, product: &ProductRef, chance: f64) {
        match self.0.iter_mut().find(|(known, _)| known == product) {
            Some((_, sum)) => *sum += chance,
            None => self.0.push((product.clone(), chance)),
        }
    }

    /// Replaces the result with one of the products, whose shares add up to 1.
    fn replace(&mut self, chance: f64, products: impl IntoIterator<Item = (ProductRef, f64)>) {
        for (_, kept) in &mut self.0 {
            *kept *= 1.0 - chance;
        }
        for (product, share) in products {
            self.add(&product, chance * share);
        }
    }

    fn finish(self, in_shop: impl Fn(f64) -> f64) -> Vec<OfferChance> {
        self.0
            .into_iter()
            .filter(|(_, chance)| *chance > 0.0)
            .map(|(product, chance)| OfferChance {
                product: (&product).into(),
                chance,
                in_shop: in_shop(chance),
            })
            .collect()
    }
}
