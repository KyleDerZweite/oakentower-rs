//! Combining copies of an item into the next star level.

use oakentower_catalog::TypedChestCatalog;
use oakentower_model::{ItemDef, ItemStats, ProductKind, ProductRef};
use oakentower_rng::{Random, draws};
use std::fmt;

/// First day on which the Merge perk combines two 2-star items.
pub const MERGE_PERK_DAY: u32 = 7;

/// The part of an owned item that a merge reads and changes.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemState {
    pub slug: String,
    /// `0..=3`.
    pub star: u8,
    /// Permanent stats including every buff. `cost` is the item's current price, of which
    /// selling returns half.
    pub stats: ItemStats,
    /// Whetstone and Candle stacks.
    pub stacks: f64,
    /// Anvil and Cauldron progress.
    pub progress: f64,
    /// Types added to this item, e.g. by an Essence.
    pub granted_tags: Vec<String>,
    /// Clockwise quarter turns away from the item's default direction, `0..=3`.
    pub quarter_turns: u8,
    /// Slot index on the tower, `None` on the bench.
    pub slot: Option<usize>,
}

impl ItemState {
    /// A new item without stars, as it leaves the shop at full price.
    pub fn new(def: &ItemDef) -> Self {
        Self {
            slug: def.id.clone(),
            star: 0,
            stats: def.star_stats[0],
            stacks: 0.0,
            progress: 0.0,
            granted_tags: Vec::new(),
            quarter_turns: 0,
            slot: None,
        }
    }
}

/// State of the run that a merge depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeContext {
    /// Player level, which decides the tier of the reward chest.
    pub level: u32,
    pub day: u32,
    /// The run has the Merge perk and has not used it.
    pub merge_perk_ready: bool,
    /// One purchase or reward can cause several merges in a row. Only the first grants a chest.
    pub first_in_chain: bool,
}

/// Outcome of one merge.
#[derive(Debug, Clone, PartialEq)]
pub struct Merge {
    /// Replaces all copies.
    pub item: ItemState,
    /// Reward chest. `None` for later merges of a chain.
    pub chest: Option<ProductRef>,
    /// This merge used up the Merge perk.
    pub used_merge_perk: bool,
}

/// Why copies do not merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeError {
    /// Colored Shards never merge.
    NeverMerges,
    /// Items of this star level do not merge in the current state of the run.
    NoMergeAtStar(u8),
    /// The merge takes exactly this many copies.
    WrongCount { needed: usize, given: usize },
    /// All copies must be the given item with the same star level.
    DifferentItems,
    /// `kept` does not point to a copy.
    InvalidKept(usize),
    /// The catalog has no reward chest for this player level.
    NoChestForLevel(u32),
}

impl fmt::Display for MergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeverMerges => f.write_str("this item never merges"),
            Self::NoMergeAtStar(star) => write!(f, "{star}-star items do not merge now"),
            Self::WrongCount { needed, given } => {
                write!(f, "a merge needs {needed} copies, got {given}")
            }
            Self::DifferentItems => f.write_str("copies differ in item or star level"),
            Self::InvalidKept(index) => write!(f, "there is no copy {index} to keep"),
            Self::NoChestForLevel(level) => write!(f, "no reward chest for level {level}"),
        }
    }
}

impl std::error::Error for MergeError {}

/// Number of copies that merge at this star level, `None` if they never do or not yet.
pub fn copies_needed(star: u8, context: &MergeContext) -> Option<usize> {
    match star {
        0 => Some(3),
        1 => Some(2),
        2 if context.merge_perk_ready && context.day >= MERGE_PERK_DAY => Some(2),
        _ => None,
    }
}

/// Merge copies of `def` into one item of the next star level.
///
/// `kept` is the copy that stays, normally the one that was just gained. The order of the
/// others matters only if several stood on the tower or carried granted types.
///
/// Every stat keeps what each copy had on top of its plain star level: two copies with +5 and
/// +3 damage give an item with +8. Prices follow the same rule, so a copy bought at half price
/// lowers the price of the result.
///
/// The chest appears at a random spot, which takes two words from the stream.
pub fn merge(
    rng: &mut impl Random,
    def: &ItemDef,
    chests: &TypedChestCatalog,
    copies: &[ItemState],
    kept: usize,
    context: &MergeContext,
) -> Result<Merge, MergeError> {
    if !def.can_merge() {
        return Err(MergeError::NeverMerges);
    }
    let kept = copies.get(kept).ok_or(MergeError::InvalidKept(kept))?;
    let star = kept.star;
    let needed = copies_needed(star, context).ok_or(MergeError::NoMergeAtStar(star))?;
    if copies
        .iter()
        .any(|copy| copy.slug != def.id || copy.star != star)
    {
        return Err(MergeError::DifferentItems);
    }
    if copies.len() != needed {
        return Err(MergeError::WrongCount {
            needed,
            given: copies.len(),
        });
    }
    let chest = if context.first_in_chain {
        let chest = chests
            .merge_reward(context.level)
            .ok_or(MergeError::NoChestForLevel(context.level))?;
        draws::int_range(rng, 1275, 1290);
        Some(ProductRef::new(ProductKind::Chest, &chest.id))
    } else {
        None
    };

    let item = ItemState {
        slug: def.id.clone(),
        star: star + 1,
        stats: merged_stats(&def.star_stats[0], copies, star),
        stacks: copies.iter().map(|copy| copy.stacks).sum(),
        progress: copies.iter().map(|copy| copy.progress).fold(0.0, f64::max),
        granted_tags: copies
            .iter()
            .rev()
            .flat_map(|copy| copy.granted_tags.iter().cloned())
            .collect(),
        quarter_turns: std::iter::once(kept)
            .chain(copies)
            .map(|copy| copy.quarter_turns)
            .find(|turns| *turns != 0)
            .unwrap_or(0),
        slot: copies.iter().rev().find_map(|copy| copy.slot).or(kept.slot),
    };
    Ok(Merge {
        item,
        chest,
        used_merge_perk: star == 2,
    })
}

