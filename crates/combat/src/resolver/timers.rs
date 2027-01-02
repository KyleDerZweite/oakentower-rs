//! Timed steps of a frame: start of combat, multicast beats, cooldowns and damage over time.

use oakentower_model::SlotKind;
use oakentower_records::{EventKind, EventPhase, Observed, Side, VitalSnapshot};

use super::CombatEngine;
use crate::accounting::DamageChannel;
use crate::effects::{CombatSignal, find_facing_item};
use crate::mechanics::activation::soc_execution_count;
use crate::quirks::GameQuirk;
use crate::state::CombatState;
use crate::status::ShockTickResult;
use crate::timeline::ordering::ItemRef;
use crate::timeline::turns::TurnActor;
use crate::visuals::{EffectDraws, NUMBER_WORDS, start_of_combat_draws};

impl CombatEngine {
    /// Runs the Multicast beat of every item and the Shock timer of both towers in turn order.
    pub(super) fn on_beats_and_shock(&mut self) {
        if !self.state.in_combat
            && self.state.player.status_timers.shock_timer.is_none()
            && self.state.opponent.status_timers.shock_timer.is_none()
        {
            return;
        }
        for index in 0..self.beat_turns.len() {
            match self.beat_turns[index].actor {
                TurnActor::Item(item_ref) => self.on_multicast_beat(item_ref),
                TurnActor::Tower(side) => self.on_shock_tick(side),
                _ => {}
            }
        }
    }

    /// Advances the timer for queued multicast and trigger casts of one item.
    fn on_multicast_beat(&mut self, item_ref: ItemRef) {
        if !self.state.in_combat {
            return;
        }
        let clock = self.state.clock;
        let ItemRef { side, index, .. } = item_ref;
        let item = &mut self.state.tower_mut(side).items[index];
        if !item.active || !item.cast_queue.tick_multicast_beat() {
            return;
        }
        item.multicast_cast_index = item.multicast_cast_index.saturating_add(1);
        let rearms_after_cast = clock.quirks.has(GameQuirk::MulticastRearmsAfterCast);
        if !rearms_after_cast {
            item.cast_queue.arm_next_beat(clock);
        }
        self.activate_item(side, index);
        if rearms_after_cast {
            let item = &mut self.state.tower_mut(side).items[index];
            item.cast_queue.arm_next_beat(clock);
        }
    }

    /// Start-of-combat triggers.
    pub(super) fn on_start_of_combat(&mut self) {
        if !self.state.in_combat || !self.has_pending_soc {
            return;
        }
        let tick = self.state.tick;
        let mut any_remaining = false;
        for order_index in 0..self.item_order.len() {
            let item_ref = self.item_order[order_index];
            let soc_runs = {
                let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
                // An item created in this pass starts its own timer on the next tick.
                if item.profile.created_tick == Some(tick) {
                    if item.soc_timer.is_some() {
                        any_remaining = true;
                    }
                    continue;
                }
                let Some(rem) = item.soc_timer else {
                    continue;
                };
                let next = rem - 1.0;
                if next > 0.0 {
                    item.soc_timer = Some(next);
                    any_remaining = true;
                    0
                } else {
                    item.soc_timer = None;
                    if item.active && item.has_start_of_combat {
                        // The Night Slot does not double Nightquill's own passes.
                        let doubled =
                            item.slot_kind == SlotKind::Night && &*item.slug != "nightquill";
                        soc_execution_count(doubled)
                    } else {
                        0
                    }
                }
            };
            for idx in 0..soc_runs {
                if self.recorder.is_enabled() {
                    let vitals = self.state.vital_snapshot();
                    let it = &self.state.tower(item_ref.side).items[item_ref.index];
                    let cursor = self.prng_cursor();
                    self.recorder.push(
                        EventPhase::StartOfCombat,
                        item_ref.side,
                        || EventKind::Trigger {
                            source_instance_id: Observed::Observed(it.instance_id),
                            source_slug: Observed::Observed(it.slug.to_string()),
                            multicast_index: Observed::Observed(idx as u16),
                        },
                        vitals,
                        vitals,
                        cursor,
                    );
                }
                self.run_start_of_combat_effect(
                    EventPhase::StartOfCombat,
                    item_ref.side,
                    item_ref.index,
                );
            }
        }
        self.has_pending_soc = any_remaining;
        self.sort_new_items();
    }

