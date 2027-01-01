//! Per-tower combat state.

use std::fmt;

use crate::accounting::{DamageLedger, FightReward, ItemTotals, StatusSources};
use crate::mechanics::critical::sapphire_crit_multiplier;
use crate::mechanics::damage::Health;
use crate::state::item::CombatItem;
use crate::status::{BASE_SHOCK_DAMAGE, StatusPools, StatusTimers};
use oakentower_model::BoardSlot;
use oakentower_records::Side;

/// Runtime combat state for one tower (`Player` or `Opponent`).
#[derive(Clone)]
pub struct TowerCombatState {
    pub side: Side,
    pub health: Health,
    pub max_hp: f64,
    pub statuses: StatusPools,
    pub status_timers: StatusTimers,
    /// Damage of each Shock trigger on this tower, a stat of the enemy.
    pub shock_damage: f64,
    /// Level of the tower. `None` if unknown.
    pub level: Option<f64>,
    /// Set by the Chosen perk (`perk4`).
    pub heal_can_crit: bool,
    /// Set by the Turtle perk (`perk6`).
    pub shield_can_crit: bool,
    pub frozen: bool,
    pub slots: Vec<BoardSlot>,
    /// Equipped items sorted by ascending [`crate::mechanics::targeting::ItemOrderKey`].
    pub items: Vec<CombatItem>,
    pub total_damage_dealt: f64,
    pub total_defense: f64,
    pub starting_max_hp: f64,
    /// Permanent increase of the Shock damage this tower deals.
    pub shock_damage_gain: f64,
    /// Gold this tower's items earned in the fight.
    pub gold_gain: f64,
    /// Potions and items queued during the fight for delivery afterwards.
    pub rewards: Vec<FightReward>,
    /// Damage dealt by this tower's items.
    pub damage_ledger: DamageLedger,
    /// Items that applied the debuffs on this tower.
    pub status_sources: StatusSources,
    /// Bitmask of [`crate::effects::CombatSignal`] variants that any item on this tower reacts to.
    pub(crate) reaction_mask: u8,
    pub(crate) has_sapphire: bool,
    pub(crate) has_zeus: bool,
    pub(crate) has_blazing_bull: bool,
    pub(crate) has_red_rose: bool,
    pub(crate) has_midas_diary: bool,
    pub(crate) has_cutlass: bool,
    pub(crate) has_tempest: bool,
    /// True while at least one item on this tower may have an active Freeze timer.
    pub(crate) has_frozen: bool,
}

impl fmt::Debug for TowerCombatState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Exhaustive destructuring ensures any new field must be listed here.
        let Self {
            side,
            health,
            max_hp,
            statuses,
            status_timers,
            shock_damage,
            level,
            heal_can_crit,
            shield_can_crit,
            frozen,
            slots,
            items,
            total_damage_dealt,
            total_defense,
            starting_max_hp,
            shock_damage_gain,
            gold_gain,
            rewards,
            damage_ledger,
            status_sources,
            // Derived caches omitted so Debug reflects pure simulation state.
            reaction_mask: _,
            has_sapphire: _,
            has_zeus: _,
            has_blazing_bull: _,
            has_red_rose: _,
            has_midas_diary: _,
            has_cutlass: _,
            has_tempest: _,
            has_frozen: _,
        } = self;
        f.debug_struct("TowerCombatState")
            .field("side", side)
            .field("health", health)
            .field("max_hp", max_hp)
            .field("statuses", statuses)
            .field("status_timers", status_timers)
            .field("shock_damage", shock_damage)
            .field("level", level)
            .field("heal_can_crit", heal_can_crit)
            .field("shield_can_crit", shield_can_crit)
            .field("frozen", frozen)
            .field("slots", slots)
            .field("items", items)
            .field("total_damage_dealt", total_damage_dealt)
            .field("total_defense", total_defense)
            .field("starting_max_hp", starting_max_hp)
            .field("shock_damage_gain", shock_damage_gain)
            .field("gold_gain", gold_gain)
            .field("rewards", rewards)
            .field("damage_ledger", damage_ledger)
            .field("status_sources", status_sources)
            .finish()
    }
}

impl TowerCombatState {
    pub fn new(side: Side, hp: f64, max_hp: f64, shield: f64) -> Self {
        Self {
            side,
            health: Health { hp, shield },
            max_hp,
            statuses: StatusPools::default(),
            status_timers: StatusTimers::new(),
            shock_damage: BASE_SHOCK_DAMAGE,
            level: None,
            heal_can_crit: false,
            shield_can_crit: false,
            frozen: false,
            slots: Vec::new(),
            items: Vec::new(),
            total_damage_dealt: 0.0,
            total_defense: 0.0,
            starting_max_hp: max_hp,
            shock_damage_gain: 0.0,
            gold_gain: 0.0,
            rewards: Vec::new(),
            damage_ledger: DamageLedger::default(),
            status_sources: StatusSources::default(),
            reaction_mask: 0,
            has_sapphire: false,
            has_zeus: false,
            has_blazing_bull: false,
            has_red_rose: false,
            has_midas_diary: false,
            has_cutlass: false,
            has_tempest: false,
            has_frozen: false,
        }
    }

    /// Recomputes slug-only tower caches after setup or a Wild Magic replacement.
    pub(crate) fn refresh_item_caches(&mut self) {
        self.reaction_mask = 0;
        self.has_sapphire = false;
        self.has_zeus = false;
        self.has_blazing_bull = false;
        self.has_red_rose = false;
        self.has_midas_diary = false;
        self.has_cutlass = false;
        self.has_tempest = false;
        for it in &self.items {
            self.reaction_mask |= it.reaction_mask;
            match it.slug.as_str() {
                "frozen_jaw" | "sapphire" => self.has_sapphire = true,
                "staff_of_zeus" => self.has_zeus = true,
                "blazing_bull" => self.has_blazing_bull = true,
                "red_rose" => self.has_red_rose = true,
                "midas_diary" => self.has_midas_diary = true,
                "cutlass" => self.has_cutlass = true,
                "tempest" => self.has_tempest = true,
                _ => {}
            }
        }
    }

    /// Current Crit multiplier of this tower, skipping the item scan when no Sapphire is equipped.
    #[inline]
    pub(crate) fn crit_multiplier(&self) -> f64 {
        if !self.has_sapphire {
            2.0
        } else {
            sapphire_crit_multiplier(self.active_sapphire_stars())
        }
    }

    /// Result screen totals of the item with `instance_id`.
    pub(crate) fn totals_mut(&mut self, instance_id: u64) -> Option<&mut ItemTotals> {
        let mut items = self.items.iter_mut();
        let item = items.find(|it| it.instance_id == instance_id)?;
        Some(&mut item.totals)
    }

    /// Star tiers of active friendly Sapphire items.
    pub fn active_sapphire_stars(&self) -> impl Iterator<Item = u8> {
        self.items
            .iter()
            .filter(|it| it.active && (it.slug == "frozen_jaw" || it.slug == "sapphire"))
            .map(|it| it.tier)
    }

    /// Star tiers of active friendly Staff of Zeus items.
    pub fn active_zeus_stars(&self) -> impl Iterator<Item = u8> {
        self.items
            .iter()
            .filter(|it| it.active && it.slug == "staff_of_zeus")
            .map(|it| it.tier)
    }
}
