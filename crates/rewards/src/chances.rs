//! Chance of every reward, from the same pools as an opening.

use crate::open::{base_pool, check_size, chest_offers, chest_pool, rolled_pools};
use crate::{OpenContext, OpenError};
use oakentower_catalog::{ChestDef, PresentContents, PresentDef};
use oakentower_model::ProductRef;
use std::collections::BTreeMap;

/// How often one reward is among the offers of an opening.
#[derive(Debug, Clone, PartialEq)]
pub struct RewardChance {
    pub product: ProductRef,
    /// Chance that at least one offer is this reward, from 0 to 1.
    pub chance: f64,
    /// Average number of offers with this reward. Higher than `chance` if the pool repeats it.
    pub expected: f64,
}

/// Chances of a present, in pool order.
///
/// They treat a shuffled pool as evenly mixed. The shuffle of the game misses that by less than
/// one in a million.
pub fn present_chances(
    present: &PresentDef,
    context: &OpenContext,
) -> Result<Vec<RewardChance>, OpenError> {
    let cases = match &present.contents {
        PresentContents::Pool { base, additions } => {
            let mut cases = vec![(1.0, base_pool(base, context))];
            for addition in additions {
                let outcomes = f64::from(addition.roll_max) + 1.0;
                let added = (f64::from(addition.below) / outcomes).min(1.0);
                cases = cases
                    .into_iter()
                    .flat_map(|(chance, pool)| {
                        let mut larger = pool.clone();
                        larger.push(addition.product.clone());
                        [(chance * (1.0 - added), pool), (chance * added, larger)]
                    })
                    .collect();
            }
            cases
        }
        PresentContents::RarityRoll(rarities) => {
            let pools = rolled_pools(rarities, context, present.offers)?;
            let chance = 1.0 / pools.len() as f64;
            pools
                .into_iter()
                .map(|pool| (chance, pool.to_vec()))
                .collect()
        }
    };
    combine(&cases, present.offers)
}

/// Chances of a chest, in pool order. See [`present_chances`] for their precision.
pub fn chest_chances(
    chest: &ChestDef,
    context: &OpenContext,
) -> Result<Vec<RewardChance>, OpenError> {
    let offers = chest_offers(chest, context);
    combine(&[(1.0, chest_pool(chest, context, offers)?)], offers)
}

/// Adds up the pools an opening can use, each with its own chance.
fn combine(
    cases: &[(f64, Vec<ProductRef>)],
    offers: usize,
) -> Result<Vec<RewardChance>, OpenError> {
    let mut rewards: Vec<RewardChance> = Vec::new();
    let mut places = BTreeMap::new();
    for (case, pool) in cases {
        check_size(pool, offers)?;
        let mut copies: BTreeMap<&ProductRef, usize> = BTreeMap::new();
        for product in pool {
            *copies.entry(product).or_default() += 1;
            places.entry(product).or_insert_with(|| {
                rewards.push(RewardChance {
                    product: product.clone(),
                    chance: 0.0,
                    expected: 0.0,
                });
                rewards.len() - 1
            });
        }
        for (product, copies) in copies {
            let reward = &mut rewards[places[product]];
            reward.chance += case * (1.0 - missing(pool.len(), copies, offers));
            reward.expected += case * (offers * copies) as f64 / pool.len() as f64;
        }
    }
    Ok(rewards)
}

/// Chance that none of the `offers` entries drawn from the pool is one of the `copies`.
fn missing(pool: usize, copies: usize, offers: usize) -> f64 {
    let others = pool - copies;
    (0..offers)
        .map(|drawn| others.saturating_sub(drawn) as f64 / (pool - drawn) as f64)
        .product()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RarityPools;
    use oakentower_catalog::{TypedChestCatalog, TypedPresentCatalog};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn a_repeated_reward_counts_every_copy() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let pool = ["a", "b", "a", "c", "d"].map(ProductRef::item);
        let context = OpenContext {
            pools: RarityPools {
                rare: &pool,
                ..RarityPools::default()
            },
            ..OpenContext::default()
        };
        let chances = chest_chances(chests.get("rare").unwrap(), &context).unwrap();
        let ids: Vec<_> = chances.iter().map(|c| c.product.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
        // One of ten groups of three entries has no "a".
        assert!(close(chances[0].chance, 0.9));
        assert!(close(chances[0].expected, 1.2));
        assert!(close(chances[1].chance, 0.6));
    }

    #[test]
    fn conditional_rewards_change_the_size_of_the_pool() {
        let presents = TypedPresentCatalog::load_default().unwrap();
        let red = presents.get("red_present").unwrap();
        let chances = present_chances(red, &OpenContext::default()).unwrap();
        let added = 20.0 / 101.0;
        let brew = chances.last().unwrap();
        assert_eq!(brew.product.id, "crownforge_brew");
        assert!(close(brew.chance, added * 3.0 / 24.0));
        assert!(close(
            chances[0].chance,
            (1.0 - added) * 3.0 / 23.0 + added * 3.0 / 24.0
        ));
        let total: f64 = chances.iter().map(|c| c.expected).sum();
        assert!(close(total, 3.0));
    }

    #[test]
    fn chances_fail_like_the_opening() {
        let chests = TypedChestCatalog::load_default().unwrap();
        let context = OpenContext::default();
        assert_eq!(
            chest_chances(chests.get("epic").unwrap(), &context),
            Err(OpenError::PoolTooSmall {
                needed: 3,
                available: 0
            })
        );
        assert!(chest_chances(chests.get("treasure_chest").unwrap(), &context).is_err());
    }
}
