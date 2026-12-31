//! Owned items and what happens to them outside of fights.

use oakentower_catalog::{RunRule, StatChange};
use oakentower_model::{ItemDef, ItemStats};
use oakentower_rewards::merge::{ItemState, MergeContext, copies_needed, merge};
use oakentower_rng::{Random, draws};

use crate::draws::shuffled_last;
use crate::effects::Context;
use crate::state::{RunError, RunState};
use crate::{Rules, economy};

/// Types an item can have before encounters stop adding more.
pub(crate) const ENCOUNTER_TYPE_LIMIT: usize = 12;

/// Types an item can have before Essences stop adding more.
pub(crate) const ESSENCE_TYPE_LIMIT: usize = 14;

/// Thematic Types, in the order random picks use.
const THEMES: [&str; 14] = [
    "Arcane", "Crystal", "Dark", "Elven", "Flame", "Frosty", "Holy", "Moon", "Witch", "Storm",
    "Dragon", "Goblin", "Fairy", "Vampire",
];

/// An item the player owns.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedItem {
    /// Unique in the run. A merge keeps the anchor copy's ID, which is the copy
    /// just gained for a purchase, reward or potion. An in-place star upgrade
    /// keeps this ID. A transformation retires it and gives the item a fresh ID.
    pub id: u64,
    /// Star level, stats without the bonus of the slot, price, Types and place.
    pub state: ItemState,
    /// Locked items cannot be used yet.
    pub locked: bool,
    /// Gets its third star on day 11.
    pub wished: bool,
}

impl OwnedItem {
    /// An item with plain catalog stats. `None` for a star level above 3.
    pub fn plain(id: u64, def: &ItemDef, star: u8) -> Option<Self> {
        let stats = *def.stats_for_star(star)?;
        let mut state = ItemState::new(def);
        state.star = star;
        state.stats = ItemStats {
            // The price doubles with each star.
            cost: state.stats.cost * f64::from(1u8 << star),
            ..stats
        };
        Some(Self {
            id,
            state,
            locked: false,
            wished: false,
        })
    }

    /// Whether the item has a Type such as `Sword` or `Dark`, from the catalog or added later.
    pub fn has_type(&self, name: &str, rules: &Rules) -> bool {
        let same = |other: &String| other.eq_ignore_ascii_case(name);
        self.state.granted_tags.iter().any(same)
            || rules
                .items
                .get(&self.state.slug)
                .is_some_and(|def| def.tags.iter().chain(&def.packs).any(same))
    }

    fn has_any_type(&self, names: &[String], rules: &Rules) -> bool {
        names.is_empty() || names.iter().any(|name| self.has_type(name, rules))
    }

    /// Adds a Type unless the item already has it or has `limit` Types.
    pub(crate) fn add_type(&mut self, name: &str, limit: usize, rules: &Rules) {
        let own = rules.items.get(&self.state.slug).map_or(0, |def| {
            // Some items list their theme as a tag too. It is still one Type.
            let classes = def.tags.iter().filter(|tag| !def.packs.contains(tag));
            let themes = def.packs.iter().filter(|pack| *pack != "Neutral");
            classes.count() + themes.count()
        });
        let free = own + self.state.granted_tags.len() < limit;
        if free && !self.has_type(name, rules) {
            self.state.granted_tags.push(name.to_owned());
        }
    }

    /// Raises the star level by one without a merge. Everything the item gained so far stays.
    fn add_star(&mut self, def: &ItemDef) {
        let plain = def.star_stats[0];
        let state = &mut self.state;
        // Each star doubles the plain stats of the item.
        let factor = f64::from(1u8 << state.star);
        let stats = &mut state.stats;
        stats.damage += factor * plain.damage;
        stats.crit += factor * plain.crit;
        stats.poison += factor * plain.poison;
        stats.burn += factor * plain.burn;
        stats.shield += factor * plain.shield;
        stats.bleed += factor * plain.bleed;
        stats.heal += factor * plain.heal;
        stats.multicast += factor * plain.multicast;
        stats.shock += factor * plain.shock;
        if state.slug == "goblet" {
            stats.cost += 10.0 * factor;
        } else {
            stats.cost *= 2.0;
        }
        state.star += 1;
    }
}

