//! Combat simulation engine.

use std::sync::Arc;

use oakentower_catalog::TypedItemCatalog;
use oakentower_model::SlotKind;
use oakentower_otfr::{EventKind, EventPhase, InitialState, Observed, OutcomeWinner, Side};
use oakentower_rng::draws;

use crate::accounting::{CombatSummary, DamageChannel};
use crate::config::SimConfig;
use crate::mechanics::activation::{check_charge_gate, soc_execution_count};
use crate::mechanics::cooldown::{
    clamp_active_cooldown, clamp_base_cooldown, freeze_pause_cooldown, restart_cooldown_timer,
};
use crate::mechanics::critical::{
    crit_roll, crit_vfx_rng_burn, sapphire_crit_multiplier, scale_crit_value,
};
use crate::mechanics::damage::{apply_direct_damage, melee_hit_damage};
use crate::mechanics::healing::{
    apply_heal, clamp_hp_upper, crimson_amulet_triggers, lifesteal_amount,
};
use crate::mechanics::projectile::{
    ActiveProjectile, Point, ProjectileKind, ProjectileTeam, StepResult,
};
use crate::mechanics::shield::apply_shield;
use crate::mechanics::targeting::draw_projectile_y_target;
use crate::result::CombatResult;
use crate::setup::{SetupError, build_combat_state};
use crate::state::{CombatProjectile, CombatState};
use crate::status::status_vfx_draw;
use crate::timeline::event::ScheduledStep;
use crate::timeline::ordering::{ItemRef, global_item_order};
use crate::timeline::scheduler::{FrameDriver, run_frame};
use crate::timeline::tick::whole_frames;
use crate::trace::EventRecorder;

/// Snapshot of an item's stats needed to execute an item activation without holding borrows on `state`.
struct CastPayload {
    instance_id: u64,
    slug: String,
    owner: Side,
    target_side: Side,
    slot_kind: SlotKind,
    tier: u8,
    position: Point,
    is_ranged: bool,
    intrinsic_lifesteal: bool,
    projectile_kind: Option<ProjectileKind>,
    projectile_base_speed: f64,
    projectile_scale: f64,
    damage: f64,
    crit: f64,
    shield: f64,
    heal: f64,
    bleed: f64,
    burn: f64,
    poison: f64,
    shock: f64,
    lifesteal: f64,
    multicast_index: u16,
}

/// How often a cast applies its Bleed and Poison stacks.
fn debuff_applications(slug: &str, star: u8) -> f64 {
    match (slug, star) {
        ("snowflakes" | "poison_dagger" | "venom_ring", 3..) => 2.0,
        _ => 1.0,
    }
}

/// How often a hit triggers the target's Bleed damage.
fn bleed_triggers_per_hit(slug: &str, star: u8) -> f64 {
    match (slug, star) {
        ("trident", 2) => 2.0,
        ("trident", 3..) => 4.0,
        _ => 1.0,
    }
}

/// Deterministic combat simulation engine.
#[derive(Debug)]
pub struct CombatEngine {
    pub state: CombatState,
    pub config: SimConfig,
    recorder: EventRecorder,
    /// Activation order. Fixed for the fight, because order keys never change.
    item_order: Arc<[ItemRef]>,
}

impl CombatEngine {
    /// Constructs a [`CombatEngine`] strictly from [`InitialState`].
    pub fn from_initial(
        initial: &InitialState,
        catalog: Option<&TypedItemCatalog>,
        config: SimConfig,
    ) -> Result<Self, SetupError> {
        let (state, recorder) = build_combat_state(initial, catalog, &config)?;
        let item_order = global_item_order(&state).into();
        Ok(Self {
            state,
            config,
            recorder,
            item_order,
        })
    }

    /// Runs the frame loop from tick `1` until combat ends or `config.max_ticks` is reached.
    pub fn run(self) -> CombatResult {
        self.run_with_summary().0
    }

    /// Like [`Self::run`], and also returns per-source damage and permanent gains.
    pub fn run_with_summary(mut self) -> (CombatResult, CombatSummary) {
        for tick in 1..=self.config.max_ticks {
            if self.step_tick(tick) {
                break;
            }
        }
        let summary = self.summary();
        self.state.events = self.recorder.into_events();
        let outcome = CombatResult::final_state_from(&self.state);
        let result = CombatResult {
            events: self.state.events,
            outcome,
        };
        (result, summary)
    }

    /// Per-source damage and permanent gains so far.
    pub fn summary(&self) -> CombatSummary {
        CombatSummary::from_state(&self.state)
    }

    /// Executes a single tick (scheduled timers, main step, end-of-tick cleanup).
    /// Returns `true` if combat terminated during cleanup.
    pub fn step_tick(&mut self, tick: u32) -> bool {
        self.state.tick = tick;
        self.recorder.set_tick(tick);
        self.state.order = self.recorder.next_order();

        let ended = run_frame(self);
        self.state.order = self.recorder.next_order();
        ended
    }

    fn prng_cursor(&self) -> u8 {
        self.state.rng.cursor() as u8
    }

    fn run_scheduled_step(&mut self, step: ScheduledStep) {
        match step {
            ScheduledStep::ItemMulticastBeat => self.on_multicast_beat(),
            ScheduledStep::ItemStartOfCombat => self.on_start_of_combat(),
            ScheduledStep::ProjectileLaunch => self.on_projectile_launch(),
            ScheduledStep::FreezeExpiry => self.on_freeze_expiry(),
            ScheduledStep::BurnTick => self.on_burn_tick(),
            ScheduledStep::PoisonTick => self.on_poison_tick(),
            ScheduledStep::ShockTick => self.on_shock_tick(),
            ScheduledStep::ResultFreeze => self.on_result_freeze(),
        }
    }

