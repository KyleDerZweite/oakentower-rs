//! Potions, vials, essences and candy: what they do and how random ones are drawn.

use oakentower_catalog::{RunPools, RunStat, StatChange};
use oakentower_model::{ProductKind, ProductRef, SlotKind};
use oakentower_rng::{Random, draws};

use crate::draws::shuffled_last;
use crate::effects::{Context, Pending};
use crate::items;
use crate::state::{RunError, Target};

/// Group of potions that random draws pick from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PotionPool {
    Lesser,
    Vial,
    Regular,
    /// Essences of the packs of the run.
    Essence,
    Major,
}

/// Lesser potions. The Lesser Heal Potion is in there twice and the Lesser Health Potion is not.
const LESSER: [&str; 8] = [
    "lesser_cloud_potion",
    "lesser_crit_potion",
    "lesser_damage_potion",
    "lesser_xp_potion",
    "lesser_gold_potion",
    "lesser_heal_potion",
    "lesser_heal_potion",
    "lesser_shield_potion",
];
const VIALS: [&str; 12] = [
    "burn_vial",
    "cloud_in_a_vial",
    "crit_vial",
    "damage_vial",
    "experience_vial",
    "gold_vial",
    "health_vial",
    "heal_vial",
    "poison_vial",
    "shield_vial",
    "time_vial",
    "shock_vial",
];
const REGULAR: [&str; 19] = [
    "wrath_potion",
    "precision_flask",
    "time_tonic",
    "flask_of_venom",
    "fire_bottle",
    "blood_flask",
    "shock_potion",
    "thunder_potion",
    "potion_of_experience",
    "value_potion",
    "excellence_flask",
    "sharpness_oil",
    "fortitude_potion",
    "morph_potion",
    "beetle_potion",
    "cloud_in_a_bottle",
    "iron_potion",
    "mending_serum",
    "small_luck_potion",
];
const MAJOR: [&str; 9] = [
    "rainbow_potion",
    "phantom_brew",
    "mirror_elixir",
    "potion_of_appearance",
    "jungleblood",
    "liquid_knowledge",
    "liquid_luck",
    "jar_of_charges",
    "starlight_potion",
];
/// Essences with the pack they belong to.
const ESSENCES: [(&str, &str); 14] = [
    ("Arcane", "arcane_essence"),
    ("Crystal", "crystal_essence"),
    ("Dark", "dark_essence"),
    ("Dragon", "dragon_essence"),
    ("Elven", "elf_essence"),
    ("Fairy", "fairy_essence"),
    ("Flame", "flame_essence"),
    ("Frosty", "frost_essence"),
    ("Goblin", "goblin_essence"),
    ("Holy", "holy_essence"),
    ("Moon", "moon_essence"),
    ("Storm", "storm_essence"),
    ("Vampire", "vampire_essence"),
    ("Witch", "witch_essence"),
];

impl PotionPool {
    /// Potions of the pool in the order the draw starts with.
    pub fn potions(self, packs: &[String]) -> Vec<&'static str> {
        match self {
            Self::Lesser => LESSER.to_vec(),
            Self::Vial => VIALS.to_vec(),
            Self::Regular => REGULAR.to_vec(),
            Self::Major => MAJOR.to_vec(),
            Self::Essence => packs
                .iter()
                .filter_map(|pack| {
                    let find = |(name, _): &&(&str, &str)| name.eq_ignore_ascii_case(pack);
                    Some(ESSENCES.iter().find(find)?.1)
                })
                .collect(),
        }
    }

    /// Draws a potion from this pool with 16 words per potion in it.
    pub fn draw(self, packs: &[String], rng: &mut impl Random) -> ProductRef {
        // An empty pool gives a Gold Vial.
        let id = shuffled_last(rng, &self.potions(packs)).unwrap_or("gold_vial");
        ProductRef::potion(id)
    }
}

/// Draws a random potion of any kind.
///
/// 1 in 500 is a Crownforge Brew. Of the others, 50% are vials, 30% regular potions, 15% lesser
/// potions or essences and 5% major potions.
pub fn draw_potion(packs: &[String], rng: &mut impl Random) -> ProductRef {
    if draws::inclusive(rng, 1, 500) == 500 {
        return ProductRef::potion("crownforge_brew");
    }
    let pool = match draws::int_up_to(rng, 99) {
        0..50 => PotionPool::Vial,
        50..80 => PotionPool::Regular,
        80..95 => match draws::choose_index(rng, 2) {
            Some(0) => PotionPool::Lesser,
            _ => PotionPool::Essence,
        },
        _ => PotionPool::Major,
    };
    pool.draw(packs, rng)
}

