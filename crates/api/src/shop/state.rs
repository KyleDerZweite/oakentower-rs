//! Setup and saved state of a shop, and the checks for both.

use super::Shop;
use crate::error::{MAX_AMOUNT, in_range};
use crate::pools::{check_packs, known, unknown_product};
use crate::{ApiError, ErrorCode, ItemCopies, ModuleState, Product};
use oakentower_catalog::{ProductDef, TypedProductCatalog, lucky_shops::LuckyBonus};
use oakentower_model::ProductRef;
use oakentower_shop::{RerollCredits, Shop as Simulator, ShopModifiers, ShopSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_OFFERS: u8 = 8;

/// Everything outside the shop that decides what it offers and costs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopSetup {
    pub level: u16,
    pub day: u16,
    /// Slugs of the active packs. Must contain at least one pack; their order does not matter.
    ///
    /// In the game, selecting fewer than eight packs (or none) fills up to eight random packs.
    /// Passing 1 to 7 packs simulates a hypothetical pool rather than a real run; call
    /// [`Shop::fill_packs`] first to match the in-game 8-pack minimum.
    pub packs: Vec<String>,
    #[serde(default)]
    pub duos: bool,
    #[serde(default)]
    pub extra_copies: Vec<ItemCopies>,
    /// Chance of a Lucky Reroll in percent.
    #[serde(default)]
    pub luck: u8,
    #[serde(default)]
    pub credits: Credits,
    #[serde(default)]
    pub modifiers: Modifiers,
    /// Items in the tower and the pouch. Bought items join them without merging.
    #[serde(default)]
    pub owned: Vec<OwnedItem>,
    /// Without it, everything can be bought.
    #[serde(default)]
    pub gold: Option<f64>,
}

impl ShopSetup {
    pub(crate) fn shop_size(&self) -> usize {
        if self.modifiers.eight_offers { 8 } else { 7 }
    }
}

/// Rerolls with a bonus. Every reroll uses them up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Credits {
    pub free: u32,
    pub half_price: u32,
    pub lucky: u32,
    /// The next reroll that is not lucky opens the Dragon's Hoard.
    pub dragons_hoard: bool,
}

impl From<&Credits> for RerollCredits {
    fn from(credits: &Credits) -> Self {
        Self {
            free: credits.free,
            half_price: credits.half_price,
            lucky: credits.lucky,
            dragons_hoard: credits.dragons_hoard,
        }
    }
}

impl From<RerollCredits> for Credits {
    fn from(credits: RerollCredits) -> Self {
        Self {
            free: credits.free,
            half_price: credits.half_price,
            lucky: credits.lucky,
            dragons_hoard: credits.dragons_hoard,
        }
    }
}

/// Perk, contract and encounter effects on the offers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Modifiers {
    /// Stock perk: eight offers instead of seven.
    pub eight_offers: bool,
    /// Mass Production perk: the first three shops of day 3 repeat one item.
    pub mass_production: bool,
    /// Flash Sale perk: the first shop of a day is on sale. A reroll turns it off. The perk turns
    /// it on for days 3, 8 and 11.
    pub flash_sale: bool,
    /// Salesman contract: every offer is on sale with a chance of 1 in 4.
    pub salesman: bool,
    /// Discount License contract: rerolls cost 1 gold less immediately.
    pub cheaper_rerolls: bool,
    /// Deep Freeze encounter: rerolls keep frozen offers.
    pub deep_freeze: bool,
    /// The player turned flashing effects off. This only matters to repeat a recorded shop.
    pub flashes_off: bool,
    /// Trick or Treat encounter: an offer becomes a Blueberry Burst with a chance of 1 in 11.
    pub trick_or_treat: bool,
    /// Present encounter: an offer becomes a present with a chance of 1 in 14.
    pub presents: bool,
}

