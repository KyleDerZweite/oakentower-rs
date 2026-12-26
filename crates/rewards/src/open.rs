use oakentower_catalog::{ChestContents, ChestDef, PresentContents, PresentDef, PresentReward};
use oakentower_model::ProductRef;
use oakentower_rng::{Random, draws};
use std::fmt;

/// The run's shop pools in game order, with every duplicate. They already reflect the active
/// packs and everything the run added.
#[derive(Debug, Clone, Copy, Default)]
pub struct RarityPools<'a> {
    pub common: &'a [ProductRef],
    pub rare: &'a [ProductRef],
    pub epic: &'a [ProductRef],
    pub legendary: &'a [ProductRef],
}

impl<'a> RarityPools<'a> {
    fn get(&self, rarity: &str) -> Option<&'a [ProductRef]> {
        match rarity {
            "Common" => Some(self.common),
            "Rare" => Some(self.rare),
            "Epic" => Some(self.epic),
            "Legendary" => Some(self.legendary),
            _ => None,
        }
    }
}

/// State of the run that decides what a container offers.
#[derive(Debug, Clone, Copy, Default)]
pub struct OpenContext<'a> {
    pub pools: RarityPools<'a>,
    /// Slugs of the active packs in the run's order, e.g. `frosty`.
    pub active_packs: &'a [&'a str],
    /// The Treasure perk adds one offer to chests. Presents ignore it.
    pub treasure_perk: bool,
    /// The run has turned Goblets into Midas' Goblets.
    pub midas_goblets: bool,
}

/// Why a container could not be opened or an offer not be taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The pool holds fewer rewards than the container offers.
    PoolTooSmall { needed: usize, available: usize },
    /// The catalog names a rarity without a shop pool.
    UnknownRarity(String),
    /// The chest is sold, not opened.
    NotOpenable(String),
    /// There is no offer at this index.
    InvalidOffer { index: usize, offers: usize },
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PoolTooSmall { needed, available } => {
                write!(f, "{needed} offers need a larger pool than {available}")
            }
            Self::UnknownRarity(rarity) => write!(f, "no shop pool for rarity '{rarity}'"),
            Self::NotOpenable(id) => write!(f, "chest '{id}' cannot be opened"),
            Self::InvalidOffer { index, offers } => {
                write!(f, "offer {index} does not exist, there are {offers}")
            }
        }
    }
}

impl std::error::Error for OpenError {}

/// Rewards on display, from left to right. The player takes one and loses the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offers(Vec<ProductRef>);

impl Offers {
    pub fn as_slice(&self) -> &[ProductRef] {
        &self.0
    }

    /// Take one offer. The others are gone.
    pub fn choose(mut self, index: usize) -> Result<ProductRef, OpenError> {
        if index >= self.0.len() {
            return Err(OpenError::InvalidOffer {
                index,
                offers: self.0.len(),
            });
        }
        Ok(self.0.swap_remove(index))
    }
}

/// Open a present.
pub fn open_present(
    rng: &mut impl Random,
    present: &PresentDef,
    context: &OpenContext,
) -> Result<Offers, OpenError> {
    let pool = match &present.contents {
        PresentContents::Pool { base, additions } => {
            let mut pool = base_pool(base, context);
            for addition in additions {
                let roll = draws::int_up_to(rng, i64::from(addition.roll_max));
                if roll < i64::from(addition.below) {
                    pool.push(addition.product.clone());
                }
            }
            pool
        }
        PresentContents::RarityRoll(rarities) => {
            // Checked before the roll, so that an unusable run state never moves the stream.
            let pools = rolled_pools(rarities, context, present.offers)?;
            let roll = draws::int_range(rng, 1, pools.len() as i64) as usize;
            let mut pool = pools[roll - 1].to_vec();
            // This pool is shuffled here and again with all other presents below.
            draws::shuffle(rng, &mut pool);
            pool
        }
    };
    draw_offers(rng, pool, present.offers)
}

/// Open a chest.
pub fn open_chest(
    rng: &mut impl Random,
    chest: &ChestDef,
    context: &OpenContext,
) -> Result<Offers, OpenError> {
    let offers = chest_offers(chest, context);
    let pool = chest_pool(chest, context, offers)?;
    draw_offers(rng, pool, offers)
}

pub(crate) fn chest_offers(chest: &ChestDef, context: &OpenContext) -> usize {
    chest.offers + usize::from(context.treasure_perk)
}

/// The pool of a present before its conditional rewards.
pub(crate) fn base_pool(base: &[PresentReward], context: &OpenContext) -> Vec<ProductRef> {
    base.iter()
        .map(|reward| match &reward.upgraded {
            Some(upgraded) if context.midas_goblets => upgraded.clone(),
            _ => reward.product.clone(),
        })
        .collect()
}

/// The shop pools a present picks one from.
pub(crate) fn rolled_pools<'a>(
    rarities: &[String],
    context: &OpenContext<'a>,
    offers: usize,
) -> Result<Vec<&'a [ProductRef]>, OpenError> {
    rarities
        .iter()
        .map(|rarity| rarity_pool(context, rarity, offers))
        .collect()
}

