use crate::{RunPools, ShopCatalog, ShopError, TypeReads, shop_odds};
use oakentower_catalog::lucky_shops::LuckyBonus;
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::{Random, draws};

/// Presents of the Present encounter. A repeated one is more likely.
pub const PRESENTS: [&str; 14] = [
    "green_present",
    "green_present",
    "purple_present",
    "purple_present",
    "blue_present",
    "shiny_present",
    "shiny_present",
    "fragile_present",
    "fragile_present",
    "red_present",
    "leftover_package",
    "leftover_package",
    "leftover_package",
    "special_present",
];
/// The Present encounter replaces one of this many offers.
pub const PRESENT_ONE_IN: u8 = 14;
/// The candy of the Trick or Treat encounter.
pub const TREAT: &str = "candy_blueberry_burst";
/// The Trick or Treat encounter replaces one of this many offers.
pub const TREAT_ONE_IN: u8 = 11;

/// One offer of the shop.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    /// Place in the order the game creates the offers. See [`crate::Shop::screen_position`].
    pub index: usize,
    pub product: ProductRef,
    pub star: u8,
    /// Copies the player gets for one `price`. Three of them merge into an item with 1 star.
    pub copies: u8,
    pub price: f64,
    pub on_sale: bool,
    pub frozen: bool,
    /// Extra stat from a Lucky Shop.
    pub bonus: Option<LuckyBonus>,
}

/// An item in the tower or the pouch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedItem {
    pub item: String,
    pub star: u8,
}

/// Perk, contract and encounter effects on the offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShopModifiers {
    /// Stock perk: eight offers instead of seven.
    pub eight_offers: bool,
    /// Mass Production perk: the first three shops of day 3 repeat one item.
    pub mass_production: bool,
    /// Flash Sale perk: the shop opens on sale. Set it from days 3, 8 and 11 until any reroll.
    pub flash_sale: bool,
    /// Salesman contract: every offer is on sale with a chance of 1 in 4.
    pub salesman: bool,
    /// Discount License contract: rerolls start 1 gold cheaper.
    pub cheaper_rerolls: bool,
    /// Deep Freeze encounter: rerolls keep frozen offers.
    pub deep_freeze: bool,
    /// The player turned flashing effects off, which skips one random draw of a Lucky Shop.
    pub flashes_off: bool,
    /// Trick or Treat encounter: an offer becomes a Blueberry Burst with a chance of 1 in 11.
    pub trick_or_treat: bool,
    /// Present encounter: an offer becomes a present with a chance of 1 in 14.
    pub presents: bool,
}

/// First level at which the shop prefers packs of owned items.
const PREFERENCE_LEVEL: i32 = 2;

/// Everything outside the shop that decides what it offers.
#[derive(Debug, Clone, Copy)]
pub struct ShopContext<'a> {
    pub catalog: &'a ShopCatalog,
    pub pools: &'a RunPools,
    pub level: i32,
    pub day: u32,
    /// All items in the tower and the pouch.
    pub owned: &'a [OwnedItem],
    pub modifiers: ShopModifiers,
}

impl ShopContext<'_> {
    /// Weights of the items of a pool in an ordinary offer, by their place in the pool.
    ///
    /// From level 2 on, items of packs the player owns items of weigh more.
    pub fn item_weights(&self, rarity: usize) -> Result<Vec<f64>, ShopError> {
        if self.level < PREFERENCE_LEVEL {
            return Ok(vec![1.0; self.pools.items[rarity].len()]);
        }
        item_weights(self, rarity)
    }

    pub(crate) fn shop_size(&self) -> usize {
        if self.modifiers.eight_offers { 8 } else { 7 }
    }

    /// Owned items of a pack. An item with stars counts three times.
    #[cfg(test)]
    pub(crate) fn owned_of_pack(&self, pack: &str) -> Result<u32, ShopError> {
        let pack_id = self.catalog.pack_id(pack);
        let mut units = 0;
        for owned in self.owned {
            let indices = self.catalog.item_pack_indices(&owned.item)?;
            if let Some(id) = pack_id
                && indices.contains(&id)
            {
                units += if owned.star > 0 { 3 } else { 1 };
            }
        }
        Ok(units)
    }
}

/// Shuffles the places `0..len` into `order`, like the game shuffles a list of that length.
pub(crate) fn shuffle_places(rng: &mut impl Random, order: &mut Vec<u16>, len: usize) {
    order.clear();
    order.extend(0..len as u16);
    draws::shuffle(rng, order);
}

