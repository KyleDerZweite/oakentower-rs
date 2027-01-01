//! Damage and healing totals per item, and the events of a fight.

use oakentower_records::{EventKind, EventPhase, Observed, Side, VitalSnapshot};

use super::CombatEngine;
use crate::accounting::DamageChannel;

impl CombatEngine {
    /// Counts damage for the result screen. Projectiles count on launch, not when they hit.
    pub(super) fn count_damage(&mut self, owner: Side, source_instance_id: u64, damage: f64) {
        if let Some(totals) = self.state.tower_mut(owner).totals_mut(source_instance_id) {
            totals.damage += damage;
        }
    }

    /// Counts a heal or Lifesteal for the result screen.
    pub(super) fn count_heal(&mut self, owner: Side, source_instance_id: u64, heal: f64) {
        if let Some(totals) = self.state.tower_mut(owner).totals_mut(source_instance_id) {
            totals.heal += heal;
        }
    }

    /// Credits a hit to its item and the Bleed bonus to the items that applied Bleed.
    pub(super) fn credit_hit(
        &mut self,
        owner: Side,
        source_instance_id: u64,
        direct: f64,
        bleed_bonus: f64,
    ) {
        self.state.tower_mut(owner).damage_ledger.credit(
            source_instance_id,
            DamageChannel::Direct,
            direct,
        );
        self.credit_status(owner, DamageChannel::Bleed, bleed_bonus);
    }

    /// Credits debuff damage on the enemy of `owner` to the items that applied the stacks.
    pub(super) fn credit_status(&mut self, owner: Side, channel: DamageChannel, damage: f64) {
        if damage <= 0.0 {
            return;
        }
        let (tower, enemy) = self.state.tower_and_enemy(owner);
        let sources = &enemy.status_sources;
        let sources = match channel {
            DamageChannel::Direct => return,
            DamageChannel::Bleed => &sources.bleed,
            DamageChannel::Burn => &sources.burn,
            DamageChannel::Poison => &sources.poison,
            DamageChannel::Shock => &sources.shock,
        };
        for (instance_id, share) in sources.split(damage) {
            tower.damage_ledger.credit(instance_id, channel, share);
        }
    }

    /// Records HP and Shield changes an ability made outside of hits and heals.
    pub(super) fn record_vital_change(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source: &str,
        before: VitalSnapshot,
    ) {
        if !self.recorder.is_enabled() {
            return;
        }
        let after = self.state.vital_snapshot();
        if before == after {
            return;
        }
        let cursor = self.prng_cursor();
        self.recorder.push(
            phase,
            owner,
            || EventKind::Custom {
                name: "ability".to_owned(),
                value: Observed::Unavailable,
                note: source.to_owned(),
            },
            before,
            after,
            cursor,
        );
    }

    pub(super) fn record_status_damage(
        &mut self,
        phase: EventPhase,
        target_side: Side,
        status: &str,
        stacks: f64,
        amount: f64,
        before: VitalSnapshot,
    ) {
        if !self.recorder.is_enabled() {
            return;
        }
        let after = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        self.recorder.push(
            phase,
            target_side,
            || EventKind::StatusTick {
                target_side,
                status: status.to_owned(),
                stacks: Observed::Observed(stacks),
                amount: Observed::Observed(amount),
            },
            before,
            after,
            cursor,
        );
    }
}
