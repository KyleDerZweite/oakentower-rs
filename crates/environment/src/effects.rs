//! Applies catalog effects to a run.

use oakentower_catalog::{DiscoveryPool, RunEffect, RunRule, RunStat, SideEvent, StatChange};
use oakentower_model::{ProductKind, ProductRef, SlotKind};
use oakentower_rng::{Random, draws};

use crate::economy;
use crate::items;
use crate::state::{OwnedProduct, Phase, RunError, RunState};
use crate::{Rules, draws::shuffle};

/// A choice between products that the player gets one of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Discovery {
    pub pool: DiscoveryPool,
    /// Added to the chosen item.
    pub stats: StatChange,
    /// The chosen item stays locked.
    pub locked: bool,
}

/// Something that happens next and needs the shop, a merge or the player.
///
/// The caller carries it out, changes the state and removes it from [`RunState::pending`].
#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    /// The player owns another copy of the item with the same star level.
    Merge {
        item: u64,
    },
    Discover(Discovery),
    /// A shop with seven potions. With `steal`, one of them is free and nothing is for sale.
    PotionShop {
        steal: bool,
    },
    /// The player takes this many copies of an offer in the shop for free.
    TakeOffer {
        copies: u8,
    },
    /// The player is offered a product for free on day 14.
    Fountain(ProductRef),
    SideEvent(SideEvent),
}

/// Everything the rules need while they change a run.
pub(crate) struct Context<'a, R> {
    pub state: &'a mut RunState,
    pub rules: &'a Rules,
    pub rng: &'a mut R,
}

