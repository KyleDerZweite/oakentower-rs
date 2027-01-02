//! Variant and offers of a Lucky Shop.

use crate::error::OWNED_ITEMS;
use crate::offer::{ItemRolls, Offer, create_offer, put_on_sale, roll_one_item, shuffled_last};
use crate::{RerollCredits, ShopCatalog, ShopContext, ShopError, TypeReads};
use oakentower_catalog::LuckyShopDef;
use oakentower_catalog::lucky_shops::{LOG_SHOP, ListDraw, LuckySale, LuckySource, ShopBuild};
use oakentower_model::ProductRef;
use oakentower_rng::{Random, draws};

/// Number of the Dragon's Hoard shop, which only its encounter opens.
pub(crate) const HOARD_SHOP: u8 = 28;
/// First day of the groups. Before it, one list has all allowed variants.
const FIRST_GROUP_DAY: u32 = 8;
/// Chances of the groups in percent, in the order their lists are shuffled.
pub(crate) const GROUPS: [u8; 3] = [40, 35, 25];
const CROWNFORGE_SHOP: u8 = 18;
const CROWNFORGE_DAY: u32 = 12;
const CROWNFORGE_PERCENT: u8 = 3;
/// The Log shop replaces one of this many results.
const LOG_ONE_IN: u16 = 1000;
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
    // All four lists are shuffled on every day.
    let group_lasts = ctx
        .catalog
        .group_variants
        .each_ref()
        .map(|list| shuffle_last_u8(rng, list));
    let early_last = shuffle_last_u8(rng, &ctx.catalog.early_variants);

    let mut roll = draws::int_up_to(rng, 99);
    let picked = if ctx.day < FIRST_GROUP_DAY {
        early_last
    } else {
        // The lowest numbers belong to the last group.
        let hit = GROUPS.iter().rposition(|chance| {
            roll -= i64::from(*chance);
            roll < 0
        });
        group_lasts[hit.unwrap_or(0)]
    };
    let mut variant = picked.unwrap_or(LOG_SHOP);
    if ctx.day >= CROWNFORGE_DAY && draws::int_up_to(rng, 99) < CROWNFORGE_PERCENT.into() {
        variant = CROWNFORGE_SHOP;
    }
    if draws::int_up_to(rng, i64::from(LOG_ONE_IN) - 1) == 0 {
        variant = LOG_SHOP;
    }
    variant
}

fn shuffle_last_u8(rng: &mut impl Random, src: &[u8]) -> Option<u8> {
    let len = src.len();
    if len == 0 {
        return None;
    }
    if len <= 64 {
        let mut buf = [0u8; 64];
        buf[..len].copy_from_slice(src);
        draws::shuffle(rng, &mut buf[..len]);
        Some(buf[len - 1])
    } else {
        let mut buf = src.to_vec();
        draws::shuffle(rng, &mut buf);
        buf.last().copied()
    }
}

/// How likely the next reroll opens a Lucky Shop. Chances go from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LuckyShopChance<'a> {
    pub shop: &'a LuckyShopDef,
    /// With the given Luck and credits.
    pub chance: f64,
    /// Once the reroll is lucky.
    pub chance_if_lucky: f64,
}

/// Chances of all Lucky Shops the next reroll can open. `luck` is in percent.
pub fn lucky_shop_chances<'a>(
    catalog: &'a ShopCatalog,
    day: u32,
    luck: u32,
    credits: &RerollCredits,
) -> Vec<LuckyShopChance<'a>> {
    let lucky = match credits.lucky {
        0 => f64::from(luck.min(100)) / 100.0,
        _ => 1.0,
    };
    let lists: Vec<(f64, &[u8])> = if day < FIRST_GROUP_DAY {
        vec![(1.0, catalog.early_variants.as_slice())]
    } else {
        GROUPS
            .iter()
            .zip(&catalog.group_variants)
            .map(|(chance, list)| (f64::from(*chance) / 100.0, list.as_slice()))
            .collect()
    };
    // A later roll replaces the result with `shop`.
    let replaced = |chance: f64, number: u8, shop: u8, hits: f64, of: f64| {
        chance * ((of - hits) / of) + if number == shop { hits / of } else { 0.0 }
    };
    let chances = catalog.lucky_shops.iter().map(|shop| {
        let number = shop.number;
        let own = lists.iter().filter(|(_, list)| list.contains(&number));
        let mut chance = own.map(|(chance, list)| chance / list.len() as f64).sum();
        if day >= CROWNFORGE_DAY {
            let percent = CROWNFORGE_PERCENT.into();
            chance = replaced(chance, number, CROWNFORGE_SHOP, percent, 100.0);
        }
        chance = replaced(chance, number, LOG_SHOP, 1.0, LOG_ONE_IN.into());
        let hoard = credits.dragons_hoard && number == HOARD_SHOP;
        LuckyShopChance {
            shop,
            chance: lucky * chance + if hoard { 1.0 - lucky } else { 0.0 },
            chance_if_lucky: chance,
        }
    });
    chances
        .filter(|shop| shop.chance > 0.0 || shop.chance_if_lucky > 0.0)
        .collect()
}

/// Source of the products for one shop, resolved once before its first offer.
pub(crate) enum Stock<'a> {
    Regular(ItemRolls),
    Same(ProductRef),
    Lucky(&'a LuckyShopDef),
    Build(Vec<ProductRef>),
    Empty,
}