/// Last product of the shuffled list.
pub(crate) fn shuffled_last<'a>(
    rng: &mut impl Random,
    products: &'a [ProductRef],
) -> Option<&'a ProductRef> {
    let len = products.len();
    if len == 0 {
        return None;
    }
    if len <= 64 {
        let mut order = [0u16; 64];
        for (i, slot) in order[..len].iter_mut().enumerate() {
            *slot = i as u16;
        }
        draws::shuffle(rng, &mut order[..len]);
        Some(&products[usize::from(order[len - 1])])
    } else {
        let mut order = Vec::with_capacity(len);
        shuffle_places(rng, &mut order, len);
        order.last().map(|place| &products[usize::from(*place)])
    }
}

pub(crate) fn roll_rarity(rng: &mut impl Random, level: i32) -> usize {
    let mut roll = draws::int_range(rng, 1, 100);
    for (rarity, chance) in shop_odds(level).into_iter().enumerate() {
        if roll <= i64::from(chance) {
            return rarity;
        }
        roll -= i64::from(chance);
    }
    3
}

/// Item rolls of the ordinary offers of one [`ShopContext`].
#[derive(Default)]
pub(crate) struct ItemRolls {
    /// Weight of every item by its place in the pool, filled when the rarity is first rolled.
    weights: [Option<Vec<f64>>; 4],
    orders: [Vec<u16>; 4],
}

impl ItemRolls {
    /// Rolls the product of an ordinary offer.
    pub(crate) fn roll_product(
        &mut self,
        rng: &mut impl Random,
        ctx: &ShopContext,
        reads: &mut TypeReads,
    ) -> Result<ProductRef, ShopError> {
        for (order, pool) in self.orders.iter_mut().zip(&ctx.pools.items) {
            shuffle_places(rng, order, pool.len());
        }
        let rarity = roll_rarity(rng, ctx.level);
        let place = self.pick(rng, ctx, reads, rarity)?;
        Ok(replacement(rng, &ctx.modifiers)
            .unwrap_or_else(|| ctx.pools.items[rarity][place].clone()))
    }

    /// Shuffles only one pool, whose words `rng` must have reached.
    pub(crate) fn shuffle_pool(&mut self, rng: &mut impl Random, ctx: &ShopContext, rarity: usize) {
        shuffle_places(rng, &mut self.orders[rarity], ctx.pools.items[rarity].len());
    }

    /// Picks an item of the shuffled pool and returns its place in the unshuffled one.
    ///
    /// From level 2 on, packs the player already owns items of are preferred.
    pub(crate) fn pick(
        &mut self,
        rng: &mut impl Random,
        ctx: &ShopContext,
        reads: &mut TypeReads,
        rarity: usize,
    ) -> Result<usize, ShopError> {
        let order = &self.orders[rarity];
        if ctx.level < PREFERENCE_LEVEL {
            let index = draws::int_up_to(rng, order.len() as i64 - 1) as usize;
            return Ok(usize::from(order[index]));
        }

        let pool = &ctx.pools.items[rarity];
        for place in order {
            reads.read(rng, &pool[usize::from(*place)].id);
        }
        let weights = match &mut self.weights[rarity] {
            Some(weights) => weights,
            empty => empty.insert(ctx.item_weights(rarity)?),
        };
        // The order of the sums matters for their rounding.
        let weights = order.iter().map(|place| weights[usize::from(*place)]);
        let roll = draws::random(rng, weights.clone().sum());
        let mut reached = 0.0;
        let index = weights.into_iter().position(|weight| {
            reached += weight;
            roll < reached - 1e-5
        });
        Ok(usize::from(order[index.unwrap_or(order.len() - 1)]))
    }
}