    /// Runs one item's Start-of-Combat effect once and applies its tower-level results.
    pub(super) fn run_start_of_combat_effect(
        &mut self,
        phase: EventPhase,
        owner: Side,
        index: usize,
    ) {
        let it = &self.state.tower(owner).items[index];
        let (instance_id, star) = (it.instance_id, it.tier);
        if it.active && &*it.slug == "nightquill" {
            let rounds = crate::effects::nightquill_rounds(star);
            self.repeat_start_of_combat(phase, owner, rounds, false);
            return;
        }
        let effect = if self.config.exact_visuals {
            start_of_combat_draws(self.state.tower(owner), index)
        } else {
            EffectDraws::default()
        };
        // The effect comes before the shuffles that pick the new item.
        if &*self.state.tower(owner).items[index].slug == "wild_magic"
            && find_facing_item(&self.state, owner, index).is_some()
        {
            self.draw_visual(2);
        }
        let outcome = crate::effects::apply_start_of_combat_effect(&mut self.state, owner, index);
        self.draw_effect(owner, effect);
        let target_side = CombatState::opposing_side(owner);

        if outcome.bleed > 0.0 {
            self.apply_bleed(phase, owner, target_side, instance_id, outcome.bleed);
        }
        self.apply_poison(phase, owner, instance_id, outcome.poison);
        if outcome.damage > 0.0 {
            self.deal_ability_damage(phase, owner, target_side, instance_id, outcome.damage);
        }
        self.gain_shield(phase, owner, instance_id, outcome.shield);
    }

    /// Runs the Start-of-Combat effects of a tower again, one full pass over its items per round.
    /// Items on a Night Slot run twice in a row.
    pub(super) fn repeat_start_of_combat(
        &mut self,
        phase: EventPhase,
        owner: Side,
        rounds: u32,
        with_nightquill: bool,
    ) {
        for _ in 0..rounds {
            let mut order: Vec<usize> = (0..self.state.tower(owner).items.len()).collect();
            order.sort_by(|&a, &b| {
                let items = &self.state.tower(owner).items;
                items[b]
                    .instance_id
                    .cmp(&items[a].instance_id)
                    .then_with(|| b.cmp(&a))
            });
            for index in order {
                let it = &self.state.tower(owner).items[index];
                if &*it.slug == "nightquill" && !with_nightquill {
                    continue;
                }
                for _ in 0..soc_execution_count(it.slot_kind == SlotKind::Night) {
                    self.run_start_of_combat_effect(phase, owner, index);
                }
            }
        }
    }

    /// Advances projectile launch timers.
    pub(super) fn on_projectile_launch(&mut self) {
        if self.pending_launch_timers == 0 {
            return;
        }
        let clock = self.state.clock;
        for proj in &mut self.state.projectiles {
            if proj.active.advance_launch_timer(clock) {
                self.pending_launch_timers = self.pending_launch_timers.saturating_sub(1);
            }
        }
    }

    /// Counts down the cooldown of all items. A cooldown restarted later on this tick keeps its
    /// full length until the next one.
    pub(super) fn on_cooldown_countdown(&mut self) {
        let CombatState {
            player, opponent, ..
        } = &mut self.state;
        for item in player.items.iter_mut().chain(&mut opponent.items) {
            // Another item can shorten a timer to 0, which then stays there.
            if item.active
                && let Some(rem) = item.cooldown_timer.as_mut()
                && *rem > 0.0
            {
                *rem -= 1.0;
            }
        }
    }

    /// Expires active Freeze countdowns on all items.
    pub(super) fn on_freeze_expiry(&mut self) {
        for tower in [&mut self.state.player, &mut self.state.opponent] {
            if !tower.has_frozen {
                continue;
            }
            let mut any_frozen = false;
            for item in &mut tower.items {
                item.freeze.tick_timer();
                if item.freeze.is_frozen() {
                    any_frozen = true;
                }
            }
            tower.has_frozen = any_frozen;
        }
    }

