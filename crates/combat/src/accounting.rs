//! Per-source damage totals and permanent stat gains.

use std::sync::Arc;

use oakentower_model::ItemStats;
use oakentower_records::Side;

use crate::state::{CombatItem, CombatState};

/// Damage dealt by one item, split by how it landed. Sudden Death is never included.
///
/// Totals use the damage dealt before Shield absorption and include overkill.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceDamage {
    pub instance_id: u64,
    pub slug: Arc<str>,
    /// Melee, projectile and ability hits without the Bleed bonus.
    pub direct: f64,
    /// Bonus damage from Bleed stacks this item applied, on any friendly hit.
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
}

impl Default for SourceDamage {
    fn default() -> Self {
        Self {
            instance_id: 0,
            slug: Arc::from(""),
            direct: 0.0,
            bleed: 0.0,
            burn: 0.0,
            poison: 0.0,
            shock: 0.0,
        }
    }
}

impl SourceDamage {
    pub fn total(&self) -> f64 {
        self.direct + self.bleed + self.burn + self.poison + self.shock
    }
}

/// Damage channel credited to an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageChannel {
    Direct,
    Bleed,
    Burn,
    Poison,
    Shock,
}

/// Running damage totals for the items of one tower.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DamageLedger {
    entries: Vec<SourceDamage>,
}

impl DamageLedger {
    pub(crate) fn register(&mut self, instance_id: u64, slug: Arc<str>) {
        self.entries.push(SourceDamage {
            instance_id,
            slug,
            ..SourceDamage::default()
        });
    }

    /// Names the item that now has this ID, after Wild Magic replaced the old one.
    pub(crate) fn rename(&mut self, instance_id: u64, slug: Arc<str>) {
        let mut entries = self.entries.iter_mut();
        if let Some(entry) = entries.find(|e| e.instance_id == instance_id) {
            entry.slug = slug;
        }
    }

    pub(crate) fn credit(&mut self, instance_id: u64, channel: DamageChannel, amount: f64) {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.instance_id == instance_id)
        else {
            return;
        };
        *match channel {
            DamageChannel::Direct => &mut entry.direct,
            DamageChannel::Bleed => &mut entry.bleed,
            DamageChannel::Burn => &mut entry.burn,
            DamageChannel::Poison => &mut entry.poison,
            DamageChannel::Shock => &mut entry.shock,
        } += amount;
    }

    pub fn entries(&self) -> &[SourceDamage] {
        &self.entries
    }

    pub fn total(&self) -> f64 {
        self.entries.iter().map(SourceDamage::total).sum()
    }
}

/// Which items applied the stacks of one debuff on a tower.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StackSources {
    stacks: Vec<(u64, f64)>,
}

impl StackSources {
    pub(crate) fn add(&mut self, instance_id: u64, amount: f64) {
        match self.stacks.iter_mut().find(|(id, _)| *id == instance_id) {
            Some((_, stacks)) => *stacks += amount,
            None => self.stacks.push((instance_id, amount)),
        }
    }

    /// Splits `damage` by stack share.
    pub(crate) fn split(&self, damage: f64) -> impl Iterator<Item = (u64, f64)> {
        let total: f64 = self.stacks.iter().map(|(_, stacks)| stacks).sum();
        let stacks = if total <= 0.0 { &[] } else { &self.stacks[..] };
        stacks
            .iter()
            .map(move |(id, stacks)| (*id, damage * stacks / total))
    }

    /// Shrinks every share evenly to `remaining` stacks after decay.
    pub(crate) fn decay_to(&mut self, remaining: f64) {
        let total: f64 = self.stacks.iter().map(|(_, stacks)| stacks).sum();
        if remaining <= 0.0 || total <= 0.0 {
            self.stacks.clear();
            return;
        }
        for (_, stacks) in &mut self.stacks {
            *stacks *= remaining / total;
        }
    }
}

/// Debuff stack sources on one tower.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatusSources {
    pub(crate) burn: StackSources,
    pub(crate) poison: StackSources,
    pub(crate) bleed: StackSources,
    pub(crate) shock: StackSources,
}

/// Totals the result screen shows for one item, counted from the start of the fight.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ItemTotals {
    /// Casts, including every Multicast repeat. Start-of-Combat effects are not casts.
    pub triggers: u32,
    /// Damage of casts and item abilities before Shield, including overkill.
    ///
    /// Damage from Bleed, Burn, Poison and Shock is not part of it. A ranged item counts its
    /// damage when it fires. [`SourceDamage`] splits the damage that landed instead.
    pub damage: f64,
    /// Shield given to the item's own tower.
    pub shield: f64,
    /// Heals and Lifesteal before the limit of max HP.
    pub heal: f64,
}

/// Item stats that persist after a fight.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PermanentStats {
    pub cooldown: f64,
    pub damage: f64,
    pub crit: f64,
    pub shield: f64,
    pub heal: f64,
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
    pub multicast: f64,
}

impl PermanentStats {
    /// Reads the current permanent stats of `item`, without bonuses that end with the fight.
    pub fn of(item: &CombatItem) -> Self {
        Self {
            cooldown: item.base_cooldown,
            damage: item.base_damage,
            crit: item.base_crit,
            shield: item.base_shield,
            heal: item.base_heal,
            bleed: item.base_bleed,
            burn: item.base_burn,
            poison: item.base_poison,
            shock: item.base_shock,
            multicast: f64::from(item.base_multicast),
        }
    }

