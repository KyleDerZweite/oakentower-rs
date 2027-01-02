//! Wild Magic turns the item it faces into a random other one.

use std::sync::Arc;

use oakentower_catalog::{RunPools, TypedItemCatalog};
use oakentower_model::{ItemDef, ItemStats, Team};
use oakentower_records::{InitialState, ItemSnapshot, Observed, RecordedStats, Side};
use oakentower_rng::draws;

use crate::mechanics::cooldown::halve_cooldown;
use crate::quirks::GameQuirk;
use crate::setup::{SetupError, build_item};
use crate::state::CombatState;
use crate::timeline::tick::Speed;

use super::gain::by_star;
use super::modifier::find_facing_item;
use super::trigger::share_types_with_turnbound_rings;

/// Shards that Wild Magic replaces with a Goblet. Only Duos has them in its pools.
const COLORED_SHARDS: [&str; 5] = [
    "blue_shard",
    "dark_shard",
    "green_shard",
    "orange_shard",
    "purple_shard",
];

/// Items Wild Magic can create, per rarity from Common to Legendary.
///
/// An item can be in a list more than once, which makes it more likely.
#[derive(Debug, Clone)]
pub struct TransformPools([Vec<Arc<ItemDef>>; 4]);

impl TransformPools {
    /// Looks up the items of a run. Fails if the catalog lacks one of them.
    pub fn new(pools: &RunPools, catalog: &TypedItemCatalog) -> Result<Self, SetupError> {
        let mut found: [Vec<Arc<ItemDef>>; 4] = Default::default();
        for (list, items) in found.iter_mut().zip(&pools.items) {
            for item in items {
                let slug = if COLORED_SHARDS.contains(&item.id.as_str()) {
                    "goblet"
                } else {
                    &item.id
                };
                let def = catalog.get(slug);
                let def = def.ok_or_else(|| SetupError::UnknownItem(slug.to_owned()))?;
                list.push(Arc::new(def.clone()));
            }
        }
        Ok(Self(found))
    }

    /// Pools of the packs observed in `initial`, for a solo run.
    ///
    /// `None` if no item needs them, or if the packs or the shop pools of the catalog are missing.
    pub(crate) fn of_recorded(
        initial: &InitialState,
        catalog: Option<&TypedItemCatalog>,
    ) -> Result<Option<Arc<Self>>, SetupError> {
        let boards = [&initial.player, &initial.opponent];
        let mut items = boards.into_iter().flat_map(|board| &board.items);
        if !items.any(|item| item.slug == "wild_magic") {
            return Ok(None);
        }
        let Observed::Observed(packs) = &initial.packs else {
            return Ok(None);
        };
        let Some((catalog, shop)) = catalog.and_then(|c| Some((c, c.shop_pools()?))) else {
            return Ok(None);
        };
        if packs.is_empty() {
            return Ok(None);
        }
        let run = RunPools::new(shop, packs, false)
            .map_err(|unknown| SetupError::UnknownPack(unknown.0))?;
        Self::new(&run, catalog).map(|pools| Some(Arc::new(pools)))
    }

    /// Picks a rarity with equal chances, then the last item of its shuffled pool.
    ///
    /// Both draws are assumed to work like those of other random items. No recorded fight has
    /// confirmed how many random words they use.
    fn draw(&self, rng: &mut impl oakentower_rng::Random) -> Option<Arc<ItemDef>> {
        let rarity = draws::inclusive(rng, 1, 4) as usize - 1;
        let mut pool = self.0[rarity].clone();
        draws::shuffle(rng, &mut pool);
        pool.pop()
    }
}

/// Plain stats of an item at `star`. Cooldown, Lifesteal and Charges do not grow.
fn scaled_stats(base: &ItemStats, star: u8) -> ItemStats {
    let factor = by_star(star, [1.0, 2.0, 4.0, 8.0]);
    ItemStats {
        cost: base.cost * factor,
        damage: base.damage * factor,
        crit: base.crit * factor,
        shield: base.shield * factor,
        heal: base.heal * factor,
        bleed: base.bleed * factor,
        burn: base.burn * factor,
        poison: base.poison * factor,
        shock: base.shock * factor,
        multicast: base.multicast * factor,
        ..*base
    }
}

