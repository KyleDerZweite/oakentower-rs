//! Variant and offers of a Lucky Shop.

use crate::offer::{Offer, create_offer, put_on_sale, roll_one_item, roll_product};
use crate::{ShopContext, ShopError, TypeReads};
use oakentower_catalog::LuckyShopDef;
use oakentower_catalog::lucky_shops::{LOG_SHOP, ListDraw, LuckySale, LuckySource, ShopBuild};
use oakentower_model::ProductRef;
use oakentower_rng::{Random, draws};

const CROWNFORGE_SHOP: u8 = 18;
/// Draws one item like the one-item shop although its offers are presents.
const PRESENT_SHOP: u8 = 20;
/// Draw a Forged Blade before they replace it with their own item.
const REPLACED_BLADE_SHOPS: [u8; 2] = [21, 34];

/// Picks the variant after a successful Luck roll.
///
/// Before day 8 all allowed variants are equally likely. Later one of three groups
/// is rolled and all variants of the group are equally likely. From day 12 on, the
/// Crownforge Brew shop replaces the result with a chance of 3 percent. On every
/// day, the Log shop replaces the result with a chance of 1 in 1000.
pub(crate) fn roll_variant(rng: &mut impl Random, ctx: &ShopContext) -> u8 {
    let group = |chance| variants(ctx, |shop| shop.group_chance == Some(chance));
    let mut lists = [
        group(40),
        group(35),
        group(25),
        variants(ctx, |shop| shop.before_day_8),
    ];
    // All four lists are shuffled on every day.
    for list in &mut lists {
        draws::shuffle(rng, list);
    }
    let roll = draws::int_up_to(rng, 99);
    let list = match (ctx.day, roll) {
        (..8, _) => 3,
        (_, ..25) => 2,
        (_, ..60) => 1,
        _ => 0,
    };
    let mut variant = lists[list].last().copied().unwrap_or(LOG_SHOP);
    if ctx.day >= 12 && draws::int_up_to(rng, 99) < 3 {
        variant = CROWNFORGE_SHOP;
    }
    if draws::int_up_to(rng, 999) == 0 {
        variant = LOG_SHOP;
    }
    variant
}

fn variants(ctx: &ShopContext, keep: impl Fn(&LuckyShopDef) -> bool) -> Vec<u8> {
    let shops = ctx.catalog.lucky_shops.iter();
    shops.filter(|s| keep(s)).map(|s| s.number).collect()
}

/// Source of the products for one shop, resolved once before its first offer.
pub(crate) enum Stock<'a> {
    Regular,
    Same(ProductRef),
    Lucky(&'a LuckyShopDef),
    Build(Vec<ProductRef>),
}

impl<'a> Stock<'a> {
    /// Resolves the draws that happen before the offers.
    ///
    /// `repeated` is the item of Mass Production. Only the Lucky Shops 2 to 5 win over it.
    pub(crate) fn prepare(
        rng: &mut impl Random,
        ctx: &ShopContext<'a>,
        shop: Option<&'a LuckyShopDef>,
        mut repeated: Option<ProductRef>,
    ) -> Result<Self, ShopError> {
        let Some(shop) = shop else {
            return Ok(repeated.map_or(Self::Regular, Self::Same));
        };
        if shop.star > 0 {
            return Err(ShopError::UnknownRule("prices of the 1-Star shop"));
        }
        if shop.number == PRESENT_SHOP {
            let item = roll_one_item(rng, ctx, false)?;
            repeated = repeated.map(|_| item);
        }
        let stock = match &shop.source {
            LuckySource::Regular => Self::Regular,
            LuckySource::OneItem => Self::Same(roll_one_item(rng, ctx, false)?),
            LuckySource::Builds(builds) => {
                Self::Build(resolve_build(rng, builds, ctx.modifiers.eight_offers)?)
            }
            _ => Self::Lucky(shop),
        };
        Ok(match repeated {
            Some(item) if !(2..=5).contains(&shop.number) => Self::Same(item),
            _ => stock,
        })
    }

    /// Product of the next offer.
    pub(crate) fn next_product(
        &mut self,
        rng: &mut impl Random,
        ctx: &ShopContext,
        reads: &mut TypeReads,
    ) -> Result<ProductRef, ShopError> {
        match self {
            Self::Regular => roll_product(rng, ctx, reads),
            Self::Same(product) => Ok(product.clone()),
            Self::Build(entries) => entries.pop().ok_or(ShopError::EmptyPool("the build")),
            Self::Lucky(shop) => {
                let product = lucky_product(rng, ctx, shop)?;
                if shop.first_offer_only {
                    *self = Self::Regular;
                }
                Ok(product)
            }
        }
    }
}