pub(crate) fn chest_pool(
    chest: &ChestDef,
    context: &OpenContext,
    offers: usize,
) -> Result<Vec<ProductRef>, OpenError> {
    Ok(match &chest.contents {
        ChestContents::Rarity(rarity) => rarity_pool(context, rarity, offers)?.to_vec(),
        ChestContents::Fixed(pool) => pool.clone(),
        ChestContents::Essences(essences) => {
            let mut pool = Vec::new();
            for pack in context.active_packs {
                if let Some(entry) = essences.iter().find(|entry| entry.pack == *pack)
                    && !pool.contains(&entry.essence)
                {
                    pool.push(entry.essence.clone());
                }
            }
            pool
        }
        ChestContents::Sale(_) => return Err(OpenError::NotOpenable(chest.id.clone())),
    })
}

fn rarity_pool<'a>(
    context: &OpenContext<'a>,
    rarity: &str,
    offers: usize,
) -> Result<&'a [ProductRef], OpenError> {
    let pool = context
        .pools
        .get(rarity)
        .ok_or_else(|| OpenError::UnknownRarity(rarity.to_owned()))?;
    check_size(pool, offers)?;
    Ok(pool)
}

pub(crate) fn check_size(pool: &[ProductRef], needed: usize) -> Result<(), OpenError> {
    if pool.len() < needed {
        return Err(OpenError::PoolTooSmall {
            needed,
            available: pool.len(),
        });
    }
    Ok(())
}