    /// Burn status timer, skipping when frozen.
    pub(super) fn on_burn_tick(&mut self) {
        let clock = self.state.clock;
        for side in [Side::Opponent, Side::Player] {
            if self.state.tower(side).status_timers.burn_timer.is_none() {
                continue;
            }
            let opposing = CombatState::opposing_side(side);
            let before = self.snapshot_vitals();
            let shield = if self.config.exact_visuals {
                self.state.tower(side).health.shield
            } else {
                0.0
            };
            let (tower, enemy) = self.state.tower_and_enemy(side);
            let tick_res = if enemy.has_zeus {
                tower.status_timers.tick_burn(
                    &mut tower.statuses,
                    &mut tower.health,
                    tower.frozen,
                    clock,
                    enemy.active_zeus_stars(),
                )
            } else {
                tower.status_timers.tick_burn(
                    &mut tower.statuses,
                    &mut tower.health,
                    tower.frozen,
                    clock,
                    std::iter::empty(),
                )
            };
            if let Some(res) = tick_res {
                self.draw_hit(side, res.damage.requested, shield);
                self.credit_status(opposing, DamageChannel::Burn, res.damage.requested);
                self.state
                    .tower_mut(side)
                    .status_sources
                    .burn
                    .decay_to(res.remaining_burn);
                if self.recorder.is_enabled() {
                    let after = self.state.vital_snapshot();
                    let cursor = self.prng_cursor();
                    self.recorder.push(
                        EventPhase::StatusTick,
                        side,
                        || EventKind::StatusTick {
                            target_side: side,
                            status: "burn".to_owned(),
                            stacks: Observed::Observed(res.remaining_burn),
                            amount: Observed::Observed(res.damage.requested),
                        },
                        before,
                        after,
                        cursor,
                    );
                }
            }
        }
    }

    /// Poison status timer, bypassing Shield and skipping when frozen.
    pub(super) fn on_poison_tick(&mut self) {
        let clock = self.state.clock;
        for side in [Side::Opponent, Side::Player] {
            if self.state.tower(side).status_timers.poison_timer.is_none() {
                continue;
            }
            let before = self.snapshot_vitals();
            let tick_res = {
                let tower = self.state.tower_mut(side);
                tower.status_timers.tick_poison(
                    &mut tower.statuses,
                    &mut tower.health,
                    tower.frozen,
                    clock,
                )
            };
            if let Some(res) = tick_res {
                // Poison never breaks off pieces.
                self.draw_visual(NUMBER_WORDS);
                self.credit_status(
                    CombatState::opposing_side(side),
                    DamageChannel::Poison,
                    res.damage.requested,
                );
                if self.recorder.is_enabled() {
                    let after = self.state.vital_snapshot();
                    let cursor = self.prng_cursor();
                    self.recorder.push(
                        EventPhase::StatusTick,
                        side,
                        || EventKind::StatusTick {
                            target_side: side,
                            status: "poison".to_owned(),
                            stacks: Observed::Observed(res.remaining_poison),
                            amount: Observed::Observed(res.damage.requested),
                        },
                        before,
                        after,
                        cursor,
                    );
                }
                self.signal(
                    EventPhase::StatusTick,
                    CombatState::opposing_side(side),
                    CombatSignal::PoisonTriggered,
                );
            }
        }
    }

    /// Shock status timer of one tower, skipping when frozen.
    fn on_shock_tick(&mut self, side: Side) {
        if self.state.tower(side).status_timers.shock_timer.is_none() {
            return;
        }
        let clock = self.state.clock;
        let before = if self.recorder.is_enabled() || self.config.exact_visuals {
            self.state.vital_snapshot()
        } else {
            VitalSnapshot::default()
        };
        let (tower, enemy) = self.state.tower_and_enemy(side);
        let shock_dmg = tower.shock_damage;
        let tick_res = if enemy.has_zeus {
            tower.status_timers.tick_shock(
                &mut tower.statuses,
                &mut tower.health,
                shock_dmg,
                tower.frozen,
                clock,
                enemy.active_zeus_stars(),
            )
        } else {
            tower.status_timers.tick_shock(
                &mut tower.statuses,
                &mut tower.health,
                shock_dmg,
                tower.frozen,
                clock,
                std::iter::empty(),
            )
        };
        if let Some(res) = tick_res {
            self.report_shock(EventPhase::StatusTick, side, res, before);
        }
    }

    /// Credits, records and signals one Shock event on `side`.
    pub(super) fn report_shock(
        &mut self,
        phase: EventPhase,
        side: Side,
        event: ShockTickResult,
        before: VitalSnapshot,
    ) {
        let owner = CombatState::opposing_side(side);
        let damage = event.trigger_damage_total + event.detonation_damage;
        if self.config.exact_visuals {
            self.draw_discharge(side, event, before);
        }
        self.credit_status(owner, DamageChannel::Shock, damage);
        self.state
            .tower_mut(side)
            .status_sources
            .shock
            .decay_to(event.remaining_shock);
        self.record_status_damage(phase, side, "shock", event.remaining_shock, damage, before);
        for _ in 0..event.triggers_fired {
            self.signal(phase, owner, CombatSignal::ShockTriggered);
        }
    }
}