impl RunState {
    pub fn item(&self, id: u64) -> Option<&OwnedItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn item_mut(&mut self, id: u64) -> Option<&mut OwnedItem> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    /// The item on a slot of the tower.
    pub fn on_slot(&self, slot: usize) -> Option<&OwnedItem> {
        let mut items = self.items.iter();
        items.find(|item| item.state.slot == Some(slot))
    }

    pub(crate) fn on_slot_mut(&mut self, slot: usize) -> Option<&mut OwnedItem> {
        let mut items = self.items.iter_mut();
        items.find(|item| item.state.slot == Some(slot))
    }

    pub(crate) fn take_item(&mut self, id: u64) -> Result<OwnedItem, RunError> {
        let index = self.items.iter().position(|item| item.id == id);
        Ok(self.items.remove(index.ok_or(RunError::UnknownItem(id))?))
    }

    /// Puts a new item with plain stats into the inventory.
    ///
    /// Stat changes, price changes and merges are up to the caller.
    pub fn add_item(&mut self, slug: &str, star: u8, rules: &Rules) -> Result<u64, RunError> {
        let id = self.next_id;
        let item = rules
            .items
            .get(slug)
            .and_then(|def| OwnedItem::plain(id, def, star))
            .ok_or_else(|| RunError::UnknownRecord(slug.to_owned()))?;
        self.next_id += 1;
        self.items.push(item);
        Ok(id)
    }

    /// Puts a new item with plain stats into the inventory and merges matching copies.
    pub fn receive_item(
        &mut self,
        slug: &str,
        star: u8,
        rules: &Rules,
        rng: &mut impl Random,
    ) -> Result<u64, RunError> {
        let mut ctx = Context {
            state: self,
            rules,
            rng,
            merge_chests: true,
        };
        let id = ctx.state.add_item(slug, star, rules)?;
        ctx.merge(id)?;
        Ok(id)
    }

    pub(crate) fn owned(&self, id: u64) -> Result<&OwnedItem, RunError> {
        self.item(id).ok_or(RunError::UnknownItem(id))
    }

    pub(crate) fn owned_mut(&mut self, id: u64) -> Result<&mut OwnedItem, RunError> {
        self.item_mut(id).ok_or(RunError::UnknownItem(id))
    }

    /// Changes every owned item that has one of the Types, or all of them without a Type.
    pub(crate) fn change_all(&mut self, stats: &StatChange, any_type: &[String], rules: &Rules) {
        for item in &mut self.items {
            if item.has_any_type(any_type, rules) {
                change(item, stats);
            }
        }
    }
}

/// Changes the stats of an item. A cooldown that gets shorter stops at 1 second.
pub(crate) fn change(item: &mut OwnedItem, stats: &StatChange) {
    let before = item.state.stats.cooldown;
    stats.apply(&mut item.state.stats);
    if stats.cooldown < 0.0 {
        // Items without a cooldown have 0 seconds.
        item.state.stats.cooldown = item.state.stats.cooldown.max(before.min(1.0));
    }
}

