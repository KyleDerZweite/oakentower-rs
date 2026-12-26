//! Owned items and what happens to them outside of fights.

use oakentower_catalog::StatChange;
use oakentower_model::{ItemDef, ItemStats, Rotation};
use oakentower_rng::{Random, draws};

use crate::effects::{Context, Pending};
use crate::state::{RunError, RunState};
use crate::{Rules, economy};

/// Types an item can have before potions and encounters stop adding more.
const MAX_TYPES: usize = 12;

/// Thematic Types, in the order random picks use.
const THEMES: [&str; 14] = [
    "Arcane", "Crystal", "Dark", "Elven", "Flame", "Frosty", "Holy", "Moon", "Witch", "Storm",
    "Dragon", "Goblin", "Fairy", "Vampire",
];

/// An item the player owns, with everything it gained during the run.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedItem {
    /// Unique in the run.
    pub id: u64,
    /// Catalog ID, e.g. `time_pendant`.
    pub slug: String,
    /// Star level `0..=3`.
    pub star: u8,
    /// Current price. The sell value is half of it.
    pub price: u32,
    /// Current stats without the bonus of the slot. `cost` stays at the catalog value.
    pub stats: ItemStats,
    /// Types it has in addition to those in the catalog.
    pub added_types: Vec<String>,
    /// Direction it faces. `None` means the default direction of the item.
    pub rotation: Option<Rotation>,
    /// Locked items cannot be used yet.
    pub locked: bool,
    /// Gets its third star on day 11.
    pub wished: bool,
    /// Wax of a Candle or ingredients of a Cauldron.
    pub stacks: u32,
}

/// Place of an owned item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemLocation {
    /// Tower slot 0 (top left) to 5 (bottom right).
    Tower(u8),
    /// Index in the inventory.
    Inventory(usize),
}

impl OwnedItem {
    /// An item with plain catalog stats. `None` for a star level above 3.
    pub fn plain(id: u64, def: &ItemDef, star: u8) -> Option<Self> {
        let stats = *def.stats_for_star(star)?;
        Some(Self {
            id,
            slug: def.id.clone(),
            star,
            price: stats.cost as u32,
            stats,
            added_types: Vec::new(),
            rotation: None,
            locked: false,
            wished: false,
            stacks: 0,
        })
    }

    /// Whether the item has a Type such as `Sword` or `Dark`, from the catalog or added later.
    pub fn has_type(&self, name: &str, rules: &Rules) -> bool {
        let same = |other: &String| other.eq_ignore_ascii_case(name);
        self.added_types.iter().any(same)
            || rules
                .items
                .get(&self.slug)
                .is_some_and(|def| def.tags.iter().chain(&def.packs).any(same))
    }

    fn has_any_type(&self, names: &[String], rules: &Rules) -> bool {
        names.is_empty() || names.iter().any(|name| self.has_type(name, rules))
    }

    /// Adds a Type unless the item already has it or has too many.
    pub(crate) fn add_type(&mut self, name: &str, rules: &Rules) -> bool {
        let own = rules.items.get(&self.slug).map_or(0, |def| {
            let themes = def.packs.iter().filter(|pack| *pack != "Neutral");
            def.tags.len() + themes.count()
        });
        let free = own + self.added_types.len() < MAX_TYPES;
        let add = free && !self.has_type(name, rules);
        if add {
            self.added_types.push(name.to_owned());
        }
        add
    }

    /// Raises the star level by one. Everything the item gained so far stays.
    fn add_star(&mut self, def: &ItemDef) {
        let plain = def.star_stats[0];
        // Each star doubles the plain stats of the item.
        let factor = f64::from(1u8 << self.star);
        self.stats.damage += factor * plain.damage;
        self.stats.crit += factor * plain.crit;
        self.stats.poison += factor * plain.poison;
        self.stats.burn += factor * plain.burn;
        self.stats.shield += factor * plain.shield;
        self.stats.bleed += factor * plain.bleed;
        self.stats.heal += factor * plain.heal;
        self.stats.multicast += factor * plain.multicast;
        self.stats.shock += factor * plain.shock;
        if self.slug == "goblet" {
            self.price += 10 << self.star;
        } else {
            self.price *= 2;
        }
        self.star += 1;
    }
}

impl RunState {
    /// All owned items: the tower from slot 0 to 5, then the inventory.
    pub fn items(&self) -> impl Iterator<Item = &OwnedItem> {
        self.tower.iter().flatten().chain(&self.inventory)
    }

    pub fn items_mut(&mut self) -> impl Iterator<Item = &mut OwnedItem> {
        self.tower.iter_mut().flatten().chain(&mut self.inventory)
    }

    pub fn item(&self, id: u64) -> Option<&OwnedItem> {
        self.items().find(|item| item.id == id)
    }

    pub fn item_mut(&mut self, id: u64) -> Option<&mut OwnedItem> {
        self.items_mut().find(|item| item.id == id)
    }