/// Weights of the items of a pool. Items of packs the player owns items of weigh more.
fn item_weights(ctx: &ShopContext, rarity: usize) -> Result<Vec<f64>, ShopError> {
    let pool = &ctx.pools.items[rarity];
    let n = pool.len() as f64;
    // Owned packs matter less the more likely the rarity is.
    let rarity_chance = f64::from(shop_odds(ctx.level)[rarity]);
    let damping = (1.0 - 0.5 * (rarity_chance / 100.0 - 0.4)).clamp(0.7, 1.0);
    let full_boost = (1.7 - 1.0) * damping;

    let pack_count = ctx.catalog.pack_count();
    let mut stack_counts = [0u32; 32];
    let mut heap_counts = Vec::new();
    let counts: &mut [u32] = if pack_count <= stack_counts.len() {
        &mut stack_counts[..pack_count]
    } else {
        heap_counts.resize(pack_count, 0);
        &mut heap_counts
    };

    for owned in ctx.owned {
        let packs = ctx.catalog.item_pack_indices(&owned.item)?;
        let units = if owned.star > 0 { 3 } else { 1 };
        for (i, &pack_id) in packs.iter().enumerate() {
            // Count each pack at most once per owned item.
            if !packs[..i].contains(&pack_id) {
                counts[usize::from(pack_id)] += units;
            }
        }
    }

    let mut weights = Vec::with_capacity(pool.len());
    for item in pool {
        let mut owned = 0u32;
        if item.kind == ProductKind::Item {
            for &pack_id in ctx.catalog.item_pack_indices(&item.id)? {
                owned += counts[usize::from(pack_id)];
            }
        } else {
            for pack in ctx.catalog.thematic_packs(item)? {
                if let Some(pack_id) = ctx.catalog.pack_id(pack) {
                    owned += counts[usize::from(pack_id)];
                }
            }
        }
        let share = 1.0 / n * (1.0 + full_boost * (f64::from(owned.min(4)) / 4.0));
        let share = share.min(0.999);
        weights.push(share * (n - 1.0) / (1.0 - share).max(1e-6));
    }
    Ok(weights)
}

/// Candy or present that an encounter puts in the place of the rolled item.
pub(crate) fn replacement(rng: &mut impl Random, modifiers: &ShopModifiers) -> Option<ProductRef> {
    let mut product = None;
    if modifiers.trick_or_treat && draws::int_range(rng, 1, TREAT_ONE_IN.into()) == 1 {
        product = Some(ProductRef::new(ProductKind::Candy, TREAT));
    }
    if modifiers.presents
        && draws::int_range(rng, 1, PRESENT_ONE_IN.into()) == 1
        && let Some(present) = draws::choose(rng, &PRESENTS)
    {
        product = Some(ProductRef::new(ProductKind::Present, *present));
    }
    product
}

/// The one item that fills a whole shop.
///
/// Mass Production weighs the rarity by the shop level, the Lucky Shop does not.
pub(crate) fn roll_one_item(
    rng: &mut impl Random,
    ctx: &ShopContext,
    by_level: bool,
) -> Result<ProductRef, ShopError> {
    let last = ctx
        .pools
        .items
        .each_ref()
        .map(|pool| shuffled_last(rng, pool));
    let mut rarity = draws::int_range(rng, 1, 4) as usize - 1;
    if by_level {
        let roll = draws::random(rng, 100.0);
        let mut reached = 0.0;
        rarity = 3;
        for (index, chance) in shop_odds(ctx.level).into_iter().enumerate() {
            reached += f64::from(chance);
            if roll < reached - 1e-5 {
                rarity = index;
                break;
            }
        }
    }
    last[rarity]
        .cloned()
        .ok_or(ShopError::EmptyPool("the rolled rarity"))
}

/// Creates the offer for a product at its base price, or half of it on sale.
pub(crate) fn create_offer(
    rng: &mut impl Random,
    ctx: &ShopContext,
    index: usize,
    product: ProductRef,
    flash_sale: bool,
) -> Result<Offer, ShopError> {
    let price = ctx.catalog.product(&product)?.price;
    let salesman = salesman_sale(rng, &ctx.modifiers);
    let mut offer = Offer {
        index,
        product,
        star: 0,
        copies: 1,
        price,
        on_sale: false,
        frozen: false,
        bonus: None,
    };
    if salesman || flash_sale {
        put_on_sale(&mut offer);
    }
    Ok(offer)
}

/// Draws of every created offer: phase and speed of the hover animation surround the Salesman roll.
pub(crate) fn salesman_sale(rng: &mut impl Random, modifiers: &ShopModifiers) -> bool {
    draws::random(rng, std::f64::consts::TAU);
    let sale = modifiers.salesman && draws::single_word_below(rng, 4) == 3;
    draws::int_range(rng, 10, 60);
    sale
}

/// Halves the price once. Halves are rounded to the even neighbor.
pub(crate) fn put_on_sale(offer: &mut Offer) {
    if !offer.on_sale {
        offer.on_sale = true;
        offer.price = (offer.price / 2.0).round_ties_even();
    }
}