impl<R: Random> Context<'_, R> {
    /// Applies effects in order. `target` is the item the player chose.
    pub fn apply_all(
        &mut self,
        effects: &[RunEffect],
        target: Option<u64>,
    ) -> Result<(), RunError> {
        effects
            .iter()
            .try_for_each(|effect| self.apply(effect, target))
    }

    fn apply(&mut self, effect: &RunEffect, target: Option<u64>) -> Result<(), RunError> {
        match effect {
            RunEffect::Add { stat, amount } => self.add(*stat, i64::from(*amount))?,
            RunEffect::SetLives { amount } => self.state.lives = *amount,
            RunEffect::MaxHpPercent { percent } => {
                let change = self.state.max_hp as f64 * f64::from(*percent) / 100.0;
                self.state.max_hp += change.round_ties_even() as i64;
            }
            RunEffect::Item {
                item,
                star,
                stats,
                types,
                random_types,
            } => {
                self.gain_item(item, *star, stats, types, *random_types)?;
            }
            RunEffect::Product { product, count } => {
                for _ in 0..*count {
                    self.gain_product(product)?;
                }
            }
            RunEffect::RandomProducts { from, count } => {
                for _ in 0..*count {
                    if let Some(product) = draws::choose(self.rng, from) {
                        self.gain_product(product)?;
                    }
                }
            }
            RunEffect::PoolItem { rarity, star } => {
                let pool = self
                    .state
                    .pools
                    .of_rarity(rarity)
                    .ok_or_else(|| RunError::UnknownRecord(rarity.clone()))?;
                if let Some(slug) = crate::draws::shuffled_last(self.rng, pool) {
                    self.gain_item(&slug, *star, &StatChange::default(), &[], 0)?;
                }
            }
            RunEffect::Slot { slot, count } => {
                for _ in 0..*count {
                    self.state.gain_slot(slot.clone());
                }
            }
            RunEffect::FillSlots { from } => {
                while !self.state.free_slots.is_empty() {
                    let Some(slot) = draws::choose(self.rng, from) else {
                        break;
                    };
                    self.state.gain_slot(slot.clone());
                }
            }
            RunEffect::Discover {
                pool,
                stats,
                locked,
            } => self.state.pending.push(Pending::Discover(Discovery {
                pool: *pool,
                stats: *stats,
                locked: *locked,
            })),
            RunEffect::UnlockItems => {
                for item in self.state.items_mut() {
                    item.locked = false;
                }
            }
            RunEffect::ChangeAll { stats, any_type } => {
                self.state.change_all(stats, any_type, self.rules);
            }
            RunEffect::ChangeTarget { stats, types, .. } => {
                let item = self
                    .state
                    .owned_mut(target.ok_or(RunError::TargetNeeded)?)?;
                items::change(item, stats);
                for name in types {
                    item.add_type(name, self.rules);
                }
            }
            RunEffect::UpgradeTarget { cost, .. } => {
                let target = target.ok_or(RunError::TargetNeeded)?;
                self.state.pay(i64::from(*cost))?;
                self.add_star(target)?;
            }
            RunEffect::Wish => {
                let target = target.ok_or(RunError::TargetNeeded)?;
                self.state.owned_mut(target)?.wished = true;
            }
            RunEffect::AddToPool { item, count } => {
                self.state.pools.add(item, *count, self.rules)?;
            }
            RunEffect::ChooseBlessing { cost } => {
                self.state.pay(i64::from(*cost))?;
                self.offer_blessings()?;
            }
            RunEffect::PotionShop { steal } => self
                .state
                .pending
                .push(Pending::PotionShop { steal: *steal }),
            RunEffect::Rule { rule } => {
                self.state.rules.insert(*rule);
            }
            RunEffect::SideEvent { event } => {
                self.state.pending.push(Pending::SideEvent(*event));
            }
        }
        Ok(())
    }

    /// Returns an error if the effects cannot be applied with this target, before anything
    /// is drawn.
    pub fn check(&self, effects: &[RunEffect], target: Option<u64>) -> Result<(), RunError> {
        let mut cost = 0;
        for effect in effects {
            if effect.needs_target() {
                let item = self.state.owned(target.ok_or(RunError::TargetNeeded)?)?;
                let allowed = match effect {
                    RunEffect::ChangeTarget { any_type, .. } => {
                        any_type.is_empty()
                            || any_type.iter().any(|name| item.has_type(name, self.rules))
                    }
                    RunEffect::UpgradeTarget { rarities, .. } => {
                        let def = self.rules.items.get(&item.slug);
                        item.star < 2 && def.is_some_and(|def| rarities.contains(&def.rarity))
                    }
                    _ => item.star == 2,
                };
                if !allowed {
                    return Err(RunError::InvalidTarget);
                }
            }
            if let RunEffect::UpgradeTarget { cost: price, .. }
            | RunEffect::ChooseBlessing { cost: price } = effect
            {
                cost += i64::from(*price);
            }
        }
        self.state.can_pay(cost)
    }

    pub fn add(&mut self, stat: RunStat, amount: i64) -> Result<(), RunError> {
        let count = |value: &mut u32| *value = value.saturating_add_signed(amount as i32);
        let state = &mut *self.state;
        match stat {
            RunStat::Gold => state.gold += amount,
            RunStat::Income => state.income += amount,
            RunStat::Xp => self.gain_xp(amount)?,
            RunStat::DailyXp => state.daily_xp = amount,
            RunStat::MaxHp => state.max_hp += amount,
            RunStat::DailyMaxHp => state.daily_max_hp += amount,
            RunStat::Lives => {
                let lives = i64::from(state.lives) + amount;
                state.lives = lives.clamp(0, i64::from(economy::MAX_LIVES)) as u8;
            }
            RunStat::Luck => state.luck = (state.luck + amount).min(economy::MAX_LUCK),
            RunStat::FreeRerolls => count(&mut state.free_rerolls),
            RunStat::DailyFreeRerolls => count(&mut state.daily_free_rerolls),
            RunStat::CheapRerolls => count(&mut state.cheap_rerolls),
            RunStat::LuckyRerolls => count(&mut state.lucky_rerolls),
            RunStat::RerollDiscount => state.reroll_discount += amount,
            RunStat::ShockDamage => state.shock_damage += amount,
        }
        Ok(())
    }

    /// Adds XP and goes through every level it reaches.
    pub fn gain_xp(&mut self, amount: i64) -> Result<(), RunError> {
        self.state.xp += amount;
        while self.state.xp >= economy::xp_for_next_level(self.state.level) {
            self.state.xp -= economy::xp_for_next_level(self.state.level);
            self.state.level += 1;
            self.state.income += economy::INCOME_PER_LEVEL;
            for item in self.state.items_mut() {
                if item.slug == "lunar_codex" {
                    item.stats.multicast += [1.0, 2.0, 4.0, 4.0][usize::from(item.star)];
                    if item.star == 3 {
                        item.stats.damage += 25.0;
                    }
                }
            }
            (self.state.max_hp, self.state.levels_past_cap) = economy::level_up_max_hp(
                self.state.max_hp,
                self.state.level,
                self.state.levels_past_cap,
            );
            self.perk_level()?;
        }
        Ok(())
    }

    /// Gains an item, potion, candy or chest.
    pub fn gain_product(&mut self, product: &ProductRef) -> Result<(), RunError> {
        if product.kind == ProductKind::Item {
            self.gain_item(&product.id, 0, &StatChange::default(), &[], 0)?;
        } else {
            self.state.add_product(product.clone());
        }
        Ok(())
    }

    /// Draws two of the blessings and lets the player choose.
    fn offer_blessings(&mut self) -> Result<(), RunError> {
        let count = self.rules.blessings()?.len();
        let mut order: Vec<usize> = (0..count).collect();
        shuffle(self.rng, &mut order);
        order.reverse();
        order.truncate(2);
        self.state.phase = Phase::Blessing { offered: order };
        Ok(())
    }
}

impl RunState {
    /// Adds a potion, candy, chest or present to the products. Returns its ID.
    pub fn add_product(&mut self, product: ProductRef) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.products.push(OwnedProduct { id, product });
        id
    }

    /// Gives the next free slot a bonus. Nothing happens if no slot is free.
    pub fn gain_slot(&mut self, kind: SlotKind) {
        if let Some(slot) = self.free_slots.pop() {
            self.set_slot(slot, kind);
        }
    }

    pub(crate) fn set_slot(&mut self, slot: u8, kind: SlotKind) {
        self.pandora_copies[usize::from(slot)] = u8::from(kind == SlotKind::Pandora);
        self.slots[usize::from(slot)] = kind;
    }

    pub(crate) fn can_pay(&self, cost: i64) -> Result<(), RunError> {
        if cost > 0 && cost > self.gold {
            return Err(RunError::NotEnoughGold);
        }
        Ok(())
    }

    pub(crate) fn pay(&mut self, cost: i64) -> Result<(), RunError> {
        self.can_pay(cost)?;
        self.gold -= cost;
        Ok(())
    }

    pub fn has_rule(&self, rule: RunRule) -> bool {
        self.rules.contains(&rule)
    }
}
