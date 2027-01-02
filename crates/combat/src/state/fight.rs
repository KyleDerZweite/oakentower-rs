//! Combat fight state.

use super::random::CombatRandom;
use crate::effects::TransformPools;
use crate::mechanics::overtime::SuddenDeathState;
use crate::state::projectile::CombatProjectile;
use crate::state::tower::TowerCombatState;
use crate::timeline::tick::Clock;
use oakentower_records::{
    CombatEvent, ItemSample, Observed, OutcomeWinner, Side, TickSample, TowerSample, VitalSnapshot,
};
use std::sync::Arc;

/// Complete deterministic state of a single combat encounter.
#[derive(Debug, Clone)]
pub struct CombatState {
    pub clock: Clock,
    pub rng: CombatRandom,
    pub tick: u32,
    pub order: u32,
    /// Victory-check delay counter.
    pub result_check_delay: f64,
    pub in_combat: bool,
    /// Copy of [`SimConfig::exact_visuals`](crate::SimConfig::exact_visuals) for the effects.
    pub exact_visuals: bool,
    /// Post-combat freeze countdown armed when combat ends.
    pub freeze_combat_timer: Option<f64>,
    pub player: TowerCombatState,
    pub opponent: TowerCombatState,
    /// Packs of the run. Empty if unknown, then random Types prefer no pack.
    pub run_packs: Arc<[String]>,
    /// Items Wild Magic can create. Without them, it does nothing.
    pub transform_pools: Option<Arc<TransformPools>>,
    /// Day of the run, which sets the bonus of the slots.
    pub day: u16,
    /// Creation order of the next item created during the fight.
    pub next_creation_order: u64,
    /// Set when an item was replaced, until the engine has sorted the items again.
    pub order_changed: bool,
    pub projectiles: Vec<CombatProjectile>,
    pub next_projectile_id: u64,
    pub sudden_death: SuddenDeathState,
    pub sudden_death_tick_count: u32,
    pub winner: Option<OutcomeWinner>,
    pub tie_breaker_used: bool,
    pub events: Vec<CombatEvent>,
}

impl CombatState {
    /// Captures the current HP and shield vitals of both towers.
    pub fn vital_snapshot(&self) -> VitalSnapshot {
        VitalSnapshot {
            player_hp: Observed::Observed(self.player.health.hp),
            player_shield: Observed::Observed(self.player.health.shield),
            opponent_hp: Observed::Observed(self.opponent.health.hp),
            opponent_shield: Observed::Observed(self.opponent.health.shield),
        }
    }

    /// Captures both towers and the random state after `self.tick`.
    pub fn tick_sample(&self) -> TickSample {
        let sample = |tower: &TowerCombatState| TowerSample {
            hp: Observed::Observed(tower.health.hp),
            max_hp: Observed::Observed(tower.max_hp),
            shield: Observed::Observed(tower.health.shield),
            bleed: Observed::Observed(tower.statuses.bleed),
            burn: Observed::Observed(tower.statuses.burn),
            poison: Observed::Observed(tower.statuses.poison),
            shock: Observed::Observed(tower.statuses.shock),
        };
        let items = self.player.items.iter().chain(&self.opponent.items);
        let items = items.map(|item| ItemSample {
            instance_id: item.instance_id,
            cooldown_ticks: item.cooldown_timer.into(),
            freeze_ticks: Observed::Observed(item.freeze.remaining_frames.unwrap_or(0.0)),
            charges: item.charges_left.into(),
            damage: Observed::Observed(item.effective_damage()),
        });
        let (words, cursor) = self.rng.snapshot();
        TickSample {
            tick: self.tick,
            prng_words: Observed::Observed(words),
            prng_cursor: Observed::Observed(cursor as u8),
            player: sample(&self.player),
            opponent: sample(&self.opponent),
            items: items.collect(),
        }
    }

    pub fn tower(&self, side: Side) -> &TowerCombatState {
        match side {
            Side::Player => &self.player,
            Side::Opponent => &self.opponent,
            _ => &self.player,
        }
    }

    pub fn tower_mut(&mut self, side: Side) -> &mut TowerCombatState {
        match side {
            Side::Player => &mut self.player,
            Side::Opponent => &mut self.opponent,
            _ => &mut self.player,
        }
    }

    /// The tower of `side` and its enemy.
    pub(crate) fn tower_and_enemy(
        &mut self,
        side: Side,
    ) -> (&mut TowerCombatState, &mut TowerCombatState) {
        match side {
            Side::Opponent => (&mut self.opponent, &mut self.player),
            _ => (&mut self.player, &mut self.opponent),
        }
    }

    /// Returns the opposing combatant [`Side`] for `Player` / `Opponent`.
    pub const fn opposing_side(side: Side) -> Side {
        match side {
            Side::Player => Side::Opponent,
            Side::Opponent => Side::Player,
            other => other,
        }
    }
}
