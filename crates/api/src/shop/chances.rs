//! Chances of offers and Lucky Shops, without a draw.
//!
//! The formulas repeat `docs/internals/08_shop.md`. Tests compare them with the shop simulator,
//! so a rule that changes in only one of them fails.

use super::{LuckyShop, Shop, ShopSetup};
use crate::{ApiError, Product, Request};
use oakentower_catalog::lucky_shops::LOG_SHOP;
use oakentower_catalog::{LuckyShopDef, SHOP_RARITIES};
use oakentower_model::{ProductKind, ProductRef};
use oakentower_shop::shop_odds;
use serde::{Deserialize, Serialize};

const HOARD_SHOP: u8 = 28;
const CROWNFORGE_SHOP: u8 = 18;

/// Presents of the Present encounter with their number of entries, 14 in total.
const PRESENTS: [(&str, f64); 8] = [
    ("green_present", 2.0),
    ("purple_present", 2.0),
    ("blue_present", 1.0),
    ("shiny_present", 2.0),
    ("fragile_present", 2.0),
    ("red_present", 1.0),
    ("leftover_package", 3.0),
    ("special_present", 1.0),
];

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
        let pools = self.pools(setup)?.items;

        let mut offers = Chances::default();
        let mut repeated = Chances::default();
        for (pool, rarity) in pools.iter().zip(odds) {
            let chance = f64::from(rarity) / 100.0;
            let weights = self.weights(setup, pool, chance)?;
            let total: f64 = weights.iter().sum();
            for (item, weight) in pool.iter().zip(weights) {
                offers.add(item, chance * weight / total);
                repeated.add(item, chance / pool.len() as f64);
            }
        }
        // Both encounters replace the rolled item, the present last.
        if setup.modifiers.trick_or_treat {
            let burst = ProductRef::new(ProductKind::Candy, "candy_blueberry_burst");
            offers.replace(1.0 / 11.0, [(burst, 1.0)]);
        }
        if setup.modifiers.presents {
            let presents =
                PRESENTS.map(|(id, n)| (ProductRef::new(ProductKind::Present, id), n / 14.0));
            offers.replace(1.0 / 14.0, presents);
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
        })
    }

    /// Weight of every item in a pool. Packs of owned items are preferred from level 2 on.
    fn weights(
        &self,
        setup: &ShopSetup,
        pool: &[ProductRef],
        rarity_chance: f64,
    ) -> Result<Vec<f64>, ApiError> {
        if setup.level < 2 {
            return Ok(vec![1.0; pool.len()]);
        }
        let mut owned_packs = Vec::new();
        for owned in &setup.owned {
            let packs = self.themed_packs(&ProductRef::item(&owned.item))?;
            owned_packs.push((packs, if owned.star > 0 { 3 } else { 1 }));
        }
        let n = pool.len() as f64;
        let damping = (1.0 - 0.5 * (rarity_chance - 0.4)).clamp(0.7, 1.0);
        pool.iter()
            .map(|item| {
                let units: u32 = self
                    .themed_packs(item)?
                    .iter()
                    .flat_map(|pack| owned_packs.iter().filter(move |(p, _)| p.contains(pack)))
                    .map(|(_, units)| units)
                    .sum();
                let boost = 0.7 * damping * f64::from(units.min(4)) / 4.0;
                let share = ((1.0 + boost) / n).min(0.999);
                Ok(share * (n - 1.0) / (1.0 - share))
            })
            .collect()
    }

    fn themed_packs(&self, item: &ProductRef) -> Result<Vec<&str>, ApiError> {
        let packs = self.product(item)?.packs.iter().map(String::as_str);
        Ok(packs.filter(|pack| *pack != "Neutral").collect())
    }

    fn lucky_chances(&self, setup: &ShopSetup) -> Vec<LuckyChance> {
        let lucky = match setup.credits.lucky {
            0 => f64::from(setup.luck) / 100.0,
            _ => 1.0,
        };
        let shops = &self.catalog.lucky_shops;
        let count = |keep: &dyn Fn(&LuckyShopDef) -> bool| {
            shops.iter().filter(|def| keep(def)).count() as f64
        };
        let chances = shops.iter().map(|def| {
            let mut chance = if setup.day < 8 {
                f64::from(u8::from(def.before_day_8)) / count(&|d| d.before_day_8)
            } else {
                def.group_chance.map_or(0.0, |group| {
                    f64::from(group) / 100.0 / count(&|d| d.group_chance == Some(group))
                })
            };
            // Two later rolls replace the result, the Log shop last.
            if setup.day >= 12 {
                chance = chance * 0.97
                    + if def.number == CROWNFORGE_SHOP {
                        0.03
                    } else {
                        0.0
                    };
            }
            chance = chance * 0.999 + if def.number == LOG_SHOP { 0.001 } else { 0.0 };
            let hoard = setup.credits.dragons_hoard && def.number == HOARD_SHOP;
            LuckyChance {
                shop: def.into(),
                chance: lucky * chance + if hoard { 1.0 - lucky } else { 0.0 },
                chance_if_lucky: chance,
            }
        });
        chances
            .filter(|shop| shop.chance > 0.0 || shop.chance_if_lucky > 0.0)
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