/// What a potion or candy does.
#[derive(Debug, Clone, PartialEq)]
pub enum Use {
    /// Adds to the numbers of the run.
    Run(Vec<(RunStat, i64)>),
    /// Changes the stats of an item.
    Item(StatChange),
    /// Shortens the cooldown of an item that takes longer than 1 second.
    Faster(f64),
    /// Adds a Type to an item.
    AddType(&'static str),
    /// Gives as much XP as the current level needs.
    Level,
    /// Raises an item with exactly this many stars by one.
    Star(u8),
    DoublePrice,
    /// Copies the item without its gains.
    Copy,
    /// Turns the item into a random one.
    Transform {
        same_rarity: bool,
    },
    /// Adds four copies of the item to the item pool of the run.
    Appearance,
    /// Sets the cooldown of an item to 100 seconds, or removes the bonus of an empty slot.
    Ink,
    /// Takes copies of an offer in the shop.
    TakeOffer(u8),
}

/// What a potion or candy does. `candies` counts the candies used before in the run.
///
/// `None` for anything that is neither.
pub fn effect_of(product: &ProductRef, candies: u32) -> Option<Use> {
    use RunStat::{
        CheapRerolls, FreeRerolls, Gold, Income, Luck, LuckyRerolls, MaxHp, ShockDamage, Xp,
    };
    let zero = StatChange::default();
    let run = |changes: &[(RunStat, i64)]| Use::Run(changes.to_vec());
    let level = f64::from(candies);
    let damage = |damage| StatChange { damage, ..zero };
    let crit = |crit| StatChange { crit, ..zero };
    let shield = |shield| StatChange { shield, ..zero };
    let heal = |heal| StatChange { heal, ..zero };
    let burn = |burn| StatChange { burn, ..zero };
    let poison = |poison| StatChange { poison, ..zero };
    let shock = |shock| StatChange { shock, ..zero };

    if product.kind == ProductKind::Candy {
        return Some(match product.id.as_str() {
            "candy_blueberry_burst" => run(&[(CheapRerolls, 1 + i64::from(candies))]),
            "candy_caramel" => Use::Item(heal(2.0 + 2.0 * level)),
            "candy_cherry_bite" => Use::Item(damage(3.0 + 3.0 * level)),
            "candy_liquorice" => Use::Item(shield(2.0 + 2.0 * level)),
            "candy_mint_drop" => run(&[(MaxHp, 100 + 25 * i64::from(candies))]),
            "candy_sunburst" => Use::Item(crit(4.0 + 2.0 * level)),
            _ => return None,
        });
    }
    if product.kind != ProductKind::Potion {
        return None;
    }
    let essence = ESSENCES.iter().find(|(_, id)| *id == product.id);
    if let Some((name, _)) = essence {
        return Some(Use::AddType(name));
    }
    Some(match product.id.as_str() {
        "beetle_potion" => run(&[(Gold, 20)]),
        "gold_vial" => run(&[(Gold, 8)]),
        "lesser_gold_potion" => run(&[(Gold, 4)]),
        "excellence_flask" => run(&[(Income, 10)]),
        "vaultkeeper_potion" => run(&[(Gold, 20), (Income, 10), (Xp, 8)]),
        "experience_vial" => run(&[(Xp, 12)]),
        "potion_of_experience" => run(&[(Xp, 20)]),
        "lesser_xp_potion" => run(&[(Xp, 4)]),
        "liquid_knowledge" => Use::Level,
        "health_vial" => run(&[(MaxHp, 150)]),
        "fortitude_potion" => run(&[(MaxHp, 400)]),
        "lesser_health_potion" => run(&[(MaxHp, 30)]),
        "holy_water" => run(&[(MaxHp, 15_000)]),
        "cloud_in_a_vial" => run(&[(FreeRerolls, 3)]),
        "cloud_in_a_bottle" => run(&[(FreeRerolls, 8)]),
        "lesser_cloud_potion" => run(&[(CheapRerolls, 1)]),
        "rainbow_potion" => run(&[(LuckyRerolls, 1)]),
        "small_luck_potion" => run(&[(Luck, 1)]),
        "liquid_luck" => run(&[(Luck, 3)]),
        "thunder_potion" => run(&[(ShockDamage, 20)]),
        "blood_flask" => Use::Item(StatChange { bleed: 1.0, ..zero }),
        "burn_vial" => Use::Item(burn(1.0)),
        "fire_bottle" => Use::Item(burn(2.0)),
        "poison_vial" => Use::Item(poison(1.0)),
        "flask_of_venom" => Use::Item(poison(2.0)),
        "jungleblood" => Use::Item(poison(8.0)),
        "shock_vial" => Use::Item(shock(1.0)),
        "shock_potion" => Use::Item(shock(3.0)),
        "damage_vial" => Use::Item(damage(3.0)),
        "wrath_potion" => Use::Item(damage(8.0)),
        "lesser_damage_potion" => Use::Item(damage(1.0)),
        "sharpness_oil" => Use::Item(StatChange {
            crit: 15.0,
            ..damage(4.0)
        }),
        "crit_vial" => Use::Item(crit(10.0)),
        "precision_flask" => Use::Item(crit(25.0)),
        "lesser_crit_potion" => Use::Item(crit(3.0)),
        "shield_vial" => Use::Item(shield(3.0)),
        "iron_potion" => Use::Item(shield(8.0)),
        "lesser_shield_potion" => Use::Item(shield(1.0)),
        "heal_vial" => Use::Item(heal(3.0)),
        "mending_serum" => Use::Item(heal(8.0)),
        "lesser_heal_potion" => Use::Item(heal(1.0)),
        "phantom_brew" => Use::Item(StatChange {
            multicast: 1.0,
            ..zero
        }),
        "jar_of_charges" => Use::Item(StatChange {
            charges: 1.0,
            ..zero
        }),
        "time_vial" => Use::Faster(0.2),
        "time_tonic" => Use::Faster(0.5),
        "starlight_potion" => Use::Star(0),
        "crownforge_brew" => Use::Star(2),
        "gold_plating" => Use::DoublePrice,
        "mirror_elixir" => Use::Copy,
        "morph_potion" => Use::Transform { same_rarity: false },
        "morph_vial" => Use::Transform { same_rarity: true },
        "potion_of_appearance" => Use::Appearance,
        "ink" => Use::Ink,
        "value_potion" => Use::TakeOffer(1),
        "royal_drops" => Use::TakeOffer(3),
        _ => return None,
    })
}

/// Items that a potion does nothing for until they have this many stars.
fn needs_stars(potion: &str, slug: &str) -> u8 {
    match (potion, slug) {
        ("blood_flask", "shardfang") | ("shock_vial" | "shock_potion", "skybolt") => 2,
        ("phantom_brew", "elvish_orb") => 3,
        _ => 0,
    }
}

impl<R: Random> Context<'_, R> {
    /// Uses up a potion or candy.
    pub fn use_product(&mut self, id: u64, target: Target) -> Result<(), RunError> {
        let owned = self.state.products.iter().position(|owned| owned.id == id);
        let index = owned.ok_or(RunError::UnknownItem(id))?;
        let product = self.state.products[index].product.clone();
        let effect = effect_of(&product, self.state.candies_used).ok_or(RunError::NotUsable)?;

        let item = match target {
            Target::Item(item) => Some(item),
            Target::None | Target::Slot(_) => None,
        };
        if let Some(item) = item {
            let item = self.state.owned(item)?;
            if item.state.star < needs_stars(&product.id, &item.state.slug) {
                return Err(RunError::InvalidTarget);
            }
        }
        self.apply_use(&effect, item, target)?;

        self.state.products.remove(index);
        if product.kind == ProductKind::Candy {
            self.state.candies_used += 1;
        }
        self.after_use(item)
    }