impl<R: Random> Context<'_, R> {
    /// Gains an item with extra stats and merges it. Returns its ID.
    pub(crate) fn gain_item(
        &mut self,
        slug: &str,
        star: u8,
        stats: &StatChange,
        types: &[String],
        random_types: u8,
    ) -> Result<u64, RunError> {
        let id = self.obtain_item(slug, star, stats, types, random_types)?;
        self.merge(id)?;
        Ok(id)
    }

    /// Like [`Self::gain_item`], but leaves the merge to the caller.
    pub(crate) fn obtain_item(
        &mut self,
        slug: &str,
        star: u8,
        stats: &StatChange,
        types: &[String],
        random_types: u8,
    ) -> Result<u64, RunError> {
        let id = self.state.add_item(slug, star, self.rules)?;
        if slug == "home_brew" {
            let brew = HomeBrew::draw(self.rng);
            brew.apply(self.state.owned_mut(id)?);
        }
        let item = self.state.owned_mut(id)?;
        stats.apply(&mut item.state.stats);
        for name in types {
            item.add_type(name, ENCOUNTER_TYPE_LIMIT, self.rules);
        }
        for _ in 0..random_types {
            self.add_random_type(id)?;
        }
        if slug == "moon_knife" {
            let xp = match star {
                0 => 16,
                1 => 24,
                2 => 32,
                _ => economy::xp_for_next_level(self.state.level),
            };
            self.gain_xp(xp)?;
        }
        Ok(id)
    }

    /// Adds a Type the item does not have, from the packs of the run if possible.
    fn add_random_type(&mut self, id: u64) -> Result<(), RunError> {
        let item = self.state.owned(id)?;
        let missing: Vec<&str> = THEMES
            .into_iter()
            .filter(|name| !item.has_type(name, self.rules))
            .collect();
        let in_packs = |name: &&str| {
            let mut packs = self.state.packs.iter();
            packs.any(|pack| pack.eq_ignore_ascii_case(name))
        };
        let mut choices: Vec<&str> = missing.iter().copied().filter(in_packs).collect();
        if choices.is_empty() {
            choices = missing;
        }
        if !choices.is_empty() {
            let pick = draws::int_up_to(self.rng, choices.len() as i64 - 1) as usize;
            let item = self.state.owned_mut(id)?;
            item.state.granted_tags.push(choices[pick].to_owned());
        }
        Ok(())
    }

    /// Raises an item by one star without changing its ID.
    pub(crate) fn add_star(&mut self, id: u64) -> Result<(), RunError> {
        let slug = self.state.owned(id)?.state.slug.clone();
        let def = self
            .rules
            .items
            .get(&slug)
            .ok_or(RunError::UnknownRecord(slug))?;
        let level_xp = economy::xp_for_next_level(self.state.level);
        let item = self.state.owned_mut(id)?;
        if item.state.star >= 3 {
            return Err(RunError::InvalidTarget);
        }
        item.add_star(def);
        let star = item.state.star;
        if def.id == "moon_knife" {
            self.gain_xp(if star == 1 { 32 } else { level_xp })?;
        }
        self.merge(id)
    }

    /// Combines the item with other copies for as long as enough of them have the same star
    /// level. Only the first merge can give a chest.
    ///
    /// Locked copies merge too. The item stays locked only if it was locked itself.
    pub(crate) fn merge(&mut self, id: u64) -> Result<(), RunError> {
        let slug = &self.state.owned(id)?.state.slug;
        if self
            .rules
            .items
            .get(slug)
            .is_some_and(|def| !def.can_merge())
        {
            return Ok(());
        }
        let mut chest = self.merge_chests;
        loop {
            let kept = self.state.owned(id)?;
            let context = MergeContext {
                level: u32::from(self.state.level),
                day: u32::from(self.state.day),
                merge_perk_ready: self.state.has_rule(RunRule::MergeTwoStarsOnce),
                first_in_chain: chest,
            };
            let Some(needed) = copies_needed(kept.state.star, &context) else {
                return Ok(());
            };
            let same = |item: &&OwnedItem| {
                item.id != id
                    && item.state.slug == kept.state.slug
                    && item.state.star == kept.state.star
            };
            let others: Vec<u64> = self.state.items.iter().filter(same).map(|i| i.id).collect();
            if others.len() + 1 < needed {
                return Ok(());
            }
            let slug = kept.state.slug.clone();
            let def = self.rules.items.get(&slug);
            let def = def.ok_or(RunError::UnknownRecord(slug))?;
            let mut copies = Vec::with_capacity(needed);
            for other in &others[..needed - 1] {
                copies.push(self.state.take_item(*other)?.state);
            }
            copies.push(self.state.owned(id)?.state.clone());
            let kept = copies.len() - 1;
            let merged = merge(self.rng, def, &self.rules.chests, &copies, kept, &context)?;
            self.state.owned_mut(id)?.state = merged.item;
            if let Some(product) = merged.chest {
                self.state.add_product(product);
            }
            if merged.used_merge_perk {
                self.state.rules.remove(&RunRule::MergeTwoStarsOnce);
            }
            chest = false;
        }
    }

    /// Turns an item into a plain one of another kind that keeps its star level and place.
    ///
    /// The old ID is retired. The replacement takes the current `next_id`, which
    /// is then advanced, so the old-to-new link is `old_id -> next_id_before`.
    /// The item keeps its vector position and slot, which also locates the new ID.
    ///
    /// The price is that of the rarity, not that of the new item.
    pub(crate) fn transform(&mut self, id: u64, rarity: usize) -> Result<(), RunError> {
        let pool = &self.state.pools.items[rarity];
        let Some(slug) = shuffled_last(self.rng, pool) else {
            return Ok(());
        };
        let def = self
            .rules
            .items
            .get(&slug.id)
            .ok_or(RunError::UnknownRecord(slug.id))?;
        let next_id = self.state.next_id;
        let item = self.state.owned_mut(id)?;
        let (star, slot) = (item.state.star, item.state.slot);
        *item = OwnedItem::plain(next_id, def, star).ok_or(RunError::InvalidTarget)?;
        item.state.slot = slot;
        item.state.stats.cost = f64::from((20 + 10 * rarity as u32) << star);
        self.state.next_id += 1;
        Ok(())
    }
}

