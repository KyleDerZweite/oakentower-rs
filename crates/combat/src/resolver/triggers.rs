//! What item abilities do after a cast, a hit or a signal.

use oakentower_records::{EventKind, EventPhase, Observed, Side, VitalSnapshot};

use super::{CastPayload, CombatEngine, SELF_INFLICTED};
use crate::accounting::DamageChannel;
use crate::effects::{
    CombatSignal, EFFECT_ON_CRIT, TriggerOutcome, apply_reactions_inline, signal_bit,
};
use crate::mechanics::damage::{apply_direct_damage, apply_poison_damage};
use crate::quirks::GameQuirk;
use crate::state::CombatState;
use crate::status::{StatusKind, discharge_shock};
use crate::timeline::ordering::ItemRef;
use crate::visuals::{AMETHYST_BOW_DRAWS, NUMBER_WORDS};

impl CombatEngine {
    /// Applies the tower-level results of an on-trigger ability.
    pub(super) fn apply_trigger_outcome(
        &mut self,
        payload: &CastPayload,
        source_idx: usize,
        outcome: TriggerOutcome,
    ) {
        let (owner, target_side) = (payload.owner, payload.target_side);
        if outcome.bleed > 0.0 {
            if self.config.exact_visuals
                && self.state.tower(owner).items[source_idx].slug == "amethyst_bow"
            {
                self.draw_effect(owner, AMETHYST_BOW_DRAWS);
            }
            self.apply_bleed(
                EventPhase::Trigger,
                owner,
                target_side,
                payload.instance_id,
                outcome.bleed,
            );
        }
        if outcome.self_poison > 0.0 {
            let vitals = self.snapshot_vitals();
            let clock = self.state.clock;
            let tower = self.state.tower_mut(owner);
            tower
                .status_timers
                .apply_poison(&mut tower.statuses, outcome.self_poison, clock);
            tower
                .status_sources
                .poison
                .add(SELF_INFLICTED, outcome.self_poison);
            if self.recorder.is_enabled() {
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::Trigger,
                    owner,
                    || EventKind::StatusApply {
                        source_instance_id: Observed::Observed(payload.instance_id),
                        target_side: owner,
                        status: "poison".to_owned(),
                        stacks: Observed::Observed(outcome.self_poison),
                    },
                    vitals,
                    vitals,
                    cursor,
                );
            }
            let quirks = self.state.clock.quirks;
            if quirks.has(GameQuirk::MugOfBockCountsAsEnemyPoison) {
                let signal = CombatSignal::DebuffApplied {
                    kind: StatusKind::Poison,
                    stacks: outcome.self_poison,
                    source: SELF_INFLICTED,
                };
                self.signal(EventPhase::Trigger, target_side, signal);
            }
        }
        for _ in 0..outcome.poison_triggers {
            self.trigger_poison_damage(owner, target_side);
        }
        let phase = EventPhase::Trigger;
        let source = payload.instance_id;
        if outcome.bonus_damage > 0.0 {
            self.deal_ability_damage(phase, owner, target_side, source, outcome.bonus_damage);
        }
        // All extra hits use the Bleed that is left after the normal hit.
        let bleed = self.state.tower(target_side).statuses.bleed;
        for _ in 0..outcome.bleed_hits {
            self.deal_bleed_damage(owner, target_side, source, bleed);
        }
        self.gain_shield(phase, owner, source, outcome.shield);
        // These do not depend on the Lifesteal of the item itself.
        for _ in 0..outcome.extra_lifesteals {
            self.apply_lifesteal(phase, owner, source, outcome.lifesteal_damage);
        }
        for &kind in outcome.repeated_debuffs {
            let items = &self.state.tower(owner).items;
            let Some(it) = items.iter().find(|it| it.instance_id == source) else {
                return;
            };
            match kind {
                StatusKind::Bleed => {
                    let stacks = it.effective_bleed();
                    if stacks > 0.0 {
                        self.apply_bleed(phase, owner, target_side, source, stacks);
                    }
                }
                StatusKind::Burn => self.apply_burn(phase, owner, source, it.effective_burn()),
                StatusKind::Poison => {
                    self.apply_poison(phase, owner, source, it.effective_poison());
                }
                StatusKind::Shock => {
                    self.apply_shock(phase, owner, source, it.effective_shock());
                }
            }
        }
    }

    /// Causes up to `limit` Shock events after a hit.
    ///
    /// If the enemy has more stacks than that, the regular Shock timer starts again. Otherwise the
    /// events stop once their number reaches the stacks that are left: 4 stacks allow 2 of 4 events.
    /// Hits without such events leave the timer alone.
    pub(super) fn discharge_after_hit(&mut self, target_side: Side, limit: u32) {
        if limit == 0 {
            return;
        }
        let clock = self.state.clock;
        let starting_stacks = self.state.tower(target_side).statuses.shock;
        let enough = starting_stacks > f64::from(limit);
        for event in 0..limit {
            let stacks = self.state.tower(target_side).statuses.shock;
            if stacks < 1.0 || (!enough && f64::from(event) >= stacks) {
                break;
            }
            let before = if self.recorder.is_enabled() || self.config.exact_visuals {
                self.state.vital_snapshot()
            } else {
                VitalSnapshot::default()
            };
            let (tower, enemy) = self.state.tower_and_enemy(target_side);
            let result = if enemy.has_zeus {
                discharge_shock(
                    &mut tower.statuses,
                    &mut tower.health,
                    tower.shock_damage,
                    enemy.active_zeus_stars(),
                )
            } else {
                discharge_shock(
                    &mut tower.statuses,
                    &mut tower.health,
                    tower.shock_damage,
                    std::iter::empty(),
                )
            };
            self.report_shock(EventPhase::ProjectileImpact, target_side, result, before);
        }
        if enough {
            let tower = self.state.tower_mut(target_side);
            tower.status_timers.restart_shock(&tower.statuses, clock);
        }
    }

    /// Deals the current Poison damage once without touching the Poison timer.
    fn trigger_poison_damage(&mut self, owner: Side, target_side: Side) {
        let before = self.snapshot_vitals();
        let tower = self.state.tower_mut(target_side);
        let stacks = tower.statuses.poison;
        if stacks < 1.0 {
            return;
        }
        apply_poison_damage(&mut tower.health, stacks);
        self.credit_status(owner, DamageChannel::Poison, stacks);
        self.draw_visual(NUMBER_WORDS);
        let phase = EventPhase::Trigger;
        self.record_status_damage(phase, target_side, "poison", stacks, stacks, before);
        self.signal(phase, owner, CombatSignal::PoisonTriggered);
    }

    /// Lets the items of `owner` respond to `signal` and applies their results.
    pub(super) fn signal(&mut self, phase: EventPhase, owner: Side, signal: CombatSignal) {
        // The game draws the answers to a cast after its Crit roll. See `draw_reactions`.
        if self.config.exact_visuals && !matches!(signal, CombatSignal::Triggered { .. }) {
            self.draw_reactions(owner, signal);
        }
        if self.state.tower(owner).reaction_mask & signal_bit(signal) == 0 {
            return;
        }
        let before = self.snapshot_vitals();
        let outcomes = apply_reactions_inline(&mut self.state, owner, signal);
        self.record_vital_change(phase, owner, "reaction", before);
        let target_side = CombatState::opposing_side(owner);
        for &outcome in outcomes.as_slice() {
            let source = outcome.source_instance_id;
            if outcome.shield > 0.0 {
                self.add_shield(phase, owner, source, outcome.shield);
            }
            if outcome.bleed > 0.0 {
                self.add_bleed_stacks(phase, owner, target_side, source, outcome.bleed);
            }
            if outcome.orb_damage > 0.0 {
                self.count_damage(owner, source, outcome.orb_damage);
                self.launch_orb(owner, source, outcome.orb_damage);
            }
        }
    }

    /// Deals ability damage that is not an item hit, so Bleed and Crits do not apply.
    pub(super) fn deal_ability_damage(
        &mut self,
        phase: EventPhase,
        owner: Side,
        target_side: Side,
        source_instance_id: u64,
        damage: f64,
    ) {
        self.count_damage(owner, source_instance_id, damage);
        self.credit_hit(owner, source_instance_id, damage, 0.0);
        self.deal_extra_damage(phase, owner, target_side, source_instance_id, damage);
    }

    /// Deals the Bleed damage of a hit once more.
    fn deal_bleed_damage(&mut self, owner: Side, target_side: Side, source: u64, damage: f64) {
        if damage > 0.0 {
            self.credit_hit(owner, source, 0.0, damage);
            self.deal_extra_damage(EventPhase::Trigger, owner, target_side, source, damage);
        }
    }

    /// Applies and records damage. The caller credits it.
    fn deal_extra_damage(
        &mut self,
        phase: EventPhase,
        owner: Side,
        target_side: Side,
        source_instance_id: u64,
        damage: f64,
    ) {
        let before = self.snapshot_vitals();
        if self.config.exact_visuals {
            self.draw_hit(
                target_side,
                damage,
                self.state.tower(target_side).health.shield,
            );
        }
        let dmg_res =
            apply_direct_damage(&mut self.state.tower_mut(target_side).health, damage, true);
        self.state.tower_mut(owner).total_damage_dealt += dmg_res.requested;
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                || EventKind::DirectDamage {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side,
                    amount: Observed::Observed(dmg_res.requested),
                    is_crit: Observed::Observed(false),
                    shield_absorbed: Observed::Observed(dmg_res.shield_absorbed),
                },
                before,
                after,
                cursor,
            );
        }
    }

    /// Executioner kills an enemy tower whose HP fell to its threshold, once per fight.
    pub(super) fn step_executioner(&mut self, item_ref: ItemRef) {
        let owner = item_ref.side;
        if !crate::effects::can_execute(&self.state, owner, item_ref.index) {
            return;
        }
        let before = self.snapshot_vitals();
        // An execution always breaks off the most pieces.
        self.draw_hit(CombatState::opposing_side(owner), f64::INFINITY, 0.0);
        let target = self.state.tower_mut(CombatState::opposing_side(owner));
        let executed = std::mem::take(&mut target.health.hp);
        let it = &mut self.state.tower_mut(owner).items[item_ref.index];
        it.trigger_count = 1;
        it.totals.damage += executed;
        self.record_vital_change(EventPhase::Trigger, owner, "executioner", before);
    }

    /// Runs the abilities that respond to a critical cast.
    pub(super) fn respond_to_crit(
        &mut self,
        owner: Side,
        source_idx: usize,
        source_instance_id: u64,
    ) {
        if self.state.tower(owner).items[source_idx].effect_flags & EFFECT_ON_CRIT != 0 {
            crate::effects::apply_on_crit_effect(&mut self.state, owner, source_instance_id);
        }
        self.signal(EventPhase::Trigger, owner, CombatSignal::Crit);
    }
}
