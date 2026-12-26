//! Saved state of a run and its checks.

use crate::error::{in_range, invalid_state};
use crate::player::{Phase, Player};
use crate::pools::known;
use crate::shop::{Offer, ShopStock, check_frozen, check_known_items, check_offers};
use crate::{ApiError, ModuleState, Product};
use oakentower_run::{GameRules, Run as Simulator};
use oakentower_shop::{PotionShop, Shop, TypeReads};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A run between two actions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunState {
    pub phase: Phase,
    pub player: Player,
    /// Today's shop, the same type as in [`ShopState`](crate::shop::ShopState). `null` before it
    /// opens and after the player left it.
    pub shop: Option<ShopStock>,
    /// The potion shop while the player is in it.
    pub potion_shop: Option<PotionStock>,
    /// Products that return with the next shop. With an open shop, they are in `shop`.
    pub frozen: Vec<Product>,
    /// Items this game session has looked up. `null` if it knows all of them.
    pub known_items: Option<BTreeSet<String>>,
    /// The next reroll that is not lucky opens the Dragon's Hoard.
    pub hoard_ready: bool,
    /// The player turned flashing effects off. This only matters to repeat a recorded run.
    pub flashes_off: bool,
}

impl ModuleState for RunState {
    const MODULE: &'static str = "run";
    const SCHEMA: u32 = 1;
}

/// The potion shop of Granny's encounter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PotionStock {
    /// Potions that are left.
    pub offers: Vec<Offer>,
    /// The player gets one potion for free, then the shop closes.
    pub steal: bool,
}

impl RunState {
    pub(super) fn of(run: &Simulator, rules: &GameRules) -> Self {
        Self {
            phase: (&run.state.phase).into(),
            player: Player::of(&run.state, &rules.environment),
            shop: run.shop.as_ref().map(ShopStock::of),
            potion_shop: run.potion_shop.as_ref().map(|shop| PotionStock {
                offers: shop.offers().iter().map(Offer::from).collect(),
                steal: shop.stealing(),
            }),
            frozen: run.frozen.iter().map(Product::from).collect(),
            known_items: run.reads.known().cloned(),
            hoard_ready: run.hoard_ready,
            flashes_off: run.flashes_off,
        }
    }

    /// Checks everything and builds the run the simulator works with.
    pub(super) fn restore(&self, rules: &GameRules) -> Result<Simulator, ApiError> {
        let products = &rules.shop.products;
        let state = self.player.state(&self.phase, &rules.environment)?;
        if self.shop.is_some() && self.phase != (Phase::Shop {}) {
            return Err(invalid_state("a shop is only open in the phase 'shop'"));
        }
        if let Some(shop) = &self.shop {
            shop.check(products)?;
            check_whole(shop.reroll_price)?;
            check_prices(&shop.offers)?;
        }
        let potion_shop = self.potion_shop.as_ref().map(|shop| {
            in_range("number of potions", shop.offers.len(), 1, 7)?;
            check_offers(&shop.offers, products)?;
            check_prices(&shop.offers)?;
            let offers = shop.offers.iter().map(Into::into).collect();
            Ok::<_, ApiError>(PotionShop::restore(offers, shop.steal))
        });
        check_frozen(&self.frozen, products)?;
        check_known_items(self.known_items.as_ref(), products)?;
        let frozen = self.frozen.iter().map(|product| known(product, products));
        Ok(Simulator {
            state,
            shop: self.shop.as_ref().map(|shop| Shop::restore(shop.restore())),
            potion_shop: potion_shop.transpose()?,
            frozen: frozen.collect::<Result<_, _>>()?,
            reads: TypeReads::restore(self.known_items.clone()),
            hoard_ready: self.hoard_ready,
            flashes_off: self.flashes_off,
        })
    }
}

fn check_prices(offers: &[Offer]) -> Result<(), ApiError> {
    offers.iter().try_for_each(|offer| check_whole(offer.price))
}

/// A run counts gold in whole numbers.
pub(super) fn check_whole(gold: f64) -> Result<(), ApiError> {
    if gold.fract() == 0.0 {
        return Ok(());
    }
    Err(invalid_state(format!(
        "gold and prices of a run are whole numbers, got {gold}"
    )))
}