    fn apply_use(
        &mut self,
        effect: &Use,
        item: Option<u64>,
        target: Target,
    ) -> Result<(), RunError> {
        match effect {
            Use::Run(changes) => {
                for (stat, amount) in changes {
                    self.add(*stat, *amount)?;
                }
                return Ok(());
            }
            Use::Level => {
                let xp = crate::economy::xp_for_next_level(self.state.level);
                return self.gain_xp(xp);
            }
            Use::TakeOffer(copies) => {
                self.state
                    .pending
                    .push(Pending::TakeOffer { copies: *copies });
                return Ok(());
            }
            Use::Ink => {
                if let Target::Slot(slot) = target {
                    return self.clear_slot(slot);
                }
            }
            _ => {}
        }

        let id = item.ok_or(RunError::TargetNeeded)?;
        let owned = self.state.owned_mut(id)?;
        match effect {
            Use::Item(stats) => {
                if stats.charges > 0.0 && owned.state.stats.charges.is_none() {
                    return Err(RunError::InvalidTarget);
                }
                items::change(owned, stats);
            }
            Use::Faster(seconds) => {
                if owned.state.stats.cooldown <= 1.0 {
                    return Err(RunError::InvalidTarget);
                }
                owned.state.stats.cooldown -= seconds;
            }
            Use::AddType(name) => {
                if !owned.add_type(name, self.rules) {
                    return Err(RunError::InvalidTarget);
                }
            }
            Use::Star(star) => {
                if owned.state.star != *star {
                    return Err(RunError::InvalidTarget);
                }
                // A merge that follows gives no chest.
                let chests = std::mem::replace(&mut self.merge_chests, false);
                self.add_star(id)?;
                self.merge_chests = chests;
            }
            Use::DoublePrice => owned.state.stats.cost *= 2.0,
            Use::Copy => {
                let (slug, star) = (owned.state.slug.clone(), owned.state.star);
                let copy = self.state.add_item(&slug, star, self.rules)?;
                self.merge(copy)?;
            }
            Use::Transform { same_rarity } => {
                let slug = owned.state.slug.clone();
                let rarity = if *same_rarity {
                    let def = self.rules.items.get(&slug);
                    def.and_then(|def| RunPools::rarity_index(&def.rarity))
                        .ok_or(RunError::InvalidTarget)?
                } else {
                    draws::inclusive(self.rng, 1, 4) as usize - 1
                };
                self.transform(id, rarity)?;
            }
            Use::Appearance => {
                let slug = owned.state.slug.clone();
                self.state.add_to_pool(&slug, 4, self.rules)?;
            }
            Use::Ink => owned.state.stats.cooldown = 100.0,
            Use::Run(_) | Use::Level | Use::TakeOffer(_) => {}
        }
        Ok(())
    }

