//! Per-tower combat state.

use crate::accounting::{DamageLedger, FightReward, ItemTotals, StatusSources};
use crate::mechanics::damage::Health;
use crate::state::item::CombatItem;
use crate::status::{BASE_SHOCK_DAMAGE, StatusPools, StatusTimers};
use oakentower_model::BoardSlot;
use oakentower_records::Side;

/// Runtime combat state for one tower (`Player` or `Opponent`).
#[derive(Debug, Clone)]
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