/// Replaces the item that Wild Magic faces. Does nothing without [`CombatState::transform_pools`].
///
/// The new item keeps only the slot and the instance ID, so damage totals still belong to one ID.
pub(super) fn transform_faced_item(state: &mut CombatState, owner: Side, source_idx: usize) {
    let Some(pools) = state.transform_pools.clone() else {
        return;
    };
    let Some(target_idx) = find_facing_item(state, owner, source_idx) else {
        return;
    };
    let Some(def) = pools.draw(state.rng.decision(crate::state::random::Cause::Effect)) else {
        return;
    };
    let clock = state.clock;
    let star = state.tower(owner).items[source_idx].tier;
    let stats = scaled_stats(&def.star_stats[0], star);
    let creation_order = state.next_creation_order;
    state.next_creation_order += 1;

    let known = Observed::<f64>::Observed;
    let tower = state.tower(owner);
    let old = &tower.items[target_idx];
    let snapshot = ItemSnapshot {
        instance_id: old.instance_id,
        slug: def.id.clone(),
        slot_index: old.slot_index,
        tier: star + 1,
        cooldown: stats.cooldown,
        base_cooldown: stats.cooldown,
        damage: stats.damage,
        crit_percent: stats.crit,
        position: Observed::Observed((old.position.x, old.position.y)),
        stats: RecordedStats {
            shield: known(stats.shield),
            heal: known(stats.heal),
            bleed: known(stats.bleed),
            burn: known(stats.burn),
            poison: known(stats.poison),
            shock: known(stats.shock),
            multicast: known(stats.multicast),
            lifesteal: known(stats.lifesteal),
            charges: stats.charges.into(),
            max_charges: stats.charges.into(),
            price: known(stats.cost),
            ..RecordedStats::default()
        },
        ..ItemSnapshot::default()
    };
    let team = match owner {
        Side::Opponent => Team::Enemy,
        _ => Team::Player,
    };
    let mut item = build_item(
        owner,
        team,
        &snapshot,
        old.profile.slot_stat,
        &tower.slots,
        state.day,
        clock,
        Some(&def),
        creation_order,
    );
    Arc::make_mut(&mut item.profile).created_tick = Some(state.tick);
    if clock.speed == Speed::Double && clock.quirks.has(GameQuirk::WildMagicHalvesCooldownTwice) {
        let timer = item.cooldown_timer.unwrap_or(0.0);
        let (timer, _) = halve_cooldown(timer, item.active_cooldown, clock);
        item.cooldown_timer = item.cooldown_timer.map(|_| timer);
        // Only the timer that already runs is short. The next one starts at the 1x cooldown.
        item.active_cooldown = item.base_cooldown;
    }

    let tower = state.tower_mut(owner);
    tower
        .damage_ledger
        .rename(item.instance_id, Arc::clone(&item.slug));
    tower.items[target_idx] = item;
    share_types_with_turnbound_rings(&mut tower.items);
    tower.refresh_item_caches();
    state.order_changed = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_catalog::{Catalog, SHOP_RARITIES, TypedShopPools};
    use oakentower_rng::Well512;

    fn pools(packs: &[&str], duos: bool) -> TransformPools {
        let catalog = Catalog::load_default().unwrap();
        let shop = TypedShopPools::from_catalog(&catalog).unwrap();
        let run = RunPools::new(&shop, packs, duos).unwrap();
        TransformPools::new(&run, &TypedItemCatalog::from_catalog(&catalog).unwrap()).unwrap()
    }

    #[test]
    fn every_rarity_has_a_chance_of_a_quarter() {
        let pools = pools(&["dark", "moon"], false);
        let mut rng = Well512::seeded(24);
        let mut counts = [0u32; 4];
        for _ in 0..4000 {
            let item = pools.draw(&mut rng).unwrap();
            counts[RunPools::rarity_index(&item.rarity).unwrap()] += 1;
        }
        for (rarity, count) in SHOP_RARITIES.iter().zip(counts) {
            assert!((900..=1100).contains(&count), "{rarity}: {count}");
        }
    }

    #[test]
    fn colored_shards_become_goblets_and_raise_their_chance() {
        let count = |pools: &TransformPools, slug: &str| {
            let items = pools.0.iter().flatten();
            items.filter(|item| item.id == slug).count()
        };
        let duos = pools(&[], true);
        for shard in COLORED_SHARDS {
            assert_eq!(count(&duos, shard), 0, "{shard}");
        }
        assert_eq!(count(&duos, "goblet"), 6);
        assert_eq!(count(&duos, "prismatic_shard"), 1);
        assert_eq!(count(&pools(&[], false), "goblet"), 1);
    }

    #[test]
    fn a_draw_keeps_the_pool_and_an_empty_one_gives_nothing() {
        let pools = pools(&[], false);
        let sizes = pools.0.each_ref().map(Vec::len);
        let mut rng = Well512::seeded(1);
        assert!(pools.draw(&mut rng).is_some());
        assert_eq!(pools.0.each_ref().map(Vec::len), sizes);
        assert!(TransformPools(Default::default()).draw(&mut rng).is_none());
    }

    #[test]
    fn stats_double_with_each_star_as_in_the_catalog() {
        for (slug, def) in TypedItemCatalog::load_default().unwrap().iter() {
            for (star, factor) in [(0u8, 1.0), (1, 2.0), (2, 4.0), (3, 8.0)] {
                let base = &def.star_stats[0];
                let stats = scaled_stats(base, star);
                assert_eq!(stats.cost, base.cost * factor);
                // The catalog lists the price of a merge, which is higher.
                let expected = ItemStats {
                    cost: stats.cost,
                    ..def.star_stats[usize::from(star)]
                };
                assert_eq!(stats, expected, "{slug} star {star}");
            }
        }
    }
}