impl From<&Modifiers> for ShopModifiers {
    fn from(modifiers: &Modifiers) -> Self {
        Self {
            eight_offers: modifiers.eight_offers,
            mass_production: modifiers.mass_production,
            flash_sale: modifiers.flash_sale,
            salesman: modifiers.salesman,
            cheaper_rerolls: modifiers.cheaper_rerolls,
            deep_freeze: modifiers.deep_freeze,
            flashes_off: modifiers.flashes_off,
            trick_or_treat: modifiers.trick_or_treat,
            presents: modifiers.presents,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnedItem {
    pub item: String,
    #[serde(default)]
    pub star: u8,
}

impl From<&OwnedItem> for oakentower_shop::OwnedItem {
    fn from(owned: &OwnedItem) -> Self {
        Self {
            item: owned.item.clone(),
            star: owned.star,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopState {
    /// Can be changed between two actions, e.g. after a level.
    pub setup: ShopSetup,
    pub shop: ShopStock,
    /// Items this game session has looked up. `null` if it knows all of them.
    pub known_items: Option<BTreeSet<String>>,
}

impl ModuleState for ShopState {
    const MODULE: &'static str = "shop";
    const SCHEMA: u32 = 1;
}

/// The shop of the current day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopStock {
    /// Offers that are still for sale.
    pub offers: Vec<Offer>,
    /// Products that return on the next day, in the order they were frozen.
    pub frozen: Vec<Product>,
    /// Price of a reroll without credits.
    pub reroll_price: f64,
    /// Rerolls of the day.
    pub rerolls: u32,
    pub paid_rerolls: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    /// Place in the order the game creates the offers, from 0.
    pub index: u8,
    pub product: Product,
    pub star: u8,
    /// Copies the player gets for one `price`.
    pub copies: u8,
    pub price: f64,
    pub on_sale: bool,
    pub frozen: bool,
    /// Extra stat from a Lucky Shop.
    pub bonus: Option<Bonus>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bonus {
    pub stat: String,
    pub amount: f64,
}

impl From<&oakentower_shop::Offer> for Offer {
    fn from(offer: &oakentower_shop::Offer) -> Self {
        Self {
            index: offer.index as u8,
            product: (&offer.product).into(),
            star: offer.star,
            copies: offer.copies,
            price: offer.price,
            on_sale: offer.on_sale,
            frozen: offer.frozen,
            bonus: offer.bonus.as_ref().map(|bonus| Bonus {
                stat: bonus.stat.clone(),
                amount: bonus.amount,
            }),
        }
    }
}

impl From<&Offer> for oakentower_shop::Offer {
    fn from(offer: &Offer) -> Self {
        Self {
            index: offer.index.into(),
            product: (&offer.product).into(),
            star: offer.star,
            copies: offer.copies,
            price: offer.price,
            on_sale: offer.on_sale,
            frozen: offer.frozen,
            bonus: offer.bonus.as_ref().map(|bonus| LuckyBonus {
                stat: bonus.stat.clone(),
                amount: bonus.amount,
            }),
        }
    }
}

impl ShopStock {
    pub(crate) fn of(shop: &Simulator) -> Self {
        let shop = shop.snapshot();
        Self {
            offers: shop.offers.iter().map(Offer::from).collect(),
            frozen: shop.frozen.iter().map(Product::from).collect(),
            reroll_price: shop.reroll_price,
            rerolls: shop.rerolls,
            paid_rerolls: shop.paid_rerolls,
        }
    }

    pub(crate) fn restore(&self) -> ShopSnapshot {
        ShopSnapshot {
            offers: self.offers.iter().map(Into::into).collect(),
            frozen: self.frozen.iter().map(ProductRef::from).collect(),
            reroll_price: self.reroll_price,
            rerolls: self.rerolls,
            paid_rerolls: self.paid_rerolls,
        }
    }
}

impl Shop {
    pub(super) fn product(&self, product: &ProductRef) -> Result<&ProductDef, ApiError> {
        self.catalog
            .products
            .get(product)
            .ok_or_else(|| unknown_product(product))
    }

    pub(super) fn check_setup(&self, setup: &ShopSetup) -> Result<(), ApiError> {
        in_range("level", setup.level, 1, 1000)?;
        in_range("day", setup.day, 1, 1000)?;
        in_range("luck", setup.luck, 0, 100)?;
        check_packs(&self.catalog.pools, &setup.packs)?;
        in_range(
            "number of packs",
            setup.packs.len(),
            1,
            self.catalog.pools.packs.len(),
        )?;
        let credits = &setup.credits;
        for count in [credits.free, credits.half_price, credits.lucky] {
            in_range("number of reroll credits", count, 0, MAX_AMOUNT)?;
        }
        if let Some(gold) = setup.gold {
            in_range("gold", gold, 0.0, MAX_AMOUNT.into())?;
        }
        in_range("number of owned items", setup.owned.len(), 0, 1000)?;
        for owned in &setup.owned {
            in_range("star", owned.star, 0, 3)?;
            self.product(&ProductRef::item(&owned.item))?;
        }
        Ok(())
    }

    pub(super) fn check_state(&self, state: &ShopState) -> Result<(), ApiError> {
        self.check_setup(&state.setup)?;
        let products = &self.catalog.products;
        state.shop.check(products)?;
        check_known_items(state.known_items.as_ref(), products)
    }
}

impl ShopStock {
    pub(crate) fn check(&self, products: &TypedProductCatalog) -> Result<(), ApiError> {
        in_range("reroll_price", self.reroll_price, 0.0, MAX_AMOUNT.into())?;
        in_range("rerolls", self.rerolls, 0, MAX_AMOUNT)?;
        in_range("paid_rerolls", self.paid_rerolls, 0, self.rerolls)?;
        check_frozen(&self.frozen, products)?;
        check_offers(&self.offers, products)
    }
}

pub(super) fn check_frozen(
    frozen: &[Product],
    products: &TypedProductCatalog,
) -> Result<(), ApiError> {
    in_range("number of frozen products", frozen.len(), 0, 8)?;
    let mut frozen = frozen.iter();
    frozen.try_for_each(|product| known(product, products).map(drop))
}

fn check_offers(offers: &[Offer], products: &TypedProductCatalog) -> Result<(), ApiError> {
    let mut places = BTreeSet::new();
    for offer in offers {
        in_range("index", offer.index, 0, MAX_OFFERS - 1)?;
        in_range("star", offer.star, 0, 3)?;
        in_range("copies", offer.copies, 1, 3)?;
        in_range("price", offer.price, 0.0, MAX_AMOUNT.into())?;
        known(&offer.product, products)?;
        if !places.insert(offer.index) {
            return Err(ApiError::new(
                ErrorCode::InvalidState,
                format!("two offers have the index {}", offer.index),
            ));
        }
    }
    Ok(())
}

fn check_known_items(
    items: Option<&BTreeSet<String>>,
    products: &TypedProductCatalog,
) -> Result<(), ApiError> {
    for item in items.into_iter().flatten() {
        let item = ProductRef::item(item);
        if products.get(&item).is_none() {
            return Err(unknown_product(&item));
        }
    }
    Ok(())
}