fn resolve_build(
    rng: &mut impl Random,
    builds: &[ShopBuild],
    eight_offers: bool,
) -> Result<Vec<ProductRef>, ShopError> {
    let build = match builds {
        [only] => only,
        _ => &builds[draws::int_range(rng, 1, builds.len() as i64) as usize - 1],
    };
    let eighth = eight_offers.then_some(&build.eighth_entry);
    build
        .entries
        .iter()
        .chain(eighth)
        .map(|entry| match entry.0.as_slice() {
            [only] => Ok(only.clone()),
            products => draws::choose(rng, products)
                .cloned()
                .ok_or(ShopError::EmptyPool("the build")),
        })
        .collect()
}

fn lucky_product(
    rng: &mut impl Random,
    ctx: &ShopContext,
    shop: &LuckyShopDef,
) -> Result<ProductRef, ShopError> {
    if REPLACED_BLADE_SHOPS.contains(&shop.number) {
        rng.next_u32();
    }
    let items = |slugs: &[String]| slugs.iter().map(ProductRef::item).collect::<Vec<_>>();
    match &shop.source {
        LuckySource::OwnedItems => {
            let owned = ctx.owned.iter().map(|o| ProductRef::item(&o.item));
            shuffled_last(rng, owned.collect(), "owned items")
        }
        LuckySource::LegendaryItems => {
            shuffled_last(rng, items(&ctx.pools.items[3]), "Legendary items")
        }
        LuckySource::RandomPotions => random_potion(rng, ctx),
        LuckySource::PackEssences => shuffled_last(rng, ctx.pools.essences.clone(), "essences"),
        LuckySource::Listed { draw, products } => match draw {
            ListDraw::Shuffled => shuffled_last(rng, products.clone(), "the Lucky Shop"),
            ListDraw::Choose => draws::choose(rng, products)
                .cloned()
                .ok_or(ShopError::EmptyPool("the Lucky Shop")),
            ListDraw::Single => products
                .first()
                .cloned()
                .ok_or(ShopError::EmptyPool("the Lucky Shop")),
        },
        LuckySource::Regular | LuckySource::OneItem | LuckySource::Builds(_) => {
            unreachable!("resolved before the first offer")
        }
    }
}

fn shuffled_last(
    rng: &mut impl Random,
    mut products: Vec<ProductRef>,
    pool: &'static str,
) -> Result<ProductRef, ShopError> {
    draws::shuffle(rng, &mut products);
    products.pop().ok_or(ShopError::EmptyPool(pool))
}

fn random_potion(rng: &mut impl Random, ctx: &ShopContext) -> Result<ProductRef, ShopError> {
    if draws::int_range(rng, 1, 500) == 500 {
        return Ok(ProductRef::potion("crownforge_brew"));
    }
    let pools = &ctx.catalog.pools;
    let list = match draws::int_up_to(rng, 99) {
        ..50 => &pools.vials,
        ..80 => &pools.regular_potions,
        ..95 if draws::single_word_below(rng, 2) == 0 => &pools.lesser_potions,
        ..95 => &ctx.pools.essences,
        _ => &pools.major_potions,
    };
    shuffled_last(rng, list.clone(), "potions")
}

/// Fills the free places of the shop, given by their index.
pub(crate) fn create_offers(
    rng: &mut impl Random,
    ctx: &ShopContext,
    reads: &mut TypeReads,
    mut stock: Stock,
    free: impl Iterator<Item = usize>,
    flash_sale: bool,
) -> Result<Vec<Offer>, ShopError> {
    free.map(|index| {
        let product = stock.next_product(rng, ctx, reads)?;
        create_offer(rng, ctx, index, product, flash_sale)
    })
    .collect()
}

/// Applies the sale to all offers and the stat bonus to those after the `kept` ones.
pub(crate) fn apply_effects(
    rng: &mut impl Random,
    shop: &LuckyShopDef,
    offers: &mut [Offer],
    kept: usize,
) {
    match shop.sale {
        Some(LuckySale::AllHalfPrice) => offers.iter_mut().for_each(put_on_sale),
        Some(LuckySale::ThreeFree) => {
            let mut order: Vec<usize> = (0..offers.len()).collect();
            draws::shuffle(rng, &mut order);
            for index in order.into_iter().rev().take(3) {
                offers[index].on_sale = true;
                offers[index].price = 0.0;
            }
        }
        None => {}
    }
    for offer in &mut offers[kept..] {
        offer.bonus.clone_from(&shop.bonus);
    }
}
