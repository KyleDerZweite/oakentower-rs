//! Applies catalog effects to a run.

use oakentower_catalog::{DiscoveryPool, RunEffect, RunRule, RunStat, SideEvent, StatChange};
use oakentower_model::{ProductKind, ProductRef, SlotKind};
use oakentower_rewards::{OpenContext, RarityPools, open_chest, open_present};
use oakentower_rng::{
    Random,
    draws::{self, shuffle},
};

use crate::Rules;
use crate::economy;
use crate::items;
use crate::potions::PotionPool;
use crate::state::{OwnedProduct, Phase, RunError, RunState};

/// Rewards on display. The player takes one of them with
/// [`Action::TakeReward`](crate::Action::TakeReward).
#[derive(Debug, Clone, PartialEq)]
pub struct Reward {
    /// From left to right.
    pub offers: Vec<ProductRef>,
    /// Added to the chosen item.
    pub stats: StatChange,
    /// The chosen item stays locked.
    pub locked: bool,
    /// The chosen item joins the item pools of the run.
    pub joins_pool: bool,
}

/// Something that happens next and needs a choice or the shop.
///
/// Except for [`Pending::Reward`], the caller carries it out, changes the state and removes it
/// from [`RunState::pending`].
#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    Reward(Reward),
    /// The player discovers an item of the Type that most owned items have. It needs the item
    /// lists of each Type in game order, which are not known.
    DiscoverMostOwnedType,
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
    /// Merges give a chest. They do not at the start of a day.
    pub merge_chests: bool,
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
                if let Some(item) = crate::draws::shuffled_last(self.rng, pool) {
                    self.gain_item(&item.id, *star, &StatChange::default(), &[], 0)?;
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
            } => self.discover(*pool, *stats, *locked)?,
            RunEffect::UnlockItems => {
                for item in &mut self.state.items {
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
                self.state.add_to_pool(item, *count, self.rules)?;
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
                        let def = self.rules.items.get(&item.state.slug);
                        item.state.star < 2 && def.is_some_and(|def| rarities.contains(&def.rarity))
                    }
                    _ => item.state.star == 2,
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
            for item in &mut self.state.items {
                let item = &mut item.state;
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

    /// Offers three different entries of a pool, which takes 16 words per entry.
    fn discover(
        &mut self,
        pool: DiscoveryPool,
        stats: StatChange,
        locked: bool,
    ) -> Result<(), RunError> {
        let mut pool = match pool {
            DiscoveryPool::RareItems => self.state.pools.items[1].clone(),
            DiscoveryPool::LegendaryItems => self.state.pools.items[3].clone(),
            DiscoveryPool::RegularPotions => {
                let ids = PotionPool::Regular.potions(&self.state.packs);
                ids.into_iter().map(ProductRef::potion).collect()
            }
            DiscoveryPool::MostOwnedType => {
                self.state.pending.push(Pending::DiscoverMostOwnedType);
                return Ok(());
            }
        };
        shuffle(self.rng, &mut pool);
        // Shards are only for Duos.
        let offers = pool.into_iter().rev();
        let offers = offers.filter(|product| !product.id.ends_with("_shard"));
        self.state.pending.push(Pending::Reward(Reward {
            offers: offers.take(3).collect(),
            stats,
            locked,
            joins_pool: false,
        }));
        Ok(())
    }

    /// Opens a chest or present and puts its offers on display.
    pub fn open(&mut self, id: u64) -> Result<(), RunError> {
        let product = self.state.take_product(id)?;
        let packs: Vec<&str> = self.state.packs.iter().map(String::as_str).collect();
        let [common, rare, epic, legendary] = &self.state.pools.items;
        let context = OpenContext {
            pools: RarityPools {
                common,
                rare,
                epic,
                legendary,
            },
            active_packs: &packs,
            treasure_perk: self.state.has_rule(RunRule::ExtraChestOffer),
            midas_goblets: self.state.has_rule(RunRule::MidasGoblets),
        };
        let unknown = || RunError::UnknownRecord(product.id.clone());
        let offers = match product.kind {
            ProductKind::Chest => {
                let chest = self.rules.chests.get(&product.id).ok_or_else(unknown)?;
                open_chest(self.rng, chest, &context)?
            }
            ProductKind::Present => {
                let present = self.rules.presents.get(&product.id).ok_or_else(unknown)?;
                open_present(self.rng, present, &context)?
            }
            _ => return Err(RunError::NotUsable),
        };
        let offers = offers.as_slice().to_vec();
        self.state.pending.push(Pending::Reward(Reward {
            offers,
            stats: StatChange::default(),
            locked: false,
            joins_pool: product == ProductRef::new(ProductKind::Chest, "backpack"),
        }));
        Ok(())
    }

    /// Takes one offer of the reward that has waited longest.
    pub fn take_reward(&mut self, choice: usize) -> Result<(), RunError> {
        let pending = &mut self.state.pending;
        let index = pending.iter().position(|p| matches!(p, Pending::Reward(_)));
        let Some(Pending::Reward(reward)) = index.map(|index| pending.remove(index)) else {
            return Err(RunError::NoSuchOption);
        };
        let product = reward.offers.get(choice).cloned();
        let product = product.ok_or(RunError::NoSuchOption)?;
        if product.kind != ProductKind::Item {
            return self.gain_product(&product);
        }
        if reward.joins_pool {
            self.state.pools.items[2].push(product.clone());
        }
        if reward.locked {
            let id = self.state.add_item(&product.id, 0, self.rules)?;
            self.state.owned_mut(id)?.locked = true;
            return Ok(());
        }
        self.gain_item(&product.id, 0, &reward.stats, &[], 0)?;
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

    /// Adds copies of an item to the item pools.
    pub(crate) fn add_to_pool(
        &mut self,
        item: &str,
        count: u8,
        rules: &Rules,
    ) -> Result<(), RunError> {
        let def = rules.items.get(item);
        let def = def.ok_or_else(|| RunError::UnknownRecord(item.to_owned()))?;
        if self.pools.add_copies(item, &def.rarity, count) {
            Ok(())
        } else {
            Err(RunError::InvalidTarget)
        }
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