    pub fn minus(self, start: Self) -> Self {
        Self {
            cooldown: self.cooldown - start.cooldown,
            damage: self.damage - start.damage,
            crit: self.crit - start.crit,
            shield: self.shield - start.shield,
            heal: self.heal - start.heal,
            bleed: self.bleed - start.bleed,
            burn: self.burn - start.burn,
            poison: self.poison - start.poison,
            shock: self.shock - start.shock,
            multicast: self.multicast - start.multicast,
        }
    }

    pub fn is_zero(&self) -> bool {
        *self == Self::default()
    }

    /// Applies this permanent stat delta to `stats` in place.
    pub fn apply(&self, stats: &mut ItemStats) {
        stats.cooldown = (stats.cooldown + self.cooldown).max(0.0);
        stats.damage += self.damage;
        stats.crit += self.crit;
        stats.shield += self.shield;
        stats.heal += self.heal;
        stats.bleed += self.bleed;
        stats.burn += self.burn;
        stats.poison += self.poison;
        stats.shock += self.shock;
        stats.multicast = (stats.multicast + self.multicast).max(0.0);
    }
}

/// Permanent stat change of one item since the start of combat.
#[derive(Debug, Clone, PartialEq)]
pub struct PermanentGain {
    pub instance_id: u64,
    pub slug: String,
    /// Final minus starting stats. A negative cooldown is a faster item.
    pub delta: PermanentStats,
}

impl PermanentGain {
    pub fn is_zero(&self) -> bool {
        self.delta.is_zero()
    }

    /// Applies this permanent stat delta to `stats` in place.
    pub fn apply(&self, stats: &mut ItemStats) {
        self.delta.apply(stats);
    }
}

/// Potion pool that a fight reward draws from after combat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PotionRewardPool {
    Lesser,
    Vial,
    Regular,
    /// Unrestricted random potion selection, including essences and Crownforge Brew.
    Any,
}

/// Random item pool that a fight reward draws from after combat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemRewardPool {
    /// One of the five Forge Blades: Astralis, A Thousand Cuts, Black Rose, Molten Core, Harbinger.
    ForgeBlade,
}

/// A reward that an item earned during combat and delivers afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FightReward {
    /// Draw `count` random potions from `pool`.
    Potion { pool: PotionRewardPool, count: u32 },
    /// Gain `count` plain (0-star) copies of the item with slug `slug`.
    Item { slug: String, count: u32 },
    /// Draw `count` random items from `pool`.
    RandomItem { pool: ItemRewardPool, count: u32 },
}

/// Replacement created by Wild Magic during combat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemTransform {
    /// Instance ID of the item slot that was transformed.
    pub instance_id: u64,
    /// Slug of the replacement item at the end of the fight.
    pub slug: String,
    /// Star level (`0..=3`) of the replacement item.
    pub star: u8,
}

/// Damage and permanent gains of one side.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SideSummary {
    pub damage_by_source: Vec<SourceDamage>,
    /// Leaves out items that Wild Magic created, because the ID belongs to the old item.
    pub permanent_gains: Vec<PermanentGain>,
    /// Permanent increase of the damage each Shock trigger deals.
    pub shock_damage_gain: f64,
    pub max_hp_gain: f64,
    /// Gold the items earned.
    pub gold_gain: f64,
    /// Potions and items earned during the fight, in the order they were queued.
    pub rewards: Vec<FightReward>,
    /// Items that Wild Magic replaced during the fight, with their final slug and star.
    pub transforms: Vec<ItemTransform>,
}

impl SideSummary {
    pub fn total_damage(&self) -> f64 {
        self.damage_by_source.iter().map(SourceDamage::total).sum()
    }
}

/// Damage and permanent gains of both sides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CombatSummary {
    pub player: SideSummary,
    pub opponent: SideSummary,
}

impl CombatSummary {
    /// Reads the totals from the current state. Works during and after a fight.
    pub fn from_state(state: &CombatState) -> Self {
        let side = |side: Side| {
            let tower = state.tower(side);
            SideSummary {
                damage_by_source: tower.damage_ledger.entries().to_vec(),
                permanent_gains: tower
                    .items
                    .iter()
                    .filter(|item| item.profile.created_tick.is_none())
                    .map(|item| PermanentGain {
                        instance_id: item.instance_id,
                        slug: item.slug.to_string(),
                        delta: PermanentStats::of(item).minus(item.profile.starting_stats),
                    })
                    .collect(),
                shock_damage_gain: tower.shock_damage_gain,
                max_hp_gain: tower.max_hp - tower.starting_max_hp,
                gold_gain: tower.gold_gain,
                rewards: tower.rewards.clone(),
                transforms: tower
                    .items
                    .iter()
                    .filter(|item| item.profile.created_tick.is_some())
                    .map(|item| ItemTransform {
                        instance_id: item.instance_id,
                        slug: item.slug.to_string(),
                        star: item.tier,
                    })
                    .collect(),
            }
        };
        Self {
            player: side(Side::Player),
            opponent: side(Side::Opponent),
        }
    }
}
