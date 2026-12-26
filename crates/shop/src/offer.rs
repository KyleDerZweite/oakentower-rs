use crate::{RunPools, ShopCatalog, ShopError, TypeReads, shop_odds};
use oakentower_catalog::lucky_shops::LuckyBonus;
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::{Random, draws};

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
    pub(crate) fn shop_size(&self) -> usize {
        if self.modifiers.eight_offers { 8 } else { 7 }
    }

    /// Owned items of a pack. An item with stars counts three times.
    fn owned_of_pack(&self, pack: &str) -> Result<u32, ShopError> {
        let mut units = 0;
        for owned in self.owned {
            if self
                .catalog
                .thematic_packs(&ProductRef::item(&owned.item))?
                .contains(&pack)
            {
                units += if owned.star > 0 { 3 } else { 1 };
            }
        }
        Ok(units)
    }
}

/// Shuffled copies of the four pools, drawn in Common, Rare, Epic, Legendary order.
pub(crate) fn shuffled_pools(rng: &mut impl Random, pools: &RunPools) -> [Vec<ProductRef>; 4] {
    let mut shuffled = pools.items.clone();
    for pool in &mut shuffled {
        draws::shuffle(rng, pool);
    }
    shuffled
}

/// Rolls the product of an ordinary offer.
pub(crate) fn roll_product(
    rng: &mut impl Random,
    ctx: &ShopContext,
    reads: &mut TypeReads,
) -> Result<ProductRef, ShopError> {
    const PRESENTS: [&str; 14] = [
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

    let pools = shuffled_pools(rng, ctx.pools);
    let odds = shop_odds(ctx.level);
    let mut roll = draws::int_range(rng, 1, 100);
    let mut rarity = 3;
    for (index, chance) in odds.into_iter().enumerate() {
        if roll <= i64::from(chance) {
            rarity = index;
            break;
        }
        roll -= i64::from(chance);
    }

    let pool = &pools[rarity];
    let index = if ctx.level < 2 {
        draws::int_up_to(rng, pool.len() as i64 - 1) as usize
    } else {
        weighted_index(rng, ctx, reads, pool, odds[rarity])?
    };
    let mut product = pool[index].clone();

    if ctx.modifiers.trick_or_treat && draws::int_range(rng, 1, 11) == 1 {
        product = ProductRef::new(ProductKind::Candy, "candy_blueberry_burst");
    }
    if ctx.modifiers.presents
        && draws::int_range(rng, 1, 14) == 1
        && let Some(present) = draws::choose(rng, &PRESENTS)
    {
        product = ProductRef::new(ProductKind::Present, *present);
    }
    Ok(product)
}

/// Picks an item of the pool, preferring packs the player already owns items of.
fn weighted_index(
    rng: &mut impl Random,
    ctx: &ShopContext,
    reads: &mut TypeReads,
    pool: &[ProductRef],
    rarity_chance: u8,
) -> Result<usize, ShopError> {
    let n = pool.len() as f64;
    // Owned packs matter less the more likely the rarity is.
    let damping = (1.0 - 0.5 * (f64::from(rarity_chance) / 100.0 - 0.4)).clamp(0.7, 1.0);
    let full_boost = (1.7 - 1.0) * damping;

    let mut weights = Vec::with_capacity(pool.len());
    for item in pool {
        reads.read(rng, &item.id);
        let mut owned = 0;
        for pack in ctx.catalog.thematic_packs(item)? {
            owned += ctx.owned_of_pack(pack)?;
        }
        let share = 1.0 / n * (1.0 + full_boost * (f64::from(owned.min(4)) / 4.0));
        let share = share.min(0.999);
        weights.push(share * (n - 1.0) / (1.0 - share).max(1e-6));
    }

    let roll = draws::random(rng, weights.iter().sum());
    let mut reached = 0.0;
    for (index, weight) in weights.iter().enumerate() {
        reached += weight;
        if roll < reached - 1e-5 {
            return Ok(index);
        }
    }
    Ok(pool.len() - 1)
}

/// The one item that fills a whole shop.
///
/// Mass Production weighs the rarity by the shop level, the Lucky Shop does not.
pub(crate) fn roll_one_item(
    rng: &mut impl Random,
    ctx: &ShopContext,
    by_level: bool,
) -> Result<ProductRef, ShopError> {
    let mut pools = shuffled_pools(rng, ctx.pools);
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
    pools[rarity]
        .pop()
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
    // Phase and speed of the hover animation surround the Salesman roll.
    draws::random(rng, std::f64::consts::TAU);
    let salesman = ctx.modifiers.salesman && draws::single_word_below(rng, 4) == 3;
    draws::int_range(rng, 10, 60);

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

/// Halves the price once. Halves are rounded to the even neighbor.
pub(crate) fn put_on_sale(offer: &mut Offer) {
    if !offer.on_sale {
        offer.on_sale = true;
        offer.price = (offer.price / 2.0).round_ties_even();
    }
}