fn merged_stats(plain: &ItemStats, copies: &[ItemState], star: u8) -> ItemStats {
    let scale = f64::from(1_u32 << star);
    let sum = |stat: fn(&ItemStats) -> f64| {
        let plain = stat(plain);
        let bonus: f64 = copies
            .iter()
            .map(|copy| stat(&copy.stats) - plain * scale)
            .sum();
        plain * scale * 2.0 + bonus
    };
    ItemStats {
        damage: sum(|s| s.damage),
        crit: sum(|s| s.crit),
        shield: sum(|s| s.shield),
        heal: sum(|s| s.heal),
        bleed: sum(|s| s.bleed),
        burn: sum(|s| s.burn),
        poison: sum(|s| s.poison),
        shock: sum(|s| s.shock),
        multicast: sum(|s| s.multicast),
        cost: sum(|s| s.cost),
        cooldown: copies
            .iter()
            .map(|copy| copy.stats.cooldown)
            .fold(f64::INFINITY, f64::min),
        lifesteal: copies
            .iter()
            .map(|copy| copy.stats.lifesteal)
            .fold(0.0, f64::max),
        charges: copies
            .iter()
            .filter_map(|copy| copy.stats.charges)
            .reduce(f64::max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_catalog::{Catalog, TypedItemCatalog};
    use oakentower_rng::Well512;

    const CONTEXT: MergeContext = MergeContext {
        level: 1,
        day: 1,
        merge_perk_ready: false,
        first_in_chain: true,
    };

    fn run(
        slug: &str,
        change: impl Fn(&mut [ItemState; 3]),
        count: usize,
        context: MergeContext,
    ) -> (Result<Merge, MergeError>, usize) {
        let catalog = Catalog::load_default().unwrap();
        let items = TypedItemCatalog::from_catalog(&catalog).unwrap();
        let chests = TypedChestCatalog::from_catalog(&catalog).unwrap();
        let def = items.get(slug).unwrap();
        let mut copies = [(); 3].map(|()| ItemState::new(def));
        change(&mut copies);
        let mut rng = Well512::seeded(1);
        let merge = merge(&mut rng, def, &chests, &copies[..count], 0, &context);
        let words = (16 - rng.cursor()) % 16;
        (merge, words)
    }

    #[test]
    fn plain_copies_give_the_catalog_stats_of_the_next_star() {
        let catalog = Catalog::load_default().unwrap();
        let items = TypedItemCatalog::from_catalog(&catalog).unwrap();
        let chests = TypedChestCatalog::from_catalog(&catalog).unwrap();
        let context = MergeContext {
            day: MERGE_PERK_DAY,
            merge_perk_ready: true,
            ..CONTEXT
        };
        for (slug, def) in items.iter().filter(|(_, def)| def.can_merge()) {
            let mut item = ItemState::new(def);
            for star in 1..=3_u8 {
                let copies = vec![item; copies_needed(star - 1, &context).unwrap()];
                let rng = &mut Well512::seeded(1);
                item = merge(rng, def, &chests, &copies, 0, &context).unwrap().item;
                let expected = ItemStats {
                    // The catalog lists shop values, see `price_doubles_per_star`.
                    cost: item.stats.cost,
                    ..def.star_stats[usize::from(star)]
                };
                assert_eq!(item.star, star);
                assert_eq!(item.stats, expected, "{slug} at {star} stars");
            }
        }
    }

    #[test]
    fn price_doubles_per_star() {
        // A 1-star Runic Shield costs 90 in recorded fights and 45 without stars.
        let (merged, _) = run("runic_shield", |_| {}, 3, CONTEXT);
        assert_eq!(merged.unwrap().item.stats.cost, 90.0);
    }

    #[test]
    fn bonuses_add_up_and_discounts_stay() {
        let (merged, _) = run(
            "bone_club",
            |copies| {
                copies[0].stats.damage += 5.0;
                copies[2].stats.damage += 3.0;
                copies[1].stats.multicast += 1.0;
                copies[1].stats.cost -= 4.0;
            },
            3,
            CONTEXT,
        );
        let (plain, _) = run("bone_club", |_| {}, 3, CONTEXT);
        let (merged, plain) = (merged.unwrap().item.stats, plain.unwrap().item.stats);
        assert_eq!(merged.damage, plain.damage + 8.0);
        assert_eq!(merged.multicast, plain.multicast + 1.0);
        assert_eq!(merged.cost, plain.cost - 4.0);
    }

    #[test]
    fn other_state_takes_the_best_or_all_of_the_copies() {
        let (merged, _) = run(
            "bone_club",
            |copies| {
                let [a, b, c] = copies;
                a.stats.cooldown = 4.0;
                b.stats.cooldown = 2.5;
                c.stats.lifesteal = 1.0;
                b.stats.charges = Some(2.0);
                c.stats.charges = Some(6.0);
                (a.stacks, b.stacks, c.stacks) = (1.0, 2.0, 4.0);
                (a.progress, b.progress, c.progress) = (1.0, 5.0, 3.0);
                a.granted_tags = vec!["Holy".into(), "Dark".into()];
                c.granted_tags = vec!["Holy".into()];
                b.quarter_turns = 2;
                c.quarter_turns = 1;
                b.slot = Some(4);
            },
            3,
            CONTEXT,
        );
        let item = merged.unwrap().item;
        assert_eq!(item.stats.cooldown, 2.5);
        assert_eq!(item.stats.lifesteal, 1.0);
        assert_eq!(item.stats.charges, Some(6.0));
        assert_eq!((item.stacks, item.progress), (7.0, 5.0));
        assert_eq!(item.granted_tags, ["Holy", "Holy", "Dark"]);
        assert_eq!((item.quarter_turns, item.slot), (2, Some(4)));
    }

    #[test]
    fn the_kept_copy_keeps_its_rotation() {
        let (merged, _) = run(
            "bone_club",
            |copies| {
                copies[0].quarter_turns = 3;
                copies[1].quarter_turns = 1;
            },
            3,
            CONTEXT,
        );
        assert_eq!(merged.unwrap().item.quarter_turns, 3);
    }

    #[test]
    fn chest_tier_follows_the_level_and_comes_once_per_chain() {
        for (level, id) in [(2, "rare"), (3, "epic"), (5, "legendary")] {
            let (merged, words) = run("bone_club", |_| {}, 3, MergeContext { level, ..CONTEXT });
            let chest = ProductRef::new(ProductKind::Chest, id);
            assert_eq!(merged.unwrap().chest, Some(chest));
            assert_eq!(words, 2);
        }
        let later = MergeContext {
            first_in_chain: false,
            ..CONTEXT
        };
        let (merged, words) = run("bone_club", |_| {}, 3, later);
        assert_eq!((merged.unwrap().chest, words), (None, 0));
    }

    #[test]
    fn two_star_items_need_the_unused_perk_and_day_seven() {
        let two_stars = |copies: &mut [ItemState; 3]| {
            for copy in copies {
                copy.star = 2;
            }
        };
        let ready = MergeContext {
            day: 7,
            merge_perk_ready: true,
            ..CONTEXT
        };
        let merged = run("bone_club", two_stars, 2, ready).0.unwrap();
        assert_eq!((merged.item.star, merged.used_merge_perk), (3, true));

        for blocked in [
            MergeContext { day: 6, ..ready },
            MergeContext {
                merge_perk_ready: false,
                ..ready
            },
        ] {
            let (error, words) = run("bone_club", two_stars, 2, blocked);
            assert_eq!((error, words), (Err(MergeError::NoMergeAtStar(2)), 0));
        }
    }

    #[test]
    fn colored_shards_never_merge() {
        for slug in [
            "blue_shard",
            "dark_shard",
            "green_shard",
            "orange_shard",
            "purple_shard",
        ] {
            let result = run(slug, |_| {}, 3, CONTEXT);
            assert_eq!(result, (Err(MergeError::NeverMerges), 0), "{slug}");
        }
        assert!(run("prismatic_shard", |_| {}, 3, CONTEXT).0.is_ok());
    }

    #[test]
    fn mismatched_copies_are_rejected() {
        let wrong_star = |copies: &mut [ItemState; 3]| copies[1].star = 1;
        assert_eq!(
            run("bone_club", wrong_star, 3, CONTEXT).0,
            Err(MergeError::DifferentItems)
        );
        assert_eq!(
            run("bone_club", |_| {}, 2, CONTEXT).0,
            Err(MergeError::WrongCount {
                needed: 3,
                given: 2
            })
        );
    }
}