impl<'a> Stock<'a> {
    fn regular() -> Self {
        Self::Regular(ItemRolls::default())
    }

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
            return Ok(repeated.map_or_else(Self::regular, Self::Same));
        };
        if shop.number == PRESENT_SHOP {
            let item = roll_one_item(rng, ctx, false)?;
            repeated = repeated.map(|_| item);
        }
        let stock = match &shop.source {
            LuckySource::Regular => Self::regular(),
            // No owned copies to sample. Leave free slots empty without
            // drawing ordinary offers, picking another variant or shuffling an empty list.
            LuckySource::OwnedItems if ctx.owned.is_empty() => Self::Empty,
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

    /// Product of the next offer, or `None` when this shop leaves free slots empty.
    fn next_product(
        &mut self,
        rng: &mut impl Random,
        ctx: &ShopContext,
        reads: &mut TypeReads,
    ) -> Result<Option<ProductRef>, ShopError> {
        match self {
            Self::Regular(rolls) => rolls.roll_product(rng, ctx, reads).map(Some),
            Self::Same(product) => Ok(Some(product.clone())),
            Self::Build(entries) => entries
                .pop()
                .map(Some)
                .ok_or(ShopError::EmptyPool("the build")),
            Self::Lucky(shop) => {
                let product = lucky_product(rng, ctx, shop)?;
                if shop.first_offer_only {
                    *self = Self::regular();
                }
                Ok(Some(product))
            }
            Self::Empty => Ok(None),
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
    let (product, pool) = match &shop.source {
        LuckySource::OwnedItems => {
            let owned = ctx.owned.iter().map(|o| ProductRef::item(&o.item));
            let owned: Vec<_> = owned.collect();
            (shuffled_last(rng, &owned).cloned(), OWNED_ITEMS)
        }
        LuckySource::LegendaryItems => {
            let items = &ctx.pools.items[3];
            (shuffled_last(rng, items).cloned(), "Legendary items")
        }
        LuckySource::RandomPotions => return random_potion(rng, ctx),
        LuckySource::PackEssences => {
            let essences = &ctx.pools.essences;
            (shuffled_last(rng, essences).cloned(), "essences")
        }
        LuckySource::Listed { draw, products } => {
            let product = match draw {
                ListDraw::Shuffled => shuffled_last(rng, products),
                ListDraw::Choose => draws::choose(rng, products),
                ListDraw::Single => products.first(),
            };
            (product.cloned(), "the Lucky Shop")
        }
        LuckySource::Regular | LuckySource::OneItem | LuckySource::Builds(_) => {
            unreachable!("resolved before the first offer")
        }
    };
    product.ok_or(ShopError::EmptyPool(pool))
}

pub(crate) fn random_potion(
    rng: &mut impl Random,
    ctx: &ShopContext,
) -> Result<ProductRef, ShopError> {
    if draws::int_range(rng, 1, 500) == 500 {
        return Ok(ProductRef::potion("crownforge_brew"));
    }
    let pools = &ctx.catalog.pools;
    let list = match draws::int_up_to(rng, 99) {
        0..50 => &pools.vials,
        50..80 => &pools.regular_potions,
        80..95 => match draws::single_word_below(rng, 2) {
            0 => &pools.lesser_potions,
            _ if ctx.pools.essences.is_empty() => return Ok(ProductRef::potion("gold_vial")),
            _ => &ctx.pools.essences,
        },
        _ => &pools.major_potions,
    };
    shuffled_last(rng, list)
        .cloned()
        .ok_or(ShopError::EmptyPool("potions"))
}

/// Fills the free places of the shop, given by their index, appending directly into `out`.
pub(crate) fn create_offers(
    rng: &mut impl Random,
    ctx: &ShopContext,
    reads: &mut TypeReads,
    mut stock: Stock,
    free: impl Iterator<Item = usize>,
    flash_sale: bool,
    out: &mut Vec<Offer>,
) -> Result<(), ShopError> {
    for index in free {
        let Some(product) = stock.next_product(rng, ctx, reads)? else {
            break;
        };
        let offer = create_offer(rng, ctx, index, product, flash_sale)?;
        out.push(offer);
    }
    Ok(())
}

/// Applies the sale to all offers, and the copies and the stat bonus to those after the `kept` ones.
pub(crate) fn apply_effects(
    rng: &mut impl Random,
    shop: &LuckyShopDef,
    offers: &mut [Offer],
    kept: usize,
) {
    match shop.sale {
        Some(LuckySale::AllHalfPrice) => offers.iter_mut().for_each(put_on_sale),
        Some(LuckySale::ThreeFree) => {
            let len = offers.len();
            if len <= 8 {
                let mut order = [0usize; 8];
                for (i, slot) in order[..len].iter_mut().enumerate() {
                    *slot = i;
                }
                draws::shuffle(rng, &mut order[..len]);
                for &index in order[..len].iter().rev().take(3) {
                    offers[index].on_sale = true;
                    offers[index].price = 0.0;
                }
            } else {
                let mut order: Vec<usize> = (0..len).collect();
                draws::shuffle(rng, &mut order);
                for index in order.into_iter().rev().take(3) {
                    offers[index].on_sale = true;
                    offers[index].price = 0.0;
                }
            }
        }
        None => {}
    }
    for offer in &mut offers[kept..] {
        offer.copies = shop.copies;
        offer.bonus.clone_from(&shop.bonus);
    }
}