    pub fn location(&self, id: u64) -> Option<ItemLocation> {
        let on_tower = (0..).zip(&self.tower).find_map(|(slot, item)| {
            (item.as_ref()?.id == id).then_some(ItemLocation::Tower(slot))
        });
        on_tower.or_else(|| {
            let index = self.inventory.iter().position(|item| item.id == id)?;
            Some(ItemLocation::Inventory(index))
        })
    }

    /// Takes an item away. A merge that waits for it is dropped.
    pub fn remove_item(&mut self, id: u64) -> Option<OwnedItem> {
        let item = match self.location(id)? {
            ItemLocation::Tower(slot) => self.tower[usize::from(slot)].take()?,
            ItemLocation::Inventory(index) => self.inventory.remove(index),
        };
        self.pending
            .retain(|pending| *pending != Pending::Merge { item: id });
        Some(item)
    }

    /// Puts a new item with plain stats into the inventory.
    ///
    /// Stat changes, price changes and the merge check are up to the caller.
    pub fn add_item(&mut self, slug: &str, star: u8, rules: &Rules) -> Result<u64, RunError> {
        let id = self.next_id;
        let item = rules
            .items
            .get(slug)
            .and_then(|def| OwnedItem::plain(id, def, star))
            .ok_or_else(|| RunError::UnknownRecord(slug.to_owned()))?;
        self.next_id += 1;
        self.inventory.push(item);
        Ok(id)
    }

    pub(crate) fn owned(&self, id: u64) -> Result<&OwnedItem, RunError> {
        self.item(id).ok_or(RunError::UnknownItem(id))
    }

    pub(crate) fn owned_mut(&mut self, id: u64) -> Result<&mut OwnedItem, RunError> {
        self.item_mut(id).ok_or(RunError::UnknownItem(id))
    }

    /// Asks for a merge if the player owns another copy with the same star level.
    pub(crate) fn check_merge(&mut self, id: u64) {
        let Some(item) = self.item(id) else { return };
        let copy = |other: &OwnedItem| {
            other.id != id && other.slug == item.slug && other.star == item.star
        };
        let pending = Pending::Merge { item: id };
        if item.star < 3 && self.items().any(copy) && !self.pending.contains(&pending) {
            self.pending.push(pending);
        }
    }

    /// Changes every owned item that has one of the Types, or all of them without a Type.
    pub(crate) fn change_all(&mut self, stats: &StatChange, any_type: &[String], rules: &Rules) {
        for item in self.items_mut() {
            if item.has_any_type(any_type, rules) {
                change(item, stats);
            }
        }
    }
}

/// Changes the stats of an item. A cooldown that gets shorter stops at 1 second.
pub(crate) fn change(item: &mut OwnedItem, stats: &StatChange) {
    let before = item.stats.cooldown;
    stats.apply(&mut item.stats);
    if stats.cooldown < 0.0 {
        // Items without a cooldown have 0 seconds.
        item.stats.cooldown = item.stats.cooldown.max(before.min(1.0));
    }
}

impl<R: Random> Context<'_, R> {
    /// Gains an item with extra stats. Returns its ID.
    pub(crate) fn gain_item(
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
        stats.apply(&mut item.stats);
        for name in types {
            item.add_type(name, self.rules);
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
        self.state.check_merge(id);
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
            item.added_types.push(choices[pick].to_owned());
        }
        Ok(())
    }

    /// Raises an item by one star.
    pub(crate) fn add_star(&mut self, id: u64) -> Result<(), RunError> {
        let slug = self.state.owned(id)?.slug.clone();
        let def = self
            .rules
            .items
            .get(&slug)
            .ok_or(RunError::UnknownRecord(slug))?;
        let level_xp = economy::xp_for_next_level(self.state.level);
        let item = self.state.owned_mut(id)?;
        if item.star >= 3 {
            return Err(RunError::InvalidTarget);
        }
        item.add_star(def);
        let star = item.star;
        if def.id == "moon_knife" {
            self.gain_xp(if star == 1 { 32 } else { level_xp })?;
        }
        self.state.check_merge(id);
        Ok(())
    }

    /// Turns an item into a plain one of another kind that keeps its star level and place.
    ///
    /// The price is that of the rarity, not that of the new item.
    pub(crate) fn transform(&mut self, id: u64, rarity: usize) -> Result<(), RunError> {
        let pool = self.state.pools.get(rarity);
        let Some(slug) = crate::draws::shuffled_last(self.rng, pool) else {
            return Ok(());
        };
        let def = self
            .rules
            .items
            .get(&slug)
            .ok_or(RunError::UnknownRecord(slug))?;
        let next_id = self.state.next_id;
        let item = self.state.owned_mut(id)?;
        let star = item.star;
        *item = OwnedItem::plain(next_id, def, star).ok_or(RunError::InvalidTarget)?;
        item.price = (20 + 10 * rarity as u32) << star;
        self.state.next_id += 1;
        self.state
            .pending
            .retain(|pending| *pending != Pending::Merge { item: id });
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
        self.stats.apply(&mut item.stats);
        item.stats.cooldown = item.stats.cooldown.min(self.cooldown);
        item.added_types
            .extend(self.types.iter().map(|&name| name.to_owned()));
    }
}
