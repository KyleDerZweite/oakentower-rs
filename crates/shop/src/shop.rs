use crate::lucky::{Stock, create_offers};
use crate::offer::{create_offer, roll_one_item};
use crate::{Offer, ShopContext, ShopError, ShopModifiers, TypeReads};
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::Random;

const BASE_REROLL_PRICE: f64 = 3.0;
/// Shops of day 3 that Mass Production fills with one item.
const MASS_PRODUCTION_SHOPS: u32 = 3;

/// The shop of one day.
#[derive(Debug, Clone, PartialEq)]
pub struct Shop {
    /// Offers that are still for sale, oldest first.
    pub(crate) offers: Vec<Offer>,
    /// Frozen products in the order they were frozen.
    pub(crate) frozen: Vec<ProductRef>,
    pub(crate) reroll_price: f64,
    pub(crate) rerolls: u32,
    pub(crate) paid_rerolls: u32,
}

impl Shop {
    /// Opens the free shop at the start of a day.
    ///
    /// It neither rolls Luck nor uses up a guaranteed Lucky Reroll. Pass the result
    /// of [`Shop::frozen`] of the day before as `frozen`.
    pub fn open_day(
        rng: &mut impl Random,
        ctx: &ShopContext,
        reads: &mut TypeReads,
        mut frozen: Vec<ProductRef>,
    ) -> Result<Self, ShopError> {
        let mut shop = Self::empty(&ctx.modifiers);
        let flash_sale = ctx.modifiers.flash_sale;
        let repeated = if shop.repeats_one_item(ctx) {
            // The repeated item also takes the places of frozen offers.
            frozen.clear();
            Some(roll_one_item(rng, ctx, true)?)
        } else {
            None
        };

        // The product frozen last comes first.
        let returning = frozen.into_iter().rev().take(ctx.shop_size());
        for (index, product) in returning.enumerate() {
            let offer = create_offer(rng, ctx, index, product, flash_sale)?;
            shop.offers.push(offer);
        }
        let stock = Stock::prepare(rng, ctx, None, repeated)?;
        let rest = shop.offers.len()..ctx.shop_size();
        create_offers(rng, ctx, reads, stock, rest, flash_sale, &mut shop.offers)?;
        Ok(shop)
    }

    /// The shop of a new day before its first offer.
    pub(crate) fn empty(modifiers: &ShopModifiers) -> Self {
        let cheaper = f64::from(u8::from(modifiers.cheaper_rerolls));
        let capacity = if modifiers.eight_offers { 8 } else { 7 };
        Self {
            offers: Vec::with_capacity(capacity),
            frozen: Vec::new(),
            reroll_price: BASE_REROLL_PRICE - cheaper,
            rerolls: 0,
            paid_rerolls: 0,
        }
    }

    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    /// Frozen products, to be passed to the next [`Shop::open_day`].
    pub fn frozen(&self) -> &[ProductRef] {
        &self.frozen
    }

    /// Freezes an offer or releases it. Returns `false` if the offer is gone.
    pub fn set_frozen(&mut self, index: usize, frozen: bool) -> bool {
        let Some(offer) = self.offers.iter_mut().find(|o| o.index == index) else {
            return false;
        };
        if offer.frozen != frozen {
            offer.frozen = frozen;
            let product = offer.product.clone();
            if frozen {
                self.frozen.push(product);
            } else {
                self.release(&product);
            }
        }
        true
    }

    /// Takes an offer out of the shop. Its `price` is what the player pays.
    ///
    /// While any offer is frozen, buying a potion or candy makes all remaining
    /// offers return on the next day. The game does this without freezing them.
    pub fn buy(&mut self, index: usize) -> Option<Offer> {
        let place = self.offers.iter().position(|o| o.index == index)?;
        let offer = self.offers.remove(place);
        let potion = matches!(offer.product.kind, ProductKind::Potion | ProductKind::Candy);
        if potion && !self.frozen.is_empty() {
            self.frozen = self.offers.iter().map(|o| o.product.clone()).collect();
        } else if offer.frozen {
            self.release(&offer.product);
        }
        Some(offer)
    }

    /// Row and column on the screen of the offer with this index.
    ///
    /// The game places the leftmost offer of a row of four last.
    pub fn screen_position(index: usize, shop_size: usize) -> (usize, usize) {
        let (row, place) = (index / 4, index % 4);
        let four_wide = row == 0 || shop_size == 8;
        (row, if four_wide { (place + 1) % 4 } else { place })
    }

    fn release(&mut self, product: &ProductRef) {
        if let Some(place) = self.frozen.iter().position(|p| p == product) {
            self.frozen.remove(place);
        }
    }

    pub(crate) fn repeats_one_item(&self, ctx: &ShopContext) -> bool {
        ctx.modifiers.mass_production && ctx.day == 3 && self.rerolls < MASS_PRODUCTION_SHOPS
    }

    /// Removes the offers a reroll replaces. Only Deep Freeze keeps frozen ones.
    pub(crate) fn clear_for_reroll(&mut self, deep_freeze: bool) {
        if deep_freeze {
            self.offers.retain(|offer| offer.frozen);
            self.frozen.clear();
            self.frozen
                .extend(self.offers.iter().map(|o| o.product.clone()));
        } else {
            self.offers.clear();
            self.frozen.clear();
        }
    }

    pub(crate) fn free_places(&self, ctx: &ShopContext) -> ([usize; 8], usize) {
        let mut places = [0; 8];
        let mut len = 0;
        for index in 0..ctx.shop_size() {
            if self.offers.iter().all(|offer| offer.index != index) {
                places[len] = index;
                len += 1;
            }
        }
        (places, len)
    }
}
