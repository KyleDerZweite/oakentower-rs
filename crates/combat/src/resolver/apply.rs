//! Shield, healing and status effects that an item gives or inflicts.

use oakentower_records::{EventKind, EventPhase, Observed, Side};

use super::CombatEngine;
use crate::effects::CombatSignal;
use crate::mechanics::critical::scale_crit_value;
use crate::mechanics::healing::{apply_heal, lifesteal_amount};
use crate::mechanics::shield::apply_shield;
use crate::quirks::GameQuirk;
use crate::state::CombatState;
use crate::status::{StatusKind, status_vfx_draw};
use crate::visuals::{NUMBER_WORDS, VITALITY_WORDS};

impl CombatEngine {
    /// Applies Bleed and lets friendly items respond to it.
    pub(super) fn apply_bleed(
        &mut self,
        phase: EventPhase,
        owner: Side,
        target_side: Side,
        source_instance_id: u64,
        stacks: f64,
    ) {
        self.add_bleed_stacks(phase, owner, target_side, source_instance_id, stacks);
        self.signal(
            phase,
            owner,
            CombatSignal::DebuffApplied {
                kind: StatusKind::Bleed,
                stacks,
                source: source_instance_id,
            },
        );
    }

    /// Adds Bleed stacks and records which item applied them.
    pub(super) fn add_bleed_stacks(
        &mut self,
        phase: EventPhase,
        owner: Side,
        target_side: Side,
        source_instance_id: u64,
        stacks: f64,
    ) {
        let before = self.snapshot_vitals();
        let target = self.state.tower_mut(target_side);
        target.statuses.bleed += stacks;
        target.status_sources.bleed.add(source_instance_id, stacks);
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::StatusApply {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side,
                    status: "bleed".to_owned(),
                    stacks: Observed::Observed(stacks),
                },
                before,
                after,
                cursor,
            );
        }
    }

    pub(super) fn add_shield(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source_instance_id: u64,
        shield: f64,
    ) {
        let before = self.snapshot_vitals();
        apply_shield(&mut self.state.tower_mut(owner).health, shield);
        let tower = self.state.tower_mut(owner);
        if let Some(totals) = tower.totals_mut(source_instance_id) {
            totals.shield += shield;
        }
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::ShieldGain {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side: owner,
                    amount: Observed::Observed(shield),
                },
                before,
                after,
                cursor,
            );
        }
    }

    /// Shield of a cast. It can only Crit with the Turtle perk.
    pub(super) fn shield_with_crit(&self, owner: Side, shield: f64, is_crit: bool) -> f64 {
        let can_crit = self.state.tower(owner).shield_can_crit;
        self.scale_if(is_crit && can_crit, owner, shield)
    }

    /// Heal of a cast. It can only Crit with the Chosen perk.
    pub(super) fn heal_with_crit(&self, owner: Side, heal: f64, is_crit: bool) -> f64 {
        let can_crit = self.state.tower(owner).heal_can_crit;
        self.scale_if(is_crit && can_crit, owner, heal)
    }

    /// Multiplies `value` with the current Crit multiplier of `owner` if `crits`.
    pub(super) fn scale_if(&self, crits: bool, owner: Side, value: f64) -> f64 {
        if crits {
            scale_crit_value(value, self.state.tower(owner).crit_multiplier())
        } else {
            value
        }
    }

    /// Heals the tower of `owner` once for a share of `damage`.
    pub(super) fn apply_lifesteal(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source: u64,
        damage: f64,
    ) {
        let ls = lifesteal_amount(damage);
        if ls <= 0.0 {
            return;
        }
        // Of several Red Roses only the last one in turn order counts, even if another is stronger.
        let new_max_hp = if self.state.tower(owner).has_red_rose {
            let quirks = self.state.clock.quirks;
            let shares = if quirks.has(GameQuirk::RedRoseSharesAreHigher) {
                [0.2, 0.4, 0.6, 0.8]
            } else {
                [0.2, 0.3, 0.4, 0.8]
            };
            let mut roses = self.state.tower(owner).items.iter().rev();
            let rose = roses.find(|it| it.active && &*it.slug == "red_rose");
            let share = rose.map_or(0.0, |it| shares[usize::from(it.tier)]);
            (ls * share).round_ties_even()
        } else {
            0.0
        };
        let before = self.snapshot_vitals();
        let tower = self.state.tower_mut(owner);
        // The heal comes first, so the higher maximum only helps later ones.
        apply_heal(&mut tower.health, ls);
        tower.max_hp += new_max_hp;
        self.count_heal(owner, source, ls);
        self.draw_visual(NUMBER_WORDS);
        self.use_vitality_charge(owner, source, ls);
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::Heal {
                    source_instance_id: Observed::Observed(source),
                    target_side: owner,
                    amount: Observed::Observed(ls),
                },
                before,
                after,
                cursor,
            );
        }
        self.signal(phase, owner, CombatSignal::Lifestole { source });
    }

    /// Gives Shield to the tower of `owner`.
    pub(super) fn gain_shield(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source_instance_id: u64,
        shield: f64,
    ) {
        if shield <= 0.0 {
            return;
        }
        self.add_shield(phase, owner, source_instance_id, shield);
        self.signal(phase, owner, CombatSignal::ShieldGained);
    }

    /// Raises max HP by the first four heals of an item on a Vitality Slot.
    fn use_vitality_charge(&mut self, owner: Side, source: u64, heal: f64) {
        let tower = self.state.tower_mut(owner);
        let mut items = tower.items.iter_mut();
        if let Some(it) = items.find(|it| it.instance_id == source && it.vitality_charges > 0) {
            it.vitality_charges -= 1;
            tower.max_hp += heal;
            self.draw_visual(VITALITY_WORDS);
        }
    }

    /// Heals the tower of `owner`. HP can exceed the maximum until the tower is clamped.
    pub(super) fn gain_heal(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source_instance_id: u64,
        heal: f64,
    ) {
        if heal <= 0.0 {
            return;
        }
        let before = self.snapshot_vitals();
        apply_heal(&mut self.state.tower_mut(owner).health, heal);
        self.count_heal(owner, source_instance_id, heal);
        self.draw_visual(NUMBER_WORDS);
        self.use_vitality_charge(owner, source_instance_id, heal);
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::Heal {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side: owner,
                    amount: Observed::Observed(heal),
                },
                before,
                after,
                cursor,
            );
        }
        self.signal(
            phase,
            owner,
            CombatSignal::Healed {
                source: source_instance_id,
            },
        );
    }

    /// Applies Burn to the enemy of `owner`.
    pub(super) fn apply_burn(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source_instance_id: u64,
        burn: f64,
    ) {
        if burn <= 0.0 {
            return;
        }
        let clock = self.state.clock;
        let target_side = CombatState::opposing_side(owner);
        let before = self.snapshot_vitals();
        let has_bull = self.state.tower(owner).has_blazing_bull;
        let extra_burn: f64 = if has_bull {
            self.state
                .tower(owner)
                .items
                .iter()
                .filter(|it| it.active && &*it.slug == "blazing_bull" && it.tier == 2)
                .count() as f64
                * 5.0
        } else {
            0.0
        };
        let total_burn = burn + extra_burn;
        let mut zeus_stars = [0u8; 6];
        let mut zeus_len = 0usize;
        let target_burn = self.state.tower(target_side).statuses.burn;
        if target_burn < 1.0 && target_burn + total_burn >= 1.0 {
            // Only used for the first interval. Later intervals follow the Staffs of `owner`.
            let staff_side = if clock
                .quirks
                .has(GameQuirk::FirstBurnIntervalUsesOpponentStaff)
            {
                Side::Opponent
            } else {
                owner
            };
            let staff_tower = self.state.tower(staff_side);
            if staff_tower.has_zeus {
                for star in staff_tower.active_zeus_stars() {
                    if zeus_len < zeus_stars.len() {
                        zeus_stars[zeus_len] = star;
                        zeus_len += 1;
                    }
                }
            }
        }
        {
            let target = self.state.tower_mut(target_side);
            target.status_timers.apply_burn(
                &mut target.statuses,
                total_burn,
                clock,
                zeus_stars[..zeus_len].iter().copied(),
            );
            target
                .status_sources
                .burn
                .add(source_instance_id, total_burn);
        }
        if has_bull {
            for it in &mut self.state.tower_mut(owner).items {
                if it.active && &*it.slug == "blazing_bull" {
                    let mult = if it.tier == 0 { 1.0 } else { 2.0 };
                    let gain = total_burn * mult;
                    if it.tier >= 3 {
                        it.base_shield += gain;
                    } else {
                        it.shield_bonus += gain;
                    }
                }
            }
        }
        if self.draws_estimated_visuals() {
            let _ = status_vfx_draw(self.state.rng.cosmetic());
        }
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::StatusApply {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side,
                    status: "burn".to_owned(),
                    stacks: Observed::Observed(total_burn),
                },
                before,
                after,
                cursor,
            );
        }
        self.signal(
            phase,
            owner,
            CombatSignal::DebuffApplied {
                kind: StatusKind::Burn,
                stacks: total_burn,
                source: source_instance_id,
            },
        );
    }

    /// Applies Poison to the enemy of `owner`.
    pub(super) fn apply_poison(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source_instance_id: u64,
        poison: f64,
    ) {
        if poison <= 0.0 {
            return;
        }
        let clock = self.state.clock;
        let target_side = CombatState::opposing_side(owner);
        let before = self.snapshot_vitals();
        {
            let target = self.state.tower_mut(target_side);
            target
                .status_timers
                .apply_poison(&mut target.statuses, poison, clock);
            target.status_sources.poison.add(source_instance_id, poison);
        }
        if self.draws_estimated_visuals() {
            let _ = status_vfx_draw(self.state.rng.cosmetic());
        }
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::StatusApply {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side,
                    status: "poison".to_owned(),
                    stacks: Observed::Observed(poison),
                },
                before,
                after,
                cursor,
            );
        }
        self.signal(
            phase,
            owner,
            CombatSignal::DebuffApplied {
                kind: StatusKind::Poison,
                stacks: poison,
                source: source_instance_id,
            },
        );
    }

    /// Applies Shock to the enemy of `owner`.
    pub(super) fn apply_shock(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source_instance_id: u64,
        shock: f64,
    ) {
        if shock <= 0.0 {
            return;
        }
        let clock = self.state.clock;
        let target_side = CombatState::opposing_side(owner);
        let before = self.snapshot_vitals();
        {
            let target = self.state.tower_mut(target_side);
            target
                .status_timers
                .apply_shock(&mut target.statuses, shock, clock);
            target.status_sources.shock.add(source_instance_id, shock);
        }
        if self.draws_estimated_visuals() {
            let _ = status_vfx_draw(self.state.rng.cosmetic());
        }
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::StatusApply {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side,
                    status: "shock".to_owned(),
                    stacks: Observed::Observed(shock),
                },
                before,
                after,
                cursor,
            );
        }
        self.signal(
            phase,
            owner,
            CombatSignal::DebuffApplied {
                kind: StatusKind::Shock,
                stacks: shock,
                source: source_instance_id,
            },
        );
    }
}