    /// Removes the bonus of an empty slot. The slot is the next one to get a new bonus.
    fn clear_slot(&mut self, slot: u8) -> Result<(), RunError> {
        let index = usize::from(slot);
        let kind = self.state.slots.get(index).ok_or(RunError::NoSuchSlot)?;
        if *kind == SlotKind::Normal || self.state.on_slot(index).is_some() {
            return Err(RunError::InvalidTarget);
        }
        self.state.set_slot(slot, SlotKind::Normal);
        self.state.free_slots.push(slot);
        Ok(())
    }

    /// Lets the owned items react to a used potion or candy.
    fn after_use(&mut self, target: Option<u64>) -> Result<(), RunError> {
        if let Some(item) = target.and_then(|id| self.state.item_mut(id)) {
            let item = &mut item.state;
            let star = usize::from(item.star);
            match item.slug.as_str() {
                "wand" => {
                    item.stats.multicast += [1.0, 2.0, 4.0, 4.0][star];
                    item.stats.damage += [0.0, 0.0, 0.0, 15.0][star];
                }
                "cauldron" => item.progress += 1.0,
                _ => {}
            }
        }
        for item in &mut self.state.items {
            let item = &mut item.state;
            if item.slug == "nightbloom" {
                let star = usize::from(item.star);
                item.stats.shield += [1.0, 2.0, 3.0, 10.0][star];
                item.stats.heal += [0.0, 0.0, 1.0, 10.0][star];
            }
        }
        if let Some(item) = target.and_then(|id| self.state.item_mut(id))
            && item.state.slug == "wicked_staff"
        {
            let item = &mut item.state;
            item.stats.damage += [5.0, 10.0, 15.0, 50.0][usize::from(item.star)];
        }

        let mut candle_damage = 0.0;
        for item in &mut self.state.items {
            let item = &mut item.state;
            if item.slug == "candle" && (item.star == 3 || item.stacks > 0.0) {
                candle_damage += [3.0, 6.0, 12.0, 20.0][usize::from(item.star)];
                if item.star < 3 {
                    item.stacks -= 1.0;
                }
            }
        }
        if candle_damage > 0.0 {
            let rules = self.rules;
            for item in &mut self.state.items {
                if item.state.slug != "candle" && item.has_type("Witch", rules) {
                    item.state.stats.damage += candle_damage;
                }
            }
        }
        Ok(())
    }
}