    /// Scheduled timer for queued multicast and trigger casts.
    fn on_multicast_beat(&mut self) {
        if !self.state.in_combat {
            return;
        }
        let clock = self.state.clock;
        let order = Arc::clone(&self.item_order);
        for &item_ref in order.iter() {
            let fired = {
                let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
                if !item.active {
                    false
                } else if item.cast_queue.tick_multicast_beat(clock) {
                    item.multicast_cast_index = item.multicast_cast_index.saturating_add(1);
                    true
                } else {
                    false
                }
            };
            if fired {
                self.activate_item(item_ref.side, item_ref.index);
            }
        }
    }

    /// Start-of-combat triggers.
    fn on_start_of_combat(&mut self) {
        if !self.state.in_combat {
            return;
        }
        let order = Arc::clone(&self.item_order);
        for &item_ref in order.iter() {
            let soc_runs = {
                let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
                let Some(rem) = item.soc_timer else {
                    continue;
                };
                let next = rem - 1.0;
                if next > 0.0 {
                    item.soc_timer = Some(next);
                    0
                } else {
                    item.soc_timer = None;
                    if item.active && item.has_start_of_combat {
                        soc_execution_count(item.slot_kind == SlotKind::Night)
                    } else {
                        0
                    }
                }
            };
            let soc_runs = if soc_runs > 0 {
                soc_runs + crate::effects::nightquill_extra_executions(&self.state, item_ref.side)
            } else {
                0
            };
            for idx in 0..soc_runs {
                let vitals = self.state.vital_snapshot();
                let (instance_id, slug) = {
                    let it = &self.state.tower(item_ref.side).items[item_ref.index];
                    (it.instance_id, it.slug.clone())
                };
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::StartOfCombat,
                    item_ref.side,
                    EventKind::Trigger {
                        source_instance_id: Observed::Observed(instance_id),
                        source_slug: Observed::Observed(slug),
                        multicast_index: Observed::Observed(idx as u16),
                    },
                    vitals,
                    vitals,
                    cursor,
                );
                self.run_start_of_combat_effect(
                    EventPhase::StartOfCombat,
                    item_ref.side,
                    item_ref.index,
                );
            }
        }
    }

    /// Runs one item's Start-of-Combat effect once and applies its tower-level results.
    fn run_start_of_combat_effect(&mut self, phase: EventPhase, owner: Side, index: usize) {
        let outcome = crate::effects::apply_start_of_combat_effect(&mut self.state, owner, index);
        let instance_id = self.state.tower(owner).items[index].instance_id;
        let target_side = CombatState::opposing_side(owner);

        if outcome.bleed > 0.0 {
            self.apply_bleed(phase, owner, target_side, instance_id, outcome.bleed);
        }
        if outcome.damage > 0.0 {
            let before = self.state.vital_snapshot();
            let dmg_res = apply_direct_damage(
                &mut self.state.tower_mut(target_side).health,
                outcome.damage,
                true,
            );
            let tower = self.state.tower_mut(owner);
            tower.total_damage_dealt += dmg_res.requested;
            tower
                .damage_ledger
                .credit(instance_id, DamageChannel::Direct, dmg_res.requested);
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                EventKind::DirectDamage {
                    source_instance_id: Observed::Observed(instance_id),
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
        self.apply_secondary_effects(
            phase,
            owner,
            target_side,
            instance_id,
            outcome.shield,
            0.0,
            0.0,
            outcome.poison,
            0.0,
        );
    }

    /// Dark Necklace: triggers every friendly Start-of-Combat effect again.
    fn trigger_start_of_combat_effects(&mut self, owner: Side, star: u8) {
        let executions = crate::effects::dark_necklace_rounds(star)
            * (1 + crate::effects::nightquill_extra_executions(&self.state, owner));
        for _ in 0..executions {
            for index in 0..self.state.tower(owner).items.len() {
                self.run_start_of_combat_effect(EventPhase::Trigger, owner, index);
            }
        }
    }

    /// Adds Bleed stacks and records which item applied them.
    fn apply_bleed(
        &mut self,
        phase: EventPhase,
        owner: Side,
        target_side: Side,
        source_instance_id: u64,
        stacks: f64,
    ) {
        let before = self.state.vital_snapshot();
        let target = self.state.tower_mut(target_side);
        target.statuses.bleed += stacks;
        target.status_sources.bleed.add(source_instance_id, stacks);
        let after = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        self.recorder.push(
            phase,
            owner,
            EventKind::StatusApply {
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

    /// Credits a hit to its item and the Bleed bonus to the items that applied Bleed.
    fn credit_hit(
        &mut self,
        owner: Side,
        target_side: Side,
        source_instance_id: u64,
        direct: f64,
        bleed_bonus: f64,
    ) {
        self.state.tower_mut(owner).damage_ledger.credit(
            source_instance_id,
            DamageChannel::Direct,
            direct,
        );
        self.credit_status(owner, target_side, DamageChannel::Bleed, bleed_bonus);
    }

    /// Credits debuff damage on `target_side` to the items that applied the stacks.
    fn credit_status(
        &mut self,
        owner: Side,
        target_side: Side,
        channel: DamageChannel,
        damage: f64,
    ) {
        if damage <= 0.0 {
            return;
        }
        let sources = &self.state.tower(target_side).status_sources;
        let shares = match channel {
            DamageChannel::Direct => return,
            DamageChannel::Bleed => sources.bleed.split(damage),
            DamageChannel::Burn => sources.burn.split(damage),
            DamageChannel::Poison => sources.poison.split(damage),
            DamageChannel::Shock => sources.shock.split(damage),
        };
        let ledger = &mut self.state.tower_mut(owner).damage_ledger;
        for (instance_id, share) in shares {
            ledger.credit(instance_id, channel, share);
        }
    }

    /// Advances projectile launch timers.
    fn on_projectile_launch(&mut self) {
        let clock = self.state.clock;
        for proj in &mut self.state.projectiles {
            proj.active.advance_launch_timer(clock);
        }
    }

    /// Expires active Freeze countdowns on all items.
    fn on_freeze_expiry(&mut self) {
        for item in &mut self.state.player.items {
            item.freeze.tick_timer();
        }
        for item in &mut self.state.opponent.items {
            item.freeze.tick_timer();
        }
    }

    /// Burn status timer, skipping when frozen.
    fn on_burn_tick(&mut self) {
        let clock = self.state.clock;
        for side in [Side::Player, Side::Opponent] {
            let opposing = CombatState::opposing_side(side);
            let zeus_stars = self.state.tower(opposing).active_zeus_stars();
            let before = self.state.vital_snapshot();
            let tick_res = {
                let tower = self.state.tower_mut(side);
                tower.status_timers.tick_burn(
                    &mut tower.statuses,
                    &mut tower.health,
                    tower.frozen,
                    clock,
                    zeus_stars,
                )
            };
            if let Some(res) = tick_res {
                self.credit_status(opposing, side, DamageChannel::Burn, res.damage.requested);
                self.state
                    .tower_mut(side)
                    .status_sources
                    .burn
                    .decay_to(res.remaining_burn);
                let after = self.state.vital_snapshot();
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::StatusTick,
                    side,
                    EventKind::StatusTick {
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

    /// Poison status timer, bypassing Shield and skipping when frozen.
    fn on_poison_tick(&mut self) {
        let clock = self.state.clock;
        for side in [Side::Player, Side::Opponent] {
            let before = self.state.vital_snapshot();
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
                self.credit_status(
                    CombatState::opposing_side(side),
                    side,
                    DamageChannel::Poison,
                    res.damage.requested,
                );
                let after = self.state.vital_snapshot();
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::StatusTick,
                    side,
                    EventKind::StatusTick {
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
        }
    }

    /// Shock status timer, skipping when frozen.
    fn on_shock_tick(&mut self) {
        let clock = self.state.clock;
        for side in [Side::Player, Side::Opponent] {
            let opposing = CombatState::opposing_side(side);
            let zeus_stars = self.state.tower(opposing).active_zeus_stars();
            let before = self.state.vital_snapshot();
            let tick_res = {
                let tower = self.state.tower_mut(side);
                let shock_dmg = tower.shock_damage;
                tower.status_timers.tick_shock(
                    &mut tower.statuses,
                    &mut tower.health,
                    shock_dmg,
                    tower.frozen,
                    clock,
                    zeus_stars,
                )
            };
            if let Some(res) = tick_res {
                let total_dmg = res.trigger_damage_total + res.detonation_damage;
                self.credit_status(opposing, side, DamageChannel::Shock, total_dmg);
                self.state
                    .tower_mut(side)
                    .status_sources
                    .shock
                    .decay_to(res.remaining_shock);
                let after = self.state.vital_snapshot();
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::StatusTick,
                    side,
                    EventKind::StatusTick {
                        target_side: side,
                        status: "shock".to_owned(),
                        stacks: Observed::Observed(res.remaining_shock),
                        amount: Observed::Observed(total_dmg),
                    },
                    before,
                    after,
                    cursor,
                );
            }
        }
    }

    /// Freezes both towers' status processing after combat ends.
    fn on_result_freeze(&mut self) {
        let Some(rem) = self.state.freeze_combat_timer else {
            return;
        };
        let next = rem - 1.0;
        if next <= 0.0 {
            self.state.freeze_combat_timer = None;
            self.state.player.frozen = true;
            self.state.opponent.frozen = true;
        } else {
            self.state.freeze_combat_timer = Some(next);
        }
    }

    /// Executes the main per-tick step phase.
    fn run_main_step(&mut self) {
        // 1. Upper HP clamp only
        clamp_hp_upper(&mut self.state.player.health, self.state.player.max_hp);
        clamp_hp_upper(&mut self.state.opponent.health, self.state.opponent.max_hp);

        // 2. Victory result check
        if self.state.in_combat {
            self.state.result_check_delay -= 1.0;
            if self.state.result_check_delay <= 0.0 && self.state.winner.is_none() {
                if self.state.opponent.health.hp < 1.0 {
                    self.state.tie_breaker_used = self.state.player.health.hp < 1.0;
                    self.state.winner = Some(OutcomeWinner::Player);
                    self.state.in_combat = false;
                    self.state.freeze_combat_timer =
                        Some(whole_frames(5.0 * (self.state.clock.rate() / 60.0)));
                    self.stop_all_items();
                } else if self.state.player.health.hp < 1.0 {
                    self.state.winner = Some(OutcomeWinner::Opponent);
                    self.state.in_combat = false;
                    self.state.freeze_combat_timer =
                        Some(whole_frames(5.0 * (self.state.clock.rate() / 60.0)));
                    self.stop_all_items();
                }
            }
        }

        if !self.state.in_combat {
            return;
        }

        // 3. Sudden death tick
        self.step_sudden_death();

        // 4. Freeze cooldown pause
        for item in &mut self.state.player.items {
            if item.freeze.is_frozen() {
                item.cooldown_timer = freeze_pause_cooldown(item.cooldown_timer);
            }
        }
        for item in &mut self.state.opponent.items {
            if item.freeze.is_frozen() {
                item.cooldown_timer = freeze_pause_cooldown(item.cooldown_timer);
            }
        }

        // 5. Item cooldown polling in global activation priority order
        self.step_items();

        // 6. Projectile motion & impact resolution
        self.step_projectiles();
    }

    fn step_sudden_death(&mut self) {
        let clock = self.state.clock;
        let before = self.state.vital_snapshot();
        let sd_tick = self.state.sudden_death.step(
            clock,
            &mut self.state.opponent.health,
            &mut self.state.player.health,
        );
        if let Some(tick) = sd_tick {
            self.state.sudden_death_tick_count =
                self.state.sudden_death_tick_count.saturating_add(1);
            let tick_idx = self.state.sudden_death_tick_count;
            let after_both = self.state.vital_snapshot();
            let mid = oakentower_otfr::VitalSnapshot {
                player_hp: before.player_hp,
                player_shield: before.player_shield,
                opponent_hp: after_both.opponent_hp,
                opponent_shield: after_both.opponent_shield,
            };
            let cursor = self.prng_cursor();

            // Enemy hit first
            self.recorder.push(
                EventPhase::SuddenDeath,
                Side::Environment,
                EventKind::SuddenDeathTick {
                    target_side: Side::Opponent,
                    damage: Observed::Observed(tick.damage),
                    tick_index: Observed::Observed(tick_idx),
                },
                before,
                mid,
                cursor,
            );
            // Player hit second
            self.recorder.push(
                EventPhase::SuddenDeath,
                Side::Environment,
                EventKind::SuddenDeathTick {
                    target_side: Side::Player,
                    damage: Observed::Observed(tick.damage),
                    tick_index: Observed::Observed(tick_idx),
                },
                mid,
                after_both,
                cursor,
            );
        }
    }

    fn step_items(&mut self) {
        let clock = self.state.clock;
        let order = Arc::clone(&self.item_order);
        for &item_ref in order.iter() {
            let (should_fire_now, multicast_event) = {
                let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
                if !item.active {
                    continue;
                }
                // Items without a cooldown stay passive.
                let Some(rem) = item.cooldown_timer else {
                    continue;
                };
                item.base_cooldown = clamp_base_cooldown(item.base_cooldown);
                item.active_cooldown =
                    clamp_active_cooldown(item.active_cooldown, clock.speed, item.is_astral_hammer);
                let next = rem - 1.0;
                if next > 0.0 {
                    item.cooldown_timer = Some(next);
                    continue;
                }
                if !check_charge_gate(item.charges_left) {
                    item.cooldown_timer = Some(0.0);
                    continue;
                }
                item.cooldown_timer = Some(restart_cooldown_timer(item.active_cooldown, clock));
                let bonus_mc = item.bonus_multicast();
                let fire_now = item.cast_queue.trigger_activation(bonus_mc, clock);
                if fire_now {
                    item.multicast_cast_index = 0;
                }
                let mc_ev = if bonus_mc > 0 {
                    Some((item.instance_id, (1u32.saturating_add(bonus_mc)) as u16))
                } else {
                    None
                };
                (fire_now, mc_ev)
            };

            if let Some((source_instance_id, count)) = multicast_event {
                let vitals = self.state.vital_snapshot();
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::Trigger,
                    item_ref.side,
                    EventKind::Multicast {
                        source_instance_id: Observed::Observed(source_instance_id),
                        count: Observed::Observed(count),
                    },
                    vitals,
                    vitals,
                    cursor,
                );
            }

            if should_fire_now {
                self.activate_item(item_ref.side, item_ref.index);
            }
        }
    }

    /// Executes one item activation cast.
    fn activate_item(&mut self, side: Side, index: usize) {
        let payload = {
            let item = &mut self.state.tower_mut(side).items[index];
            if !item.active || !check_charge_gate(item.charges_left) {
                return;
            }
            if let Some(c) = item.charges_left.as_mut() {
                *c = (*c - 1.0).max(0.0);
            }
            item.cast_queue.activating = true;
            CastPayload {
                instance_id: item.instance_id,
                slug: item.slug.clone(),
                owner: side,
                target_side: CombatState::opposing_side(side),
                slot_kind: item.slot_kind.clone(),
                tier: item.tier,
                position: item.position,
                is_ranged: item.is_ranged,
                intrinsic_lifesteal: item.intrinsic_lifesteal,
                projectile_kind: item.projectile_kind,
                projectile_base_speed: item.projectile_base_speed,
                projectile_scale: item.projectile_scale,
                damage: item.effective_damage(),
                crit: item.effective_crit(),
                shield: item.effective_shield(),
                heal: item.effective_heal(),
                bleed: item.effective_bleed() * debuff_applications(&item.slug, item.tier),
                burn: item.effective_burn(),
                poison: item.effective_poison() * debuff_applications(&item.slug, item.tier),
                shock: item.effective_shock(),
                lifesteal: item.lifesteal,
                multicast_index: item.multicast_cast_index,
            }
        };

        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        self.recorder.push(
            EventPhase::Trigger,
            payload.owner,
            EventKind::Trigger {
                source_instance_id: Observed::Observed(payload.instance_id),
                source_slug: Observed::Observed(payload.slug.clone()),
                multicast_index: Observed::Observed(payload.multicast_index),
            },
            vitals,
            vitals,
            cursor,
        );

        if payload.is_ranged {
            self.execute_ranged_cast(&payload);
        } else {
            self.execute_melee_cast(&payload);
        }

        crate::effects::apply_on_trigger_effect(&mut self.state, side, index);
        if crate::effects::repeats_on_trigger(&payload.slug, payload.tier) {
            self.run_start_of_combat_effect(EventPhase::Trigger, side, index);
        }
        if payload.slug == "dark_necklace" {
            self.trigger_start_of_combat_effects(side, payload.tier);
        }

        self.state.tower_mut(side).items[index]
            .cast_queue
            .activating = false;
    }

    fn execute_ranged_cast(&mut self, payload: &CastPayload) {
        let clock = self.state.clock;

        // Early target Y-coordinate draw during ranged item activation
        let _yy = draw_projectile_y_target(&mut self.state.rng);

        if self.config.model_extra_activation_rng {
            let _ = draws::single_word_below(&mut self.state.rng, 3);
        }

        // Cast-time crit roll (projectile impact rolls its own independent crit)
        let spawn_crit = crit_roll(&mut self.state.rng, payload.crit);

        let team = match payload.owner {
            Side::Player => ProjectileTeam::Player,
            Side::Opponent => ProjectileTeam::Enemy,
            _ => ProjectileTeam::Player,
        };
        let target_x = team.linear_target_x();
        let target_y = draw_projectile_y_target(&mut self.state.rng) as f64;
        let target = Point {
            x: target_x,
            y: target_y,
        };
        let kind = payload.projectile_kind.unwrap_or(ProjectileKind::Arrow);

        let active = match kind {
            ProjectileKind::ThrownBottle => ActiveProjectile::spawn_thrown_bottle(
                team,
                payload.position,
                target,
                clock,
                &mut self.state.rng,
            ),
            ProjectileKind::Razorleaf => ActiveProjectile::spawn_razorleaf(
                team,
                payload.position,
                target,
                clock,
                &mut self.state.rng,
            ),
            _ => ActiveProjectile::spawn(
                kind,
                team,
                payload.position,
                target,
                payload.projectile_base_speed,
                payload.projectile_scale,
                clock,
                &mut self.state.rng,
            ),
        };

        let projectile_id = self.state.next_projectile_id;
        self.state.next_projectile_id = self.state.next_projectile_id.saturating_add(1);

        self.state.projectiles.push(CombatProjectile {
            id: projectile_id,
            source_instance_id: payload.instance_id,
            owner: payload.owner,
            target_side: payload.target_side,
            active,
            damage: payload.damage,
            crit_percent: payload.crit,
            bleed: payload.bleed,
            burn: payload.burn,
            poison: payload.poison,
            shock: payload.shock,
            shield: payload.shield,
            heal: payload.heal,
            lifesteal: payload.lifesteal,
            has_lifesteal: payload.intrinsic_lifesteal || payload.lifesteal > 0.0,
            parent_pos: Some(payload.position),
        });

        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        self.recorder.push(
            EventPhase::Trigger,
            payload.owner,
            EventKind::ProjectileSpawn {
                projectile_id: Observed::Observed(projectile_id),
                source_instance_id: Observed::Observed(payload.instance_id),
                target_side: payload.target_side,
                damage: Observed::Observed(payload.damage),
                is_crit: Observed::Observed(spawn_crit.is_crit),
            },
            vitals,
            vitals,
            cursor,
        );

        // Artillery slot spawns 2 bonus projectiles reusing `target_y`.
        if payload.slot_kind == SlotKind::Artillery {
            for _ in 0..2 {
                let art_active = ActiveProjectile::spawn_artillery_slot(
                    team,
                    payload.position,
                    target,
                    clock,
                    &mut self.state.rng,
                );
                let art_id = self.state.next_projectile_id;
                self.state.next_projectile_id = self.state.next_projectile_id.saturating_add(1);
                self.state.projectiles.push(CombatProjectile {
                    id: art_id,
                    source_instance_id: payload.instance_id,
                    owner: payload.owner,
                    target_side: payload.target_side,
                    active: art_active,
                    damage: 10.0,
                    crit_percent: 0.0,
                    bleed: 0.0,
                    burn: 0.0,
                    poison: 0.0,
                    shock: 0.0,
                    shield: 0.0,
                    heal: 0.0,
                    lifesteal: 0.0,
                    has_lifesteal: false,
                    parent_pos: Some(payload.position),
                });
                let vitals = self.state.vital_snapshot();
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::Trigger,
                    payload.owner,
                    EventKind::ProjectileSpawn {
                        projectile_id: Observed::Observed(art_id),
                        source_instance_id: Observed::Observed(payload.instance_id),
                        target_side: payload.target_side,
                        damage: Observed::Observed(10.0),
                        is_crit: Observed::Observed(false),
                    },
                    vitals,
                    vitals,
                    cursor,
                );
            }
        }
    }

    fn execute_melee_cast(&mut self, payload: &CastPayload) {
        if self.config.model_extra_activation_rng {
            let _ = draws::single_word_below(&mut self.state.rng, 3);
        }

        let crit = crit_roll(&mut self.state.rng, payload.crit);
        if crit.is_crit {
            crate::effects::apply_on_crit_effect(
                &mut self.state,
                payload.owner,
                payload.instance_id,
            );
        }
        let mult = if crit.is_crit {
            if self.config.model_vfx_rng {
                let _ = crit_vfx_rng_burn(&mut self.state.rng);
            }
            let stars = self.state.tower(payload.owner).active_sapphire_stars();
            sapphire_crit_multiplier(stars)
        } else {
            1.0
        };

        let scale = |v: f64| {
            if crit.is_crit {
                scale_crit_value(v, mult)
            } else {
                v
            }
        };
        let eff_damage = scale(payload.damage);
        let eff_shield = scale(payload.shield);
        let eff_heal = scale(payload.heal);
        let eff_bleed = scale(payload.bleed);
        let eff_burn = scale(payload.burn);
        let eff_poison = scale(payload.poison);
        let eff_shock = scale(payload.shock);

        // Bleed applies before reading target bleed for direct damage.
        if eff_bleed > 0.0 {
            self.apply_bleed(
                EventPhase::Trigger,
                payload.owner,
                payload.target_side,
                payload.instance_id,
                eff_bleed,
            );
        }

        let total_damage = {
            let target = self.state.tower_mut(payload.target_side);
            let hit = melee_hit_damage(eff_damage, 0.0, &mut target.statuses.bleed);
            if hit > 0.0 {
                hit + target.statuses.bleed
                    * (bleed_triggers_per_hit(&payload.slug, payload.tier) - 1.0)
            } else {
                hit
            }
        };

        if total_damage > 0.0 {
            let before = self.state.vital_snapshot();
            let dmg_res = apply_direct_damage(
                &mut self.state.tower_mut(payload.target_side).health,
                total_damage,
                true,
            );
            self.state.tower_mut(payload.owner).total_damage_dealt += dmg_res.requested;
            self.credit_hit(
                payload.owner,
                payload.target_side,
                payload.instance_id,
                eff_damage,
                total_damage - eff_damage,
            );
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                EventPhase::Trigger,
                payload.owner,
                EventKind::DirectDamage {
                    source_instance_id: Observed::Observed(payload.instance_id),
                    target_side: payload.target_side,
                    amount: Observed::Observed(dmg_res.requested),
                    is_crit: Observed::Observed(crit.is_crit),
                    shield_absorbed: Observed::Observed(dmg_res.shield_absorbed),
                },
                before,
                after,
                cursor,
            );

            if payload.intrinsic_lifesteal || payload.lifesteal > 0.0 {
                self.apply_lifesteal_events(
                    EventPhase::Trigger,
                    payload.owner,
                    payload.instance_id,
                    &payload.slug,
                    payload.tier,
                    crit.is_crit,
                    dmg_res.requested,
                    payload.lifesteal,
                );
            }
        }

        self.apply_secondary_effects(
            EventPhase::Trigger,
            payload.owner,
            payload.target_side,
            payload.instance_id,
            eff_shield,
            eff_heal,
            eff_burn,
            eff_poison,
            eff_shock,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_lifesteal_events(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source_instance_id: u64,
        source_slug: &str,
        source_tier: u8,
        is_crit: bool,
        requested_dmg: f64,
        bonus_lifesteal: f64,
    ) {
        let base_count: usize = match source_slug {
            "stake" if source_tier >= 3 => 5,
            "stake" if source_tier >= 2 => 2,
            _ => 1,
        };
        let crit_extra: usize = if source_slug == "sanguine_blade" && is_crit {
            match source_tier {
                0 => 1,
                1 => 2,
                2 => 3,
                _ => 5,
            }
        } else {
            0
        };
        let ls = lifesteal_amount(requested_dmg, bonus_lifesteal);
        if ls <= 0.0 {
            return;
        }
        let rose_pct: f64 = self
            .state
            .tower(owner)
            .items
            .iter()
            .filter(|i| i.active && i.slug == "red_rose")
            .map(|i| match i.tier {
                0 => 0.20,
                1 => 0.30,
                2 => 0.40,
                _ => 0.80,
            })
            .sum();
        let amulets: Vec<(u64, f64, usize)> = if source_slug != "crimson_amulet" {
            self.state
                .tower(owner)
                .items
                .iter()
                .filter(|i| i.active && i.slug == "crimson_amulet")
                .map(|i| {
                    let triggers = crimson_amulet_triggers(i.tier) as usize;
                    (i.instance_id, i.effective_damage(), triggers)
                })
                .collect()
        } else {
            Vec::new()
        };

        let target_side = CombatState::opposing_side(owner);
        for _ in 0..(base_count + crit_extra) {
            let before_ls = self.state.vital_snapshot();
            {
                let tower = self.state.tower_mut(owner);
                if rose_pct > 0.0 {
                    let max_gain = (ls * rose_pct).round();
                    tower.max_hp += max_gain;
                    tower.health.hp += max_gain;
                }
                apply_heal(&mut tower.health, ls);
            }
            let after_ls = self.state.vital_snapshot();
            let cursor_ls = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                EventKind::Heal {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side: owner,
                    amount: Observed::Observed(ls),
                },
                before_ls,
                after_ls,
                cursor_ls,
            );

            for &(amulet_id, amulet_dmg, triggers) in &amulets {
                for _ in 0..triggers {
                    if amulet_dmg <= 0.0 {
                        continue;
                    }
                    let before_d = self.state.vital_snapshot();
                    let dmg_res = apply_direct_damage(
                        &mut self.state.tower_mut(target_side).health,
                        amulet_dmg,
                        false,
                    );
                    self.credit_hit(owner, target_side, amulet_id, dmg_res.requested, 0.0);
                    let after_d = self.state.vital_snapshot();
                    let cursor_d = self.prng_cursor();
                    self.recorder.push(
                        phase,
                        owner,
                        EventKind::DirectDamage {
                            source_instance_id: Observed::Observed(amulet_id),
                            target_side,
                            amount: Observed::Observed(dmg_res.requested),
                            is_crit: Observed::Observed(false),
                            shield_absorbed: Observed::Observed(dmg_res.shield_absorbed),
                        },
                        before_d,
                        after_d,
                        cursor_d,
                    );
                    let amulet_ls = lifesteal_amount(dmg_res.requested, 0.0);
                    if amulet_ls > 0.0 {
                        let before_h = self.state.vital_snapshot();
                        {
                            let tower = self.state.tower_mut(owner);
                            if rose_pct > 0.0 {
                                let max_gain = (amulet_ls * rose_pct).round();
                                tower.max_hp += max_gain;
                                tower.health.hp += max_gain;
                            }
                            apply_heal(&mut tower.health, amulet_ls);
                        }
                        let after_h = self.state.vital_snapshot();
                        let cursor_h = self.prng_cursor();
                        self.recorder.push(
                            phase,
                            owner,
                            EventKind::Heal {
                                source_instance_id: Observed::Observed(amulet_id),
                                target_side: owner,
                                amount: Observed::Observed(amulet_ls),
                            },
                            before_h,
                            after_h,
                            cursor_h,
                        );
                    }
                }
            }
        }
    }

    fn step_projectiles(&mut self) {
        let clock = self.state.clock;
        let timing = self.config.frame_timing;
        let projectiles = std::mem::take(&mut self.state.projectiles);
        let mut survivors = Vec::with_capacity(projectiles.len());

        for mut proj in projectiles {
            let result = proj
                .active
                .step(clock, timing, proj.parent_pos, &mut self.state.rng);
            match result {
                StepResult::Flying => {
                    if self.config.emit_projectile_steps {
                        let vitals = self.state.vital_snapshot();
                        let cursor = self.prng_cursor();
                        self.recorder.push(
                            EventPhase::ProjectileStep,
                            proj.owner,
                            EventKind::Custom {
                                name: "projectile_step".to_owned(),
                                value: Observed::Observed(proj.active.position.x),
                                note: format!("id={} y={:.3}", proj.id, proj.active.position.y),
                            },
                            vitals,
                            vitals,
                            cursor,
                        );
                    }
                    survivors.push(proj);
                }
                StepResult::Impact {
                    deals_impact_damage,
                    ..
                } => {
                    if deals_impact_damage {
                        self.resolve_projectile_impact(&proj);
                    }
                }
                StepResult::RemovedWithoutImpact => {}
            }
        }

        self.state.projectiles = survivors;
    }

    /// Resolves projectile impact damage and secondary effects.
    fn resolve_projectile_impact(&mut self, proj: &CombatProjectile) {
        let crit = crit_roll(&mut self.state.rng, proj.crit_percent);
        let mult = if crit.is_crit {
            if self.config.model_vfx_rng {
                let _ = crit_vfx_rng_burn(&mut self.state.rng);
            }
            let stars = self.state.tower(proj.owner).active_sapphire_stars();
            sapphire_crit_multiplier(stars)
        } else {
            1.0
        };

        let scale = |v: f64| {
            if crit.is_crit {
                scale_crit_value(v, mult)
            } else {
                v
            }
        };
        let eff_damage = scale(proj.damage);
        let eff_bleed = scale(proj.bleed);
        let eff_burn = scale(proj.burn);
        let eff_poison = scale(proj.poison);
        let eff_shock = scale(proj.shock);
        let eff_shield = scale(proj.shield);
        let eff_heal = scale(proj.heal);

        // Apply Bleed before reading target bleed
        if eff_bleed > 0.0 {
            self.apply_bleed(
                EventPhase::ProjectileImpact,
                proj.owner,
                proj.target_side,
                proj.source_instance_id,
                eff_bleed,
            );
        }

        let total_damage = if eff_damage > 0.0 {
            eff_damage + self.state.tower(proj.target_side).statuses.bleed
        } else {
            0.0
        };

        let before = self.state.vital_snapshot();
        let dmg_res = if total_damage > 0.0 {
            let res = apply_direct_damage(
                &mut self.state.tower_mut(proj.target_side).health,
                total_damage,
                true,
            );
            self.state.tower_mut(proj.owner).total_damage_dealt += res.requested;
            self.credit_hit(
                proj.owner,
                proj.target_side,
                proj.source_instance_id,
                eff_damage,
                total_damage - eff_damage,
            );
            res
        } else {
            crate::mechanics::damage::DamageResult {
                requested: 0.0,
                shield_absorbed: 0.0,
                hp_lost: 0.0,
                counts_toward_totals: true,
            }
        };
        let after = self.state.vital_snapshot();
        let cursor = self.prng_cursor();

        self.recorder.push(
            EventPhase::ProjectileImpact,
            proj.target_side,
            EventKind::ProjectileImpact {
                projectile_id: Observed::Observed(proj.id),
                source_instance_id: Observed::Observed(proj.source_instance_id),
                target_side: proj.target_side,
                damage: Observed::Observed(dmg_res.requested),
                is_crit: Observed::Observed(crit.is_crit),
                shield_absorbed: Observed::Observed(dmg_res.shield_absorbed),
            },
            before,
            after,
            cursor,
        );

        if proj.has_lifesteal && dmg_res.requested > 0.0 {
            let (source_slug, source_tier) = self
                .state
                .tower(proj.owner)
                .items
                .iter()
                .find(|i| i.instance_id == proj.source_instance_id)
                .map(|i| (i.slug.clone(), i.tier))
                .unwrap_or_default();
            self.apply_lifesteal_events(
                EventPhase::ProjectileImpact,
                proj.owner,
                proj.source_instance_id,
                &source_slug,
                source_tier,
                crit.is_crit,
                dmg_res.requested,
                proj.lifesteal,
            );
        }

        self.apply_secondary_effects(
            EventPhase::ProjectileImpact,
            proj.owner,
            proj.target_side,
            proj.source_instance_id,
            eff_shield,
            eff_heal,
            eff_burn,
            eff_poison,
            eff_shock,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_secondary_effects(
        &mut self,
        phase: EventPhase,
        owner: Side,
        target_side: Side,
        source_instance_id: u64,
        shield: f64,
        heal: f64,
        burn: f64,
        poison: f64,
        shock: f64,
    ) {
        let clock = self.state.clock;

        if shield > 0.0 {
            let before = self.state.vital_snapshot();
            apply_shield(&mut self.state.tower_mut(owner).health, shield);
            self.state.tower_mut(owner).total_defense += shield;
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                EventKind::ShieldGain {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side: owner,
                    amount: Observed::Observed(shield),
                },
                before,
                after,
                cursor,
            );
        }

        if heal > 0.0 {
            let before = self.state.vital_snapshot();
            apply_heal(&mut self.state.tower_mut(owner).health, heal);
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                EventKind::Heal {
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side: owner,
                    amount: Observed::Observed(heal),
                },
                before,
                after,
                cursor,
            );
        }

        if burn > 0.0 {
            let before = self.state.vital_snapshot();
            let zeus_stars = self.state.tower(owner).active_zeus_stars();
            let extra_burn: f64 = self
                .state
                .tower(owner)
                .items
                .iter()
                .filter(|it| it.active && it.slug == "blazing_bull" && it.tier == 2)
                .count() as f64
                * 5.0;
            let total_burn = burn + extra_burn;
            {
                let target = self.state.tower_mut(target_side);
                target.status_timers.apply_burn(
                    &mut target.statuses,
                    total_burn,
                    clock,
                    zeus_stars,
                );
                target
                    .status_sources
                    .burn
                    .add(source_instance_id, total_burn);
            }
            for it in &mut self.state.tower_mut(owner).items {
                if it.active && it.slug == "blazing_bull" {
                    let mult = if it.tier == 0 { 1.0 } else { 2.0 };
                    let gain = total_burn * mult;
                    if it.tier >= 3 {
                        it.base_shield += gain;
                    } else {
                        it.shield_bonus += gain;
                    }
                }
            }
            if self.config.model_vfx_rng {
                let _ = status_vfx_draw(&mut self.state.rng);
            }
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                EventKind::StatusApply {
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

        if poison > 0.0 {
            let before = self.state.vital_snapshot();
            {
                let target = self.state.tower_mut(target_side);
                target
                    .status_timers
                    .apply_poison(&mut target.statuses, poison, clock);
                target.status_sources.poison.add(source_instance_id, poison);
            }
            if self.config.model_vfx_rng {
                let _ = status_vfx_draw(&mut self.state.rng);
            }
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                EventKind::StatusApply {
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

        if shock > 0.0 {
            let before = self.state.vital_snapshot();
            {
                let target = self.state.tower_mut(target_side);
                target
                    .status_timers
                    .apply_shock(&mut target.statuses, shock, clock);
                target.status_sources.shock.add(source_instance_id, shock);
            }
            if self.config.model_vfx_rng {
                let _ = status_vfx_draw(&mut self.state.rng);
            }
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                phase,
                owner,
                EventKind::StatusApply {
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
    }

    fn stop_all_items(&mut self) {
        for item in &mut self.state.player.items {
            item.cooldown_timer = None;
            item.cast_queue.clear();
        }
        for item in &mut self.state.opponent.items {
            item.cooldown_timer = None;
            item.cast_queue.clear();
        }
    }

    /// End-of-tick cleanup: cleans up items/projectiles and emits `CombatEnd` / `Death`
    /// once a winner has been determined.
    fn run_end_step(&mut self) -> bool {
        let Some(winner) = self.state.winner else {
            return false;
        };
        self.stop_all_items();
        self.state.projectiles.clear();

        let defeated_side = match winner {
            OutcomeWinner::Player => Side::Opponent,
            OutcomeWinner::Opponent => Side::Player,
            OutcomeWinner::Draw => Side::Both,
        };
        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        self.recorder.push(
            EventPhase::CombatEnd,
            defeated_side,
            EventKind::Death {
                target_side: defeated_side,
            },
            vitals,
            vitals,
            cursor,
        );
        true
    }
}

impl FrameDriver for CombatEngine {
    fn on_scheduled(&mut self, step: ScheduledStep) {
        self.run_scheduled_step(step);
    }

    fn on_main_step(&mut self) {
        self.run_main_step();
    }

    fn on_end_step(&mut self) -> bool {
        self.run_end_step()
    }
}