/// Shuffle a copy of the pool and take the offers from its end. An entry is drawn at most once,
/// so an offer repeats only if the pool holds the reward more than once.
fn draw_offers(
    rng: &mut impl Random,
    mut pool: Vec<ProductRef>,
    offers: usize,
) -> Result<Offers, OpenError> {
    check_size(&pool, offers)?;
    draws::shuffle(rng, &mut pool);
    let mut taken = pool.split_off(pool.len() - offers);
    taken.reverse();
    Ok(Offers(taken))
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_catalog::{TypedChestCatalog, TypedPresentCatalog};
    use oakentower_rng::Well512;
    use std::collections::BTreeSet;

    struct Counting<R> {
        inner: R,
        words: usize,
    }

    impl<R: Random> Random for Counting<R> {
        fn next_u32(&mut self) -> u32 {
            self.words += 1;
            self.inner.next_u32()
        }
    }

    fn seeded(seed: u32) -> Counting<Well512> {
        Counting {
            inner: Well512::seeded(seed),
            words: 0,
        }
    }

    /// Every word is the same, so that rolls and swaps are easy to follow.
    struct Fixed(u32);

    impl Random for Fixed {
        fn next_u32(&mut self) -> u32 {
            self.0
        }
    }

    fn pool(prefix: &str, size: usize) -> Vec<ProductRef> {
        (0..size)
            .map(|i| ProductRef::item(format!("{prefix}{i}")))
            .collect()
    }

    fn slugs(offers: &Offers) -> Vec<&str> {
        offers.as_slice().iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn offers_come_from_the_end_of_the_shuffled_pool() {
        // Every swap picks the same entry twice, so the pool keeps its order.
        let chests = TypedChestCatalog::load_default().unwrap();
        let cursed = chests.get("cursed").unwrap();
        let offers = open_chest(&mut Fixed(0), cursed, &OpenContext::default()).unwrap();
        assert_eq!(
            slugs(&offers),
            ["cursed_tiara", "cursed_shield", "cursed_garnet"]
        );
    }

    #[test]
    fn presents_draw_two_words_per_roll_and_sixteen_per_entry() {
        let presents = TypedPresentCatalog::load_default().unwrap();
        for (id, size) in [("fragile_present", 12), ("purple_present", 20)] {
            let mut rng = seeded(1);
            let present = presents.get(id).unwrap();
            let offers = open_present(&mut rng, present, &OpenContext::default()).unwrap();
            assert_eq!(offers.as_slice().len(), 3);
            assert_eq!(rng.words, size * 16, "{id}");
        }
    }

    #[test]
    fn conditional_rewards_compare_whole_rolls_below_the_limit() {
        let presents = TypedPresentCatalog::load_default().unwrap();
        let red = presents.get("red_present").unwrap();
        let mut with_brew = 0;
        for seed in 0..2_000 {
            let roll = draws::int_up_to(&mut Well512::seeded(seed), 100);
            let mut rng = seeded(seed);
            open_present(&mut rng, red, &OpenContext::default()).unwrap();
            let entries = if roll < 20 { 24 } else { 23 };
            assert_eq!(rng.words, 2 + entries * 16);
            with_brew += usize::from(roll < 20);
        }
        // 20 of 101 outcomes.
        assert!((330..=470).contains(&with_brew), "{with_brew}");
    }

    #[test]
    fn blue_present_rolls_both_additions_independently() {
        let presents = TypedPresentCatalog::load_default().unwrap();
        let blue = presents.get("blue_present").unwrap();
        let mut sizes = BTreeSet::new();
        for seed in 0..200 {
            let mut check = Well512::seeded(seed);
            let brew = draws::int_up_to(&mut check, 100) < 70;
            let drops = draws::int_up_to(&mut check, 100) < 40;
            let entries = 21 + usize::from(brew) + usize::from(drops);
            let mut rng = seeded(seed);
            open_present(&mut rng, blue, &OpenContext::default()).unwrap();
            assert_eq!(rng.words, 4 + entries * 16);
            sizes.insert(entries);
        }
        assert_eq!(sizes, BTreeSet::from([21, 22, 23]));
    }

    #[test]
    fn leftover_package_offers_one_rolled_rarity() {
        let presents = TypedPresentCatalog::load_default().unwrap();
        let leftover = presents.get("leftover_package").unwrap();
        let tiers = ["c", "r", "e", "l"].map(|prefix| pool(prefix, 9));
        let context = OpenContext {
            pools: RarityPools {
                common: &tiers[0],
                rare: &tiers[1],
                epic: &tiers[2],
                legendary: &tiers[3],
            },
            treasure_perk: true,
            ..OpenContext::default()
        };
        let mut seen = BTreeSet::new();
        for seed in 0..100 {
            let roll = draws::int_range(&mut Well512::seeded(seed), 1, 4) as usize;
            let mut rng = seeded(seed);
            let offers = open_present(&mut rng, leftover, &context).unwrap();
            // The Treasure perk does not add an offer to presents.
            assert_eq!(offers.as_slice().len(), 3);
            assert!(
                offers
                    .as_slice()
                    .iter()
                    .all(|p| tiers[roll - 1].contains(p))
            );
            assert_eq!(rng.words, 2 + 2 * 9 * 16);
            seen.insert(roll);
        }
        assert_eq!(seen, BTreeSet::from([1, 2, 3, 4]));
    }

    #[test]
    fn offers_repeat_only_as_often_as_the_pool() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let rare = chests.get("rare").unwrap();
        let mut entries = pool("r", 3);
        entries.push(entries[0].clone());
        let context = OpenContext {
            pools: RarityPools {
                rare: &entries,
                ..RarityPools::default()
            },
            treasure_perk: true,
            ..OpenContext::default()
        };
        let offers = open_chest(&mut seeded(5), rare, &context).unwrap();
        let mut drawn = slugs(&offers);
        drawn.sort_unstable();
        assert_eq!(drawn, ["r0", "r0", "r1", "r2"]);
    }

    #[test]
    fn essence_chest_offers_the_active_packs() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let essence = chests.get("essence").unwrap();
        let mut context = OpenContext {
            // A pack listed twice still adds one Essence.
            active_packs: &["neutral", "frosty", "elven", "frosty", "witch"],
            ..OpenContext::default()
        };
        let mut rng = seeded(3);
        let two = open_chest(&mut rng, essence, &context).unwrap();
        assert_eq!(two.as_slice().len(), 2);
        assert_eq!(rng.words, 3 * 16);
        assert!(
            slugs(&two)
                .iter()
                .all(|id| ["frost_essence", "elf_essence", "witch_essence"].contains(id))
        );

        context.treasure_perk = true;
        let three = open_chest(&mut seeded(3), essence, &context).unwrap();
        assert_eq!(three.as_slice().len(), 3);
    }

    #[test]
    fn midas_goblet_replaces_goblet_in_the_shiny_present() {
        let presents = TypedPresentCatalog::load_default().unwrap();
        let shiny = presents.get("shiny_present").unwrap();
        for midas_goblets in [false, true] {
            let context = OpenContext {
                midas_goblets,
                ..OpenContext::default()
            };
            let mut seen = BTreeSet::new();
            for seed in 0..100 {
                let offers = open_present(&mut seeded(seed), shiny, &context).unwrap();
                seen.extend(offers.0.into_iter().map(|p| p.id));
            }
            assert_eq!(seen.contains("midas_goblet"), midas_goblets);
            assert_eq!(seen.contains("goblet"), !midas_goblets);
        }
    }

    #[test]
    fn unusable_containers_leave_the_stream_alone() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let presents = TypedPresentCatalog::load_default().unwrap();
        let mut rng = seeded(1);
        let context = OpenContext::default();
        assert_eq!(
            open_chest(&mut rng, chests.get("epic").unwrap(), &context),
            Err(OpenError::PoolTooSmall {
                needed: 3,
                available: 0
            })
        );
        assert!(
            open_present(
                &mut rng,
                presents.get("leftover_package").unwrap(),
                &context
            )
            .is_err()
        );
        assert_eq!(
            open_chest(&mut rng, chests.get("treasure_chest").unwrap(), &context),
            Err(OpenError::NotOpenable("treasure_chest".to_owned()))
        );
        assert_eq!(rng.words, 0);
    }

    #[test]
    fn choosing_takes_one_offer_and_rejects_others() {
        let offers = Offers(pool("a", 3));
        assert_eq!(offers.clone().choose(1), Ok(ProductRef::item("a1")));
        assert_eq!(
            offers.choose(3),
            Err(OpenError::InvalidOffer {
                index: 3,
                offers: 3
            })
        );
    }
}