/// One of the 17 versions of a Home-Brew.
struct HomeBrew {
    stats: StatChange,
    /// The brew gets this cooldown.
    cooldown: f64,
    types: &'static [&'static str],
}

impl HomeBrew {
    fn draw(rng: &mut impl Random) -> Self {
        const NONE: StatChange = StatChange {
            cooldown: 0.0,
            damage: 0.0,
            crit: 0.0,
            shield: 0.0,
            heal: 0.0,
            bleed: 0.0,
            burn: 0.0,
            poison: 0.0,
            shock: 0.0,
            multicast: 0.0,
            charges: 0.0,
        };
        const TEN_DAMAGE: StatChange = StatChange {
            damage: 10.0,
            ..NONE
        };
        let brew = |cooldown, types, stats| Self {
            stats,
            cooldown,
            types,
        };
        match draws::inclusive(rng, 1, 17) {
            1 => brew(
                2.8,
                &[],
                StatChange {
                    damage: 60.0,
                    ..NONE
                },
            ),
            2 => brew(1.0, &[], TEN_DAMAGE),
            3 => brew(
                2.8,
                &["Elven"],
                StatChange {
                    poison: 4.0,
                    ..TEN_DAMAGE
                },
            ),
            4 => brew(
                2.8,
                &["Flame"],
                StatChange {
                    burn: 7.0,
                    ..TEN_DAMAGE
                },
            ),
            5 => brew(
                2.8,
                &["Crystal"],
                StatChange {
                    bleed: 2.0,
                    ..TEN_DAMAGE
                },
            ),
            6 => brew(
                4.8,
                &["Moon"],
                StatChange {
                    multicast: 6.0,
                    ..TEN_DAMAGE
                },
            ),
            7 => brew(
                2.5,
                &["Moon"],
                StatChange {
                    multicast: 3.0,
                    ..TEN_DAMAGE
                },
            ),
            8 => brew(
                4.1,
                &["Arcane"],
                StatChange {
                    damage: 8.0,
                    heal: 5.0,
                    bleed: 1.0,
                    burn: 1.0,
                    poison: 1.0,
                    shock: 1.0,
                    multicast: 1.0,
                    ..NONE
                },
            ),
            9 => brew(
                2.7,
                &["Holy"],
                StatChange {
                    damage: 5.0,
                    heal: 30.0,
                    shield: 25.0,
                    ..NONE
                },
            ),
            10 => brew(
                3.0,
                &["Holy"],
                StatChange {
                    damage: 3.0,
                    heal: 25.0,
                    multicast: 1.0,
                    ..NONE
                },
            ),
            11 => brew(
                2.9,
                &[],
                StatChange {
                    damage: 3.0,
                    shield: 20.0,
                    multicast: 2.0,
                    ..NONE
                },
            ),
            12 => brew(
                3.0,
                &["Holy"],
                StatChange {
                    damage: 3.0,
                    heal: 75.0,
                    ..NONE
                },
            ),
            13 => brew(
                3.0,
                &[],
                StatChange {
                    damage: 3.0,
                    shield: 65.0,
                    ..NONE
                },
            ),
            14 => brew(
                2.8,
                &["Frosty"],
                StatChange {
                    crit: 100.0,
                    multicast: 1.0,
                    ..TEN_DAMAGE
                },
            ),
            15 => brew(2.8, &THEMES, TEN_DAMAGE),
            16 => brew(
                2.6,
                &["Storm"],
                StatChange {
                    damage: 5.0,
                    shock: 2.0,
                    ..NONE
                },
            ),
            _ => brew(
                2.2,
                &["Vampire"],
                StatChange {
                    damage: 20.0,
                    ..NONE
                },
            ),
        }
    }

    fn apply(&self, item: &mut OwnedItem) {
        let state = &mut item.state;
        self.stats.apply(&mut state.stats);
        state.stats.cooldown = state.stats.cooldown.min(self.cooldown);
        state
            .granted_tags
            .extend(self.types.iter().map(|&name| name.to_owned()));
    }
}
