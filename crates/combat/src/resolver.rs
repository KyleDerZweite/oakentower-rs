//! Combat simulation engine.

use std::sync::Arc;

use oakentower_catalog::TypedItemCatalog;
use oakentower_model::SlotKind;
use oakentower_records::{
    EventKind, EventPhase, FrameTime, InitialState, Observed, OutcomeWinner, Side, TickSample,
    VitalSnapshot,
};
use oakentower_rng::{Random, draws};

use crate::accounting::{CombatSummary, DamageChannel};
use crate::config::SimConfig;
use crate::effects::{
    CombatSignal, TransformPools, TriggerOutcome, apply_reactions, find_facing_item,
    shock_events_on_hit,
};
use crate::mechanics::activation::soc_execution_count;
use crate::mechanics::cooldown::{
    clamp_base_cooldown, freeze_pause_cooldown, restart_cooldown_timer,
};
use crate::mechanics::critical::{
    crit_roll, crit_vfx_rng_burn, sapphire_crit_multiplier, scale_crit_value,
};
use crate::mechanics::damage::{apply_direct_damage, apply_poison_damage, melee_hit_damage};
use crate::mechanics::flight::{HitOutline, drawn_outline};
use crate::mechanics::healing::{apply_heal, clamp_hp_upper, lifesteal_amount};
use crate::mechanics::projectile::{
    ActiveProjectile, FrameTiming, Point, ProjectileKind, SpriteBBox, StepResult, Team,
    linear_target_x,
};
use crate::mechanics::shield::apply_shield;
use crate::mechanics::targeting::draw_projectile_y_target;
use crate::quirks::GameQuirk;
use crate::result::CombatResult;
use crate::setup::{SetupError, build_combat_state};
use crate::state::{CombatProjectile, CombatState};
use crate::status::{ShockTickResult, StatusKind, discharge_shock, status_vfx_draw};
use crate::timeline::event::ScheduledStep;
use crate::timeline::ordering::{ItemRef, global_item_order, sort_tower_items};
use crate::timeline::quiet::{skip_quiet_ticks, turn_cooldown};
use crate::timeline::scheduler::{FrameDriver, run_frame};
use crate::timeline::tick::Clock;

use crate::timeline::tick::Speed;
use crate::timeline::turns::{Turn, TurnActor, build_turns};
use crate::trace::EventRecorder;
use crate::visuals::{
    AMETHYST_BOW_DRAWS, AmbientParticles, DIAMOND_AXE_DRAWS, EffectDraws, Flames, NUMBER_WORDS,
    PARTICLE_WORDS, SHOCK_FLASH_WORDS, TARGET_HEIGHT_WORDS, VITALITY_WORDS, cast_draws,
    cast_sound_words, enemy_crit_words, impact_words, reaction_draws, start_of_combat_draws,
    tower_piece_words, trail_phase, trail_words,
};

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
    projectile_hit_distance: f64,
    projectile_half_size: f64,
    projectile_bbox: Option<SpriteBBox>,
    damage: f64,
    crit: f64,
    shield: f64,
    heal: f64,
    bleed: f64,
    burn: f64,
    poison: f64,
    shock: f64,
    lifesteal: f64,
}

/// Tick on which a fight at 2x speed takes over that speed. Start of Combat runs one tick earlier.
const SPEED_SWITCH_TICK: u32 = 2;

/// Launch speed of Warrior Shield's orb in pixels per 1/120 s.
const ORB_SPEED: f64 = 15.0;

/// Size of Warrior Shield's orb, the same as Frostbound's.
const ORB_SCALE: f64 = 2.0;

/// Hit distance of Warrior Shield's orb, calibrated with Frostbound's orb.
const ORB_HIT_DISTANCE: f64 = 42.0;

/// Target X of Warrior Shield's orb. It lies closer than that of items that shoot.
const fn orb_target_x(team: Team) -> f64 {
    match team {
        Team::Player => 975.0,
        Team::Enemy => 420.0,
    }
}

/// How much further away an item aims for each shot it already fired since its last turn.
const fn extra_shot_offset(team: Team) -> f64 {
    match team {
        Team::Player => 70.0,
        Team::Enemy => -70.0,
    }
}

const fn projectile_team(owner: Side) -> Team {
    match owner {
        Side::Opponent => Team::Enemy,
        _ => Team::Player,
    }
}

/// Bit of `kind` in a set of projectile kinds.
const fn kind_bit(kind: ProjectileKind) -> u64 {
    const { assert!(ProjectileKind::ALL.len() <= 64) };
    1 << kind as u32
}

/// Recorded frame timing of `tick`, the configured one, or one frame of `clock`.
fn frame_timing(times: &[FrameTime], tick: u32, config: SimConfig, clock: Clock) -> FrameTiming {
    match times.binary_search_by_key(&tick, |time| time.tick) {
        Ok(idx) => FrameTiming {
            delta_time_us: times[idx].delta_time_us,
        },
        Err(_) => config
            .frame_timing
            .unwrap_or_else(|| FrameTiming::from_clock(clock)),
    }
}

/// Projectile kinds that take their turns one after the other.
#[derive(Debug, Clone, Copy, Default)]
struct KindsAhead {
    /// Set of [`kind_bit`].
    kinds: u64,
    count: usize,
}

fn kinds_ahead(turns: &[Turn]) -> Vec<KindsAhead> {
    let mut ahead = vec![KindsAhead::default(); turns.len()];
    let mut next = KindsAhead::default();
    for (turn, slot) in turns.iter().zip(&mut ahead).rev() {
        next = match turn.actor {
            TurnActor::Projectiles(kind) => KindsAhead {
                kinds: next.kinds | kind_bit(kind),
                count: next.count + 1,
            },
            _ => KindsAhead::default(),
        };
        *slot = next;
    }
    ahead
}

/// The turns of items and towers, in the same order.
fn beat_turns(turns: &[Turn]) -> Vec<Turn> {
    let turns = turns.iter().copied();
    turns
        .filter(|turn| matches!(turn.actor, TurnActor::Item(_) | TurnActor::Tower(_)))
        .collect()
}

/// Ledger ID for stacks a tower applied to itself. No item gets credit for their damage.
const SELF_INFLICTED: u64 = u64::MAX;

/// Deterministic combat simulation engine.
#[derive(Debug)]
pub struct CombatEngine {
    pub state: CombatState,
    pub config: SimConfig,
    recorder: EventRecorder,
    /// Recorded frame times, sorted by tick.
    frame_times: Vec<FrameTime>,
    /// Activation order. It only changes when Wild Magic replaces an item.
    item_order: Vec<ItemRef>,
    /// Turns of a tick after the timers.
    turns: Vec<Turn>,
    /// For every turn, the projectile kinds from it up to the next turn of another actor.
    kinds_ahead: Vec<KindsAhead>,
    /// The turns with a Multicast beat or a Shock timer: items and towers.
    beat_turns: Vec<Turn>,
    /// Bit set of the projectile kinds that may be in the air.
    flying_kinds: u64,
    /// Rank of the running turn. `None` while timers run.
    current_rank: Option<u32>,
    /// HP of the player and the opponent when the result check ended the fight.
    final_hp: Option<[f64; 2]>,
    is_oak: bool,
    /// Background dust, only with [`SimConfig::exact_visuals`].
    ambient: Option<AmbientParticles>,
    flames: Flames,
    /// Draws of texts that settle on the next tick.
    settling_words: u32,
}

impl CombatEngine {
    /// Constructs a [`CombatEngine`] strictly from [`InitialState`].
    pub fn from_initial(
        initial: &InitialState,
        catalog: Option<&TypedItemCatalog>,
        config: SimConfig,
    ) -> Result<Self, SetupError> {
        let (state, recorder) = build_combat_state(initial, catalog, &config)?;
        let item_order = global_item_order(&state);
        let turns = build_turns(&state);
        let mut frame_times = initial.frame_times.clone();
        frame_times.sort_by_key(|time| time.tick);
        Ok(Self {
            state,
            config,
            recorder,
            frame_times,
            item_order,
            beat_turns: beat_turns(&turns),
            kinds_ahead: kinds_ahead(&turns),
            turns,
            flying_kinds: 0,
            current_rank: None,
            final_hp: None,
            is_oak: initial.is_oak(),
            ambient: config
                .exact_visuals
                .then(|| AmbientParticles::new(initial.particle_carry.unwrap_or(0.0))),
            flames: Flames::default(),
            settling_words: 0,
        })
    }

    /// Gives Wild Magic the items it can create. Without them, it does nothing.
    #[must_use]
    pub fn with_transform_pools(mut self, pools: Arc<TransformPools>) -> Self {
        self.state.transform_pools = Some(pools);
        self
    }

    /// Like [`Self::from_initial`], with the item pools of the recorded packs for Wild Magic.
    ///
    /// Records do not tell Duos apart, so the pools are those of a solo run.
    pub fn from_recorded(
        initial: &InitialState,
        catalog: Option<&TypedItemCatalog>,
        config: SimConfig,
    ) -> Result<Self, SetupError> {
        let pools = TransformPools::of_recorded(initial, catalog)?;
        Self::with_recorded_pools(initial, catalog, config, pools.as_ref())
    }

    /// [`Self::from_recorded`] with pools that several fights share.
    pub(crate) fn with_recorded_pools(
        initial: &InitialState,
        catalog: Option<&TypedItemCatalog>,
        config: SimConfig,
        pools: Option<&Arc<TransformPools>>,
    ) -> Result<Self, SetupError> {
        let engine = Self::from_initial(initial, catalog, config)?;
        Ok(match pools {
            Some(pools) => engine.with_transform_pools(Arc::clone(pools)),
            None => engine,
        })
    }

    /// Runs the frame loop from tick `1` until combat ends or `config.max_ticks` is reached.
    pub fn run(self) -> CombatResult {
        self.run_with_summary().0
    }

    /// Like [`Self::run`], and also returns per-source damage and permanent gains.
    pub fn run_with_summary(mut self) -> (CombatResult, CombatSummary) {
        if self.config.record_events {
            return self.run_watched(|_| {});
        }
        self.state.tick = 0;
        self.step_to(self.config.max_ticks);
        self.finish(Vec::new())
    }

    /// Like [`Self::run_with_summary`], and shows the state after every tick, also the last one.
    /// This is slower, because no tick is skipped.
    pub fn run_watched(
        mut self,
        mut after_tick: impl FnMut(&CombatState),
    ) -> (CombatResult, CombatSummary) {
        let mut ticks = Vec::new();
        if self.config.record_events {
            ticks.push(self.state.tick_sample());
        }
        for tick in 1..=self.config.max_ticks {
            let ended = self.step_tick(tick);
            after_tick(&self.state);
            if self.config.record_events {
                ticks.push(self.state.tick_sample());
            }
            if ended {
                break;
            }
        }
        self.finish(ticks)
    }

    fn finish(mut self, ticks: Vec<TickSample>) -> (CombatResult, CombatSummary) {
        let summary = self.summary();
        self.state.events = self.recorder.into_events();
        let outcome = CombatResult::final_state_from(&self.state);
        let result = CombatResult {
            events: self.state.events,
            ticks,
            outcome,
            first_decision: self.state.rng.first,
            random: self.state.rng.into_stream(),
        };
        (result, summary)
    }

    /// Per-source damage and permanent gains so far.
    pub fn summary(&self) -> CombatSummary {
        CombatSummary::from_state(&self.state)
    }

    /// Runs every tick after the current one up to `last`, or until combat ends. Returns `true` if
    /// it did.
    ///
    /// Without recorded events, this is much faster than [`Self::step_tick`] in a loop and leaves
    /// the same state.
    pub fn step_to(&mut self, last: u32) -> bool {
        while self.state.tick < last {
            let skips = !self.config.record_events && !self.config.exact_visuals;
            if skips && self.state.tick >= SPEED_SWITCH_TICK {
                self.skip_quiet_ticks(last);
                if self.state.tick == last {
                    break;
                }
            }
            if self.step_tick(self.state.tick + 1) {
                return true;
            }
        }
        false
    }

    fn skip_quiet_ticks(&mut self, last: u32) {
        let single_step = self.projectile_steps() == 1;
        let (config, frame_times) = (self.config, &self.frame_times);
        skip_quiet_ticks(&mut self.state, last, single_step, |state| {
            state.rng.tick = state.tick;
            let timing = frame_timing(frame_times, state.tick, config, state.clock);
            let clock = state.clock;
            for proj in &mut state.projectiles {
                let rng = &mut state.rng;
                let result = proj.active.step(clock, timing, proj.parent_pos, rng);
                debug_assert_eq!(result, StepResult::Flying, "hit on a quiet tick");
            }
        });
        self.state.rng.tick = self.state.tick;
    }

    /// How often a projectile moves per tick.
    fn projectile_steps(&self) -> u32 {
        let clock = self.state.clock;
        let ignores_speed = clock.quirks.has(GameQuirk::ProjectileSpeedIgnores2x);
        if ignores_speed || clock.speed == Speed::Normal {
            1
        } else {
            2
        }
    }

    /// Executes a single tick (scheduled timers, main step, end-of-tick cleanup).
    /// Returns `true` if combat terminated during cleanup.
    pub fn step_tick(&mut self, tick: u32) -> bool {
        self.state.tick = tick;
        self.state.rng.tick = tick;
        self.recorder.set_tick(tick);
        self.state.order = self.recorder.next_order();
        self.sort_new_items();
        if tick == SPEED_SWITCH_TICK {
            self.halve_early_status_timers();
        }

        let ended = run_frame(self);
        self.state.order = self.recorder.next_order();
        ended
    }

    /// The game switches to 2x shortly after the start and halves all running status timers, even
    /// those that Start of Combat set to their 2x length.
    fn halve_early_status_timers(&mut self) {
        let clock = self.state.clock;
        if clock.quirks.has(GameQuirk::EarlyStatusTimersHalveTwice) {
            for tower in [&mut self.state.player, &mut self.state.opponent] {
                tower
                    .status_timers
                    .scale_for_speed_toggle(Speed::Normal, clock);
            }
        }
    }

    /// Gives items that replaced others their place in the order. Item indices change, so no
    /// turn may be running.
    fn sort_new_items(&mut self) {
        if !std::mem::take(&mut self.state.order_changed) {
            return;
        }
        sort_tower_items(&mut self.state.player.items);
        sort_tower_items(&mut self.state.opponent.items);
        self.item_order = global_item_order(&self.state);
        self.turns = build_turns(&self.state);
        self.beat_turns = beat_turns(&self.turns);
        self.kinds_ahead = kinds_ahead(&self.turns);
    }

    fn prng_cursor(&self) -> u8 {
        self.state.rng.cursor() as u8
    }

    fn run_scheduled_step(&mut self, step: ScheduledStep) {
        match step {
            ScheduledStep::BeatsAndShock => self.on_beats_and_shock(),
            ScheduledStep::ItemStartOfCombat => self.on_start_of_combat(),
            ScheduledStep::ProjectileLaunch => self.on_projectile_launch(),
            ScheduledStep::Cooldown => self.on_cooldown_countdown(),
            ScheduledStep::FreezeExpiry => self.on_freeze_expiry(),
            ScheduledStep::BurnTick => {
                self.step_trails(1);
                self.on_burn_tick();
                self.step_flames();
            }
            ScheduledStep::PoisonTick => {
                self.step_trails(2);
                self.on_poison_tick();
            }
            ScheduledStep::ResultFreeze => self.on_result_freeze(),
        }
    }

    /// Runs the Multicast beat of every item and the Shock timer of both towers in turn order.
    fn on_beats_and_shock(&mut self) {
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
    fn on_start_of_combat(&mut self) {
        if !self.state.in_combat {
            return;
        }
        let tick = self.state.tick;
        for order_index in 0..self.item_order.len() {
            let item_ref = self.item_order[order_index];
            let soc_runs = {
                let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
                // An item created in this pass starts its own timer on the next tick.
                if item.created_tick == Some(tick) {
                    continue;
                }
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
                        // The Night Slot does not double Nightquill's own passes.
                        let doubled =
                            item.slot_kind == SlotKind::Night && item.slug != "nightquill";
                        soc_execution_count(doubled)
                    } else {
                        0
                    }
                }
            };
            for idx in 0..soc_runs {
                let vitals = self.state.vital_snapshot();
                let it = &self.state.tower(item_ref.side).items[item_ref.index];
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::StartOfCombat,
                    item_ref.side,
                    || EventKind::Trigger {
                        source_instance_id: Observed::Observed(it.instance_id),
                        source_slug: Observed::Observed(it.slug.clone()),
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
        self.sort_new_items();
    }

    /// Runs one item's Start-of-Combat effect once and applies its tower-level results.
    fn run_start_of_combat_effect(&mut self, phase: EventPhase, owner: Side, index: usize) {
        let it = &self.state.tower(owner).items[index];
        let (instance_id, star) = (it.instance_id, it.tier);
        if it.active && it.slug == "nightquill" {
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
        if self.state.tower(owner).items[index].slug == "wild_magic"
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
    fn repeat_start_of_combat(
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
                if it.slug == "nightquill" && !with_nightquill {
                    continue;
                }
                for _ in 0..soc_execution_count(it.slot_kind == SlotKind::Night) {
                    self.run_start_of_combat_effect(phase, owner, index);
                }
            }
        }
    }

    /// Applies Bleed and lets friendly items respond to it.
    fn apply_bleed(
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
    fn add_bleed_stacks(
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

    /// Counts damage for the result screen. Projectiles count on launch, not when they hit.
    fn count_damage(&mut self, owner: Side, source_instance_id: u64, damage: f64) {
        if let Some(totals) = self.state.tower_mut(owner).totals_mut(source_instance_id) {
            totals.damage += damage;
        }
    }

    /// Counts a heal or Lifesteal for the result screen.
    fn count_heal(&mut self, owner: Side, source_instance_id: u64, heal: f64) {
        if let Some(totals) = self.state.tower_mut(owner).totals_mut(source_instance_id) {
            totals.heal += heal;
        }
    }

    /// Credits a hit to its item and the Bleed bonus to the items that applied Bleed.
    fn credit_hit(&mut self, owner: Side, source_instance_id: u64, direct: f64, bleed_bonus: f64) {
        self.state.tower_mut(owner).damage_ledger.credit(
            source_instance_id,
            DamageChannel::Direct,
            direct,
        );
        self.credit_status(owner, DamageChannel::Bleed, bleed_bonus);
    }

    /// Credits debuff damage on the enemy of `owner` to the items that applied the stacks.
    fn credit_status(&mut self, owner: Side, channel: DamageChannel, damage: f64) {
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

    /// Advances projectile launch timers.
    fn on_projectile_launch(&mut self) {
        let clock = self.state.clock;
        for proj in &mut self.state.projectiles {
            proj.active.advance_launch_timer(clock);
        }
    }

    /// Counts down the cooldown of all items. A cooldown restarted later on this tick keeps its
    /// full length until the next one.
    fn on_cooldown_countdown(&mut self) {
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
        for side in [Side::Opponent, Side::Player] {
            let opposing = CombatState::opposing_side(side);
            let before = self.state.vital_snapshot();
            let shield = self.state.tower(side).health.shield;
            let (tower, enemy) = self.state.tower_and_enemy(side);
            let tick_res = tower.status_timers.tick_burn(
                &mut tower.statuses,
                &mut tower.health,
                tower.frozen,
                clock,
                enemy.active_zeus_stars(),
            );
            if let Some(res) = tick_res {
                self.draw_hit(side, res.damage.requested, shield);
                self.credit_status(opposing, DamageChannel::Burn, res.damage.requested);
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

    /// Poison status timer, bypassing Shield and skipping when frozen.
    fn on_poison_tick(&mut self) {
        let clock = self.state.clock;
        for side in [Side::Opponent, Side::Player] {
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
                // Poison never breaks off pieces.
                self.draw_visual(NUMBER_WORDS);
                self.credit_status(
                    CombatState::opposing_side(side),
                    DamageChannel::Poison,
                    res.damage.requested,
                );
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
        let clock = self.state.clock;
        let before = self.state.vital_snapshot();
        let (tower, enemy) = self.state.tower_and_enemy(side);
        let shock_dmg = tower.shock_damage;
        let tick_res = tower.status_timers.tick_shock(
            &mut tower.statuses,
            &mut tower.health,
            shock_dmg,
            tower.frozen,
            clock,
            enemy.active_zeus_stars(),
        );
        if let Some(res) = tick_res {
            self.report_shock(EventPhase::StatusTick, side, res, before);
        }
    }

    /// Credits, records and signals one Shock event on `side`.
    fn report_shock(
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

    /// Gives every item, projectile and step of the fight its turn.
    fn run_main_step(&mut self) {
        let projectiles = self.state.projectiles.iter();
        self.flying_kinds = projectiles.fold(0, |kinds, proj| kinds | kind_bit(proj.active.kind));
        let mut next = 0;
        while next < self.turns.len() {
            // Most kinds are not in the air on most ticks.
            let ahead = self.kinds_ahead[next];
            if ahead.count > 0 && self.flying_kinds & ahead.kinds == 0 {
                next += ahead.count;
                continue;
            }
            let turn = self.turns[next];
            next += 1;
            // After the result check, only projectiles still act on that tick.
            if !self.state.in_combat && !matches!(turn.actor, TurnActor::Projectiles(_)) {
                continue;
            }
            self.current_rank = Some(turn.rank);
            // The dust has its place right before the result check.
            if turn.actor == TurnActor::ResultCheck {
                self.step_ambient_particles();
            }
            match turn.actor {
                TurnActor::Item(item_ref) => {
                    self.step_item(item_ref);
                    let items = &mut self.state.tower_mut(item_ref.side).items;
                    items[item_ref.index].shots_since_turn = 0;
                }
                TurnActor::Projectiles(kind) => self.step_projectiles(kind),
                TurnActor::ResultCheck => self.check_result(),
                TurnActor::Tower(side) => {
                    let tower = self.state.tower_mut(side);
                    clamp_hp_upper(&mut tower.health, tower.max_hp);
                }
                TurnActor::Freeze => self.pause_frozen_items(),
                TurnActor::SuddenDeath => self.step_sudden_death(),
            }
        }
        self.current_rank = None;
    }

    /// Whether to consume the approximate draws of Crits and debuffs.
    fn draws_estimated_visuals(&self) -> bool {
        self.config.model_vfx_rng && !self.config.exact_visuals
    }

    /// Consumes the draws of a visual effect if the replay needs them.
    fn draw_visual(&mut self, words: u32) {
        if self.config.exact_visuals {
            for _ in 0..words {
                self.state.rng.cosmetic().next_u32();
            }
        }
    }

    /// Consumes the draws of the effects of one hit on a tower that had `shield` before it.
    fn draw_hit(&mut self, target_side: Side, damage: f64, shield: f64) {
        if !self.config.exact_visuals {
            return;
        }
        let tower = self.state.tower(target_side);
        // The Oak loses no pieces.
        let pieces = if self.is_oak && target_side == Side::Opponent {
            0
        } else {
            tower_piece_words(damage, tower.max_hp, shield)
        };
        self.draw_visual(pieces + NUMBER_WORDS);
    }

    /// Consumes the draws of Shock damage on the tower of `side`.
    fn draw_discharge(&mut self, side: Side, event: ShockTickResult, before: VitalSnapshot) {
        let shield = match side {
            Side::Player => before.player_shield,
            _ => before.opponent_shield,
        };
        let mut shield = shield.unwrap_or(0.0);
        let one = event.trigger_damage_total / f64::from(event.triggers_fired.max(1));
        for _ in 0..event.triggers_fired {
            self.draw_hit(side, one, shield);
            self.draw_visual(SHOCK_FLASH_WORDS);
            shield = (shield - one).max(0.0);
        }
        if event.detonation_damage > 0.0 {
            self.draw_hit(side, event.detonation_damage, shield);
        }
    }

    /// Consumes the draws of an item hit, which shows the Bleed damage with its own number.
    fn draw_attack(&mut self, target_side: Side, damage: f64) {
        let tower = self.state.tower(target_side);
        let (bleeds, shield) = (tower.statuses.bleed > 0.0, tower.health.shield);
        self.draw_hit(target_side, damage, shield);
        self.draw_visual(u32::from(bleeds) * NUMBER_WORDS);
    }

    /// Consumes the draws with which the items of a tower answer a signal.
    fn draw_reactions(&mut self, owner: Side, signal: CombatSignal) {
        if self.config.exact_visuals {
            let enemy = self.state.tower(CombatState::opposing_side(owner));
            if matches!(signal, CombatSignal::Crit) {
                self.draw_visual(enemy_crit_words(enemy));
            }
            self.draw_effect(owner, reaction_draws(self.state.tower(owner), signal));
        }
    }

    /// Consumes the draws of an effect whose texts settle on the next tick.
    fn draw_effect(&mut self, owner: Side, effect: EffectDraws) {
        if self.config.exact_visuals {
            self.draw_visual(effect.words());
            self.settling_words += effect.settling_words(owner);
        }
    }

    /// Consumes the draws of the projectile trails that belong to the `phase`-th kind of timer.
    fn step_trails(&mut self, phase: u8) {
        if !self.config.exact_visuals {
            return;
        }
        let tick = self.state.tick;
        let projectiles = self.state.projectiles.iter();
        let trails = projectiles.filter(|proj| trail_phase(proj.active.kind) == phase);
        let trails = trails.map(|proj| {
            // One launched on its turn takes its first step on the next tick.
            trail_words(proj.active.kind, tick.saturating_sub(proj.launch_tick))
        });
        let words = trails.sum();
        self.draw_visual(words);
    }

    fn step_flames(&mut self) {
        if self.config.exact_visuals {
            let room_speed = self.state.clock.rate();
            self.flames.advance(self.state.rng.cosmetic(), room_speed);
            let settling = std::mem::take(&mut self.settling_words);
            self.draw_visual(settling);
        }
    }

    fn step_ambient_particles(&mut self) {
        if let Some(ambient) = &mut self.ambient {
            let timing = frame_timing(
                &self.frame_times,
                self.state.tick,
                self.config,
                self.state.clock,
            );
            let particles = ambient.advance(timing.delta_time_us);
            self.draw_visual(particles * PARTICLE_WORDS);
        }
    }

    fn check_result(&mut self) {
        self.state.result_check_delay -= 1.0;
        if self.state.result_check_delay > 0.0 || self.state.winner.is_some() {
            return;
        }
        let player_dead = self.state.player.health.hp < 1.0;
        let winner = if self.is_oak {
            // Oak records credit the player when the damage challenge ends.
            if !player_dead {
                return;
            }
            OutcomeWinner::Player
        } else if self.state.opponent.health.hp < 1.0 {
            self.state.tie_breaker_used = player_dead;
            OutcomeWinner::Player
        } else if player_dead {
            OutcomeWinner::Opponent
        } else {
            return;
        };
        self.state.winner = Some(winner);
        self.state.in_combat = false;
        self.final_hp = Some([self.state.player.health.hp, self.state.opponent.health.hp]);
        self.state.freeze_combat_timer = Some(
            self.state
                .clock
                .timer_frames(5.0 * (self.state.clock.rate() / 60.0)),
        );
        self.stop_all_items();
    }

    /// Adds back the frame a frozen item lost to the countdown.
    fn pause_frozen_items(&mut self) {
        for side in [Side::Player, Side::Opponent] {
            for item in &mut self.state.tower_mut(side).items {
                if item.freeze.is_frozen() {
                    item.cooldown_timer = freeze_pause_cooldown(item.cooldown_timer);
                }
            }
        }
    }

    fn step_sudden_death(&mut self) {
        let clock = self.state.clock;
        let before = self.state.vital_snapshot();
        let counted_down = self.state.sudden_death.start;
        let sd_tick = self.state.sudden_death.step(
            clock,
            &mut self.state.opponent.health,
            &mut self.state.player.health,
        );
        if self.config.exact_visuals && self.state.sudden_death.start && !counted_down {
            self.flames.start(self.state.rng.cosmetic(), clock.rate());
        }
        if let Some(tick) = sd_tick {
            // Sudden Death never breaks off pieces.
            self.draw_visual(2 * NUMBER_WORDS);
            self.state.sudden_death_tick_count =
                self.state.sudden_death_tick_count.saturating_add(1);
            let tick_idx = self.state.sudden_death_tick_count;
            let after_both = self.state.vital_snapshot();
            let mid = oakentower_records::VitalSnapshot {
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
                || EventKind::SuddenDeathTick {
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
                || EventKind::SuddenDeathTick {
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

    /// Runs the turn of an item: its cast and the abilities that act on every turn.
    fn step_item(&mut self, item_ref: ItemRef) {
        let item = &self.state.tower(item_ref.side).items[item_ref.index];
        let acts = item.acts_every_turn;
        // Diamond Axe checks the item it faces after its own cast, all others before.
        let acts_after_cast = acts && item.slug == "diamond_axe";
        if acts && !acts_after_cast {
            self.step_every_turn(item_ref);
        }
        self.step_cooldown(item_ref);
        if acts_after_cast {
            self.step_every_turn(item_ref);
        }
    }

    /// Runs the ability of an item that [acts on every turn](crate::effects::acts_every_turn).
    fn step_every_turn(&mut self, item_ref: ItemRef) {
        self.step_executioner(item_ref);
        crate::effects::refill_faced_item(&mut self.state, item_ref.side, item_ref.index);
        let ItemRef { side, index, .. } = item_ref;
        if crate::effects::watch_faced_item(&mut self.state, side, index) {
            self.draw_effect(side, DIAMOND_AXE_DRAWS);
        }
    }

    /// Casts an item whose cooldown has run out.
    fn step_cooldown(&mut self, item_ref: ItemRef) {
        let clock = self.state.clock;
        let (should_fire_now, multicast_event) = {
            let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
            if !item.active {
                return;
            }
            // Items without a cooldown stay passive.
            let Some(rem) = item.cooldown_timer else {
                return;
            };
            item.base_cooldown = clamp_base_cooldown(item.base_cooldown);
            // The minimum only takes effect after a restart on this turn.
            let restart_length = item.active_cooldown;
            item.active_cooldown = turn_cooldown(item, clock);
            // An item without Charges stays at its full cooldown, so a refill starts a new one.
            if !item.has_charge() {
                item.hold_cooldown(clock);
                return;
            }
            if rem > 0.0 {
                return;
            }
            // The timer ends below 0 only if it keeps partial frames. The next cooldown is shorter
            // by that much.
            item.cooldown_timer = Some(restart_cooldown_timer(restart_length, clock) + rem);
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
                || EventKind::Multicast {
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
            let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
            if item.active && !item.has_charge() {
                item.hold_cooldown(clock);
            }
        }
    }

    /// Executes one item activation cast.
    fn activate_item(&mut self, side: Side, index: usize) {
        let item = &mut self.state.tower_mut(side).items[index];
        if !item.active || !item.has_charge() {
            return;
        }
        if let Some(c) = item.charges_left.as_mut() {
            *c = (*c - 1.0).max(0.0);
        }
        item.casts = item.casts.saturating_add(1);
        item.totals.triggers = item.totals.triggers.saturating_add(1);
        item.cast_queue.activating = true;

        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        let item = &self.state.tower(side).items[index];
        self.recorder.push(
            EventPhase::Trigger,
            side,
            || EventKind::Trigger {
                source_instance_id: Observed::Observed(item.instance_id),
                source_slug: Observed::Observed(item.slug.clone()),
                multicast_index: Observed::Observed(item.multicast_cast_index),
            },
            vitals,
            vitals,
            cursor,
        );

        let mut payload = {
            let item = &self.state.tower(side).items[index];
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
                projectile_hit_distance: item.projectile_hit_distance,
                projectile_half_size: item.projectile_half_size,
                projectile_bbox: item.projectile_bbox,
                damage: item.effective_damage(),
                crit: item.effective_crit(),
                shield: item.effective_shield(),
                heal: item.effective_heal(),
                bleed: item.effective_bleed(),
                burn: item.effective_burn(),
                poison: item.effective_poison(),
                shock: item.effective_shock(),
                lifesteal: item.lifesteal,
            }
        };

        // Abilities that respond to a cast run before its hit. An item that strengthens itself
        // this way, such as Glacier, still hits with the stats it had before.
        crate::effects::apply_cast_listeners(&mut self.state, side, index);
        self.signal(
            EventPhase::Trigger,
            side,
            CombatSignal::Triggered { source_idx: index },
        );

        let crit_mult = if payload.is_ranged {
            self.execute_ranged_cast(&mut payload, index)
        } else {
            self.execute_melee_cast(&payload, index)
        };

        if self.config.exact_visuals {
            let effect = cast_draws(&self.state, side, index, crit_mult > 1.0);
            self.draw_effect(side, effect);
        }
        let before = self.state.vital_snapshot();
        let outcome =
            crate::effects::apply_on_trigger_effect(&mut self.state, side, index, crit_mult);
        self.record_vital_change(EventPhase::Trigger, side, &payload.slug, before);
        self.apply_trigger_outcome(&payload, outcome);
        if crate::effects::repeats_on_trigger(&payload.slug, payload.tier) {
            self.run_start_of_combat_effect(EventPhase::Trigger, side, index);
        }
        if payload.slug == "dark_necklace" {
            let rounds = crate::effects::dark_necklace_rounds(payload.tier);
            self.repeat_start_of_combat(EventPhase::Trigger, side, rounds, true);
        }

        self.state.tower_mut(side).items[index]
            .cast_queue
            .activating = false;
    }

    /// Records HP and Shield changes an ability made outside of hits and heals.
    fn record_vital_change(
        &mut self,
        phase: EventPhase,
        owner: Side,
        source: &str,
        before: VitalSnapshot,
    ) {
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

    /// Applies the tower-level results of an on-trigger ability.
    fn apply_trigger_outcome(&mut self, payload: &CastPayload, outcome: TriggerOutcome) {
        let (owner, target_side) = (payload.owner, payload.target_side);
        if outcome.bleed > 0.0 {
            if payload.slug == "amethyst_bow" {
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
            let vitals = self.state.vital_snapshot();
            let clock = self.state.clock;
            let tower = self.state.tower_mut(owner);
            tower
                .status_timers
                .apply_poison(&mut tower.statuses, outcome.self_poison, clock);
            tower
                .status_sources
                .poison
                .add(SELF_INFLICTED, outcome.self_poison);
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
    fn discharge_after_hit(&mut self, target_side: Side, limit: u32) {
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
            let before = self.state.vital_snapshot();
            let (tower, enemy) = self.state.tower_and_enemy(target_side);
            let result = discharge_shock(
                &mut tower.statuses,
                &mut tower.health,
                tower.shock_damage,
                enemy.active_zeus_stars(),
            );
            self.report_shock(EventPhase::ProjectileImpact, target_side, result, before);
        }
        if enough {
            let tower = self.state.tower_mut(target_side);
            tower.status_timers.restart_shock(&tower.statuses, clock);
        }
    }

    /// Deals the current Poison damage once without touching the Poison timer.
    fn trigger_poison_damage(&mut self, owner: Side, target_side: Side) {
        let before = self.state.vital_snapshot();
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

    fn record_status_damage(
        &mut self,
        phase: EventPhase,
        target_side: Side,
        status: &str,
        stacks: f64,
        amount: f64,
        before: VitalSnapshot,
    ) {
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

    /// Lets the items of `owner` respond to `signal` and applies their results.
    fn signal(&mut self, phase: EventPhase, owner: Side, signal: CombatSignal) {
        // The game draws the answers to a cast after its Crit roll. See `draw_reactions`.
        if !matches!(signal, CombatSignal::Triggered { .. }) {
            self.draw_reactions(owner, signal);
        }
        let before = self.state.vital_snapshot();
        let outcomes = apply_reactions(&mut self.state, owner, signal);
        self.record_vital_change(phase, owner, "reaction", before);
        let target_side = CombatState::opposing_side(owner);
        for outcome in outcomes {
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

    /// Launches a projectile with fixed damage that carries none of the item's own stats.
    fn launch_orb(&mut self, owner: Side, source_instance_id: u64, damage: f64) {
        let items = &self.state.tower(owner).items;
        let Some(item) = items.iter().find(|it| it.instance_id == source_instance_id) else {
            return;
        };
        let origin = item.position;
        let team = projectile_team(owner);
        let target = Point {
            x: orb_target_x(team),
            y: draw_projectile_y_target(
                self.state
                    .rng
                    .decision(crate::state::random::Cause::Projectile),
            ) as f64,
        };
        let kind = ProjectileKind::GlowingOrb;
        let mut orb = ActiveProjectile::spawn(
            kind,
            team,
            origin,
            target,
            ORB_SPEED,
            ORB_SCALE,
            self.state.clock,
            &mut self.state.rng,
        );
        orb.hit_distance = ORB_HIT_DISTANCE;
        if self
            .state
            .clock
            .quirks
            .has(GameQuirk::SpinChangesHitDistance)
        {
            orb.set_outline(HitOutline {
                scale: ORB_SCALE,
                ..drawn_outline("", kind)
            });
        }
        self.launch_fixed_projectile(owner, source_instance_id, origin, orb, damage);
    }

    /// Adds a projectile that only deals `damage` and never crits.
    fn launch_fixed_projectile(
        &mut self,
        owner: Side,
        source_instance_id: u64,
        origin: Point,
        mut active: ActiveProjectile,
        damage: f64,
    ) {
        let first_step = self.launch(&mut active);
        let id = self.state.next_projectile_id;
        self.state.next_projectile_id = id.saturating_add(1);
        let target_side = CombatState::opposing_side(owner);
        self.flying_kinds |= kind_bit(active.kind);
        self.state.projectiles.push(CombatProjectile {
            id,
            source_instance_id,
            owner,
            target_side,
            active,
            damage,
            crit_percent: 0.0,
            cast_is_crit: false,
            bleed: 0.0,
            burn: 0.0,
            poison: 0.0,
            shock: 0.0,
            shield: 0.0,
            has_lifesteal: false,
            parent_pos: Some(origin),
            first_step,
            launch_tick: self.state.tick,
        });
        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        self.recorder.push(
            EventPhase::Trigger,
            owner,
            || EventKind::ProjectileSpawn {
                projectile_id: Observed::Observed(id),
                source_instance_id: Observed::Observed(source_instance_id),
                target_side,
                damage: Observed::Observed(damage),
                is_crit: Observed::Observed(false),
            },
            vitals,
            vitals,
            cursor,
        );
    }

    /// Deals ability damage that is not an item hit, so Bleed and Crits do not apply.
    fn deal_ability_damage(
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
        let before = self.state.vital_snapshot();
        self.draw_hit(
            target_side,
            damage,
            self.state.tower(target_side).health.shield,
        );
        let dmg_res =
            apply_direct_damage(&mut self.state.tower_mut(target_side).health, damage, true);
        self.state.tower_mut(owner).total_damage_dealt += dmg_res.requested;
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

    fn add_shield(&mut self, phase: EventPhase, owner: Side, source_instance_id: u64, shield: f64) {
        let before = self.state.vital_snapshot();
        apply_shield(&mut self.state.tower_mut(owner).health, shield);
        let tower = self.state.tower_mut(owner);
        tower.total_defense += shield;
        if let Some(totals) = tower.totals_mut(source_instance_id) {
            totals.shield += shield;
        }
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

    /// Executioner kills an enemy tower whose HP fell to its threshold, once per fight.
    fn step_executioner(&mut self, item_ref: ItemRef) {
        let owner = item_ref.side;
        if !crate::effects::can_execute(&self.state, owner, item_ref.index) {
            return;
        }
        let before = self.state.vital_snapshot();
        // An execution always breaks off the most pieces.
        self.draw_hit(CombatState::opposing_side(owner), f64::INFINITY, 0.0);
        let target = self.state.tower_mut(CombatState::opposing_side(owner));
        let executed = std::mem::take(&mut target.health.hp);
        let it = &mut self.state.tower_mut(owner).items[item_ref.index];
        it.trigger_count = 1;
        it.totals.damage += executed;
        self.record_vital_change(EventPhase::Trigger, owner, "executioner", before);
    }

    /// Shield of a cast. It can only Crit with the Turtle perk.
    fn shield_with_crit(&self, owner: Side, shield: f64, is_crit: bool) -> f64 {
        let can_crit = self.state.tower(owner).shield_can_crit;
        self.scale_if(is_crit && can_crit, owner, shield)
    }

    /// Heal of a cast. It can only Crit with the Chosen perk.
    fn heal_with_crit(&self, owner: Side, heal: f64, is_crit: bool) -> f64 {
        let can_crit = self.state.tower(owner).heal_can_crit;
        self.scale_if(is_crit && can_crit, owner, heal)
    }

    /// Multiplies `value` with the current Crit multiplier of `owner` if `crits`.
    fn scale_if(&self, crits: bool, owner: Side, value: f64) -> f64 {
        if crits {
            let jaws = self.state.tower(owner).active_sapphire_stars();
            scale_crit_value(value, sapphire_crit_multiplier(jaws))
        } else {
            value
        }
    }

    /// Runs the abilities that respond to a critical cast.
    fn respond_to_crit(&mut self, owner: Side, source_instance_id: u64) {
        crate::effects::apply_on_crit_effect(&mut self.state, owner, source_instance_id);
        self.signal(EventPhase::Trigger, owner, CombatSignal::Crit);
    }

    /// Launches the projectiles of one cast and returns the cast's Crit multiplier.
    fn execute_ranged_cast(&mut self, payload: &mut CastPayload, index: usize) -> f64 {
        let clock = self.state.clock;

        // Early target Y-coordinate draw during ranged item activation
        let _yy = draw_projectile_y_target(self.state.rng.cosmetic());

        if self.config.model_extra_activation_rng && !self.config.exact_visuals {
            let _ = draws::single_word_below(self.state.rng.cosmetic(), 3);
        }

        if self.config.exact_visuals {
            self.draw_visual(cast_sound_words(&payload.slug));
        }

        // Cast-time crit roll (projectile impact rolls its own independent crit)
        let spawn_crit = crit_roll(self.state.rng.crit(payload.crit), payload.crit);
        if spawn_crit.is_crit {
            self.respond_to_crit(payload.owner, payload.instance_id);
            // The projectile already carries damage gained from this Crit.
            payload.damage = self.state.tower(payload.owner).items[index].effective_damage();
        }
        self.draw_reactions(payload.owner, CombatSignal::Triggered { source_idx: index });

        let team = projectile_team(payload.owner);
        let item = &mut self.state.tower_mut(payload.owner).items[index];
        let shots_before = f64::from(item.shots_since_turn);
        item.shots_since_turn += 1;
        let mut target_x = linear_target_x(team);
        if clock.quirks.has(GameQuirk::SecondShotAimsFurther) {
            target_x += shots_before * extra_shot_offset(team);
        }
        let kind = payload.projectile_kind.unwrap_or(ProjectileKind::Arrow);
        let (speed, scale) = kind
            .fixed_launch(clock)
            .unwrap_or((payload.projectile_base_speed, payload.projectile_scale));

        // The projectile is created before its target height is drawn.
        let mut active = ActiveProjectile::spawn_then_aim(
            kind,
            team,
            payload.position,
            |rng| Point {
                x: target_x,
                y: draw_projectile_y_target(rng) as f64,
            },
            speed,
            scale,
            clock,
            self.state
                .rng
                .decision(crate::state::random::Cause::Projectile),
        );
        let target = Point {
            x: target_x,
            y: active.target.y,
        };

        active.hit_distance = payload.projectile_hit_distance;
        active.half_size = payload.projectile_half_size;
        active.bbox = payload.projectile_bbox;
        let first_step = self.launch(&mut active);

        let projectile_id = self.state.next_projectile_id;
        self.state.next_projectile_id = self.state.next_projectile_id.saturating_add(1);

        self.flying_kinds |= kind_bit(active.kind);
        self.state.projectiles.push(CombatProjectile {
            id: projectile_id,
            source_instance_id: payload.instance_id,
            owner: payload.owner,
            target_side: payload.target_side,
            active,
            damage: payload.damage,
            crit_percent: payload.crit,
            cast_is_crit: spawn_crit.is_crit,
            bleed: payload.bleed,
            burn: payload.burn,
            poison: payload.poison,
            shock: payload.shock,
            shield: self.shield_with_crit(payload.owner, payload.shield, spawn_crit.is_crit),
            has_lifesteal: payload.intrinsic_lifesteal || payload.lifesteal > 0.0,
            parent_pos: Some(payload.position),
            first_step,
            launch_tick: self.state.tick,
        });

        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        self.recorder.push(
            EventPhase::Trigger,
            payload.owner,
            || EventKind::ProjectileSpawn {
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

        // The result screen uses the Crit of the cast, even if the projectile rolls again.
        let cast_damage = self.scale_if(spawn_crit.is_crit, payload.owner, payload.damage);
        self.count_damage(payload.owner, payload.instance_id, cast_damage);

        // A ranged item heals when it fires. Everything else lands with the projectile.
        let heal = self.heal_with_crit(payload.owner, payload.heal, spawn_crit.is_crit);
        self.gain_heal(
            EventPhase::Trigger,
            payload.owner,
            payload.instance_id,
            heal,
        );

        // Artillery slot spawns 2 bonus projectiles reusing `target_y`.
        if payload.slot_kind == SlotKind::Artillery {
            for _ in 0..2 {
                let mut art_active = ActiveProjectile::spawn_artillery_slot(
                    team,
                    payload.position,
                    target,
                    clock,
                    &mut self.state.rng,
                );
                if clock.quirks.has(GameQuirk::SpinChangesHitDistance) {
                    art_active.set_outline(drawn_outline("", art_active.kind));
                }
                self.launch_fixed_projectile(
                    payload.owner,
                    payload.instance_id,
                    payload.position,
                    art_active,
                    10.0,
                );
            }
        }

        if spawn_crit.is_crit {
            sapphire_crit_multiplier(self.state.tower(payload.owner).active_sapphire_stars())
        } else {
            1.0
        }
    }

    /// Resolves the hit of one cast and returns its Crit multiplier.
    fn execute_melee_cast(&mut self, payload: &CastPayload, index: usize) -> f64 {
        if self.config.exact_visuals {
            self.draw_visual(TARGET_HEIGHT_WORDS + cast_sound_words(&payload.slug));
        }
        if self.config.model_extra_activation_rng && !self.config.exact_visuals {
            let _ = draws::single_word_below(self.state.rng.cosmetic(), 3);
        }

        let crit = crit_roll(self.state.rng.crit(payload.crit), payload.crit);
        if crit.is_crit {
            self.respond_to_crit(payload.owner, payload.instance_id);
        }
        self.draw_reactions(payload.owner, CombatSignal::Triggered { source_idx: index });
        let mult = if crit.is_crit {
            if self.draws_estimated_visuals() {
                let _ = crit_vfx_rng_burn(self.state.rng.cosmetic());
            }
            let stars = self.state.tower(payload.owner).active_sapphire_stars();
            sapphire_crit_multiplier(stars)
        } else {
            1.0
        };

        // A Crit multiplies damage only. Debuffs, Shield and Heal keep their values.
        let eff_damage = if crit.is_crit {
            scale_crit_value(payload.damage, mult)
        } else {
            payload.damage
        };
        let eff_shield = self.shield_with_crit(payload.owner, payload.shield, crit.is_crit);
        let eff_heal = self.heal_with_crit(payload.owner, payload.heal, crit.is_crit);
        let (owner, source) = (payload.owner, payload.instance_id);
        let phase = EventPhase::Trigger;

        // Bleed applies before the damage, which includes the Bleed on the target.
        if payload.bleed > 0.0 {
            self.apply_bleed(phase, owner, payload.target_side, source, payload.bleed);
        }
        self.apply_shock(phase, owner, source, payload.shock);

        let total_damage = {
            let target = self.state.tower_mut(payload.target_side);
            melee_hit_damage(eff_damage, 0.0, &mut target.statuses.bleed)
        };

        if total_damage > 0.0 {
            self.count_damage(owner, source, eff_damage);
            self.draw_attack(payload.target_side, total_damage);
            let before = self.state.vital_snapshot();
            let dmg_res = apply_direct_damage(
                &mut self.state.tower_mut(payload.target_side).health,
                total_damage,
                true,
            );
            self.state.tower_mut(payload.owner).total_damage_dealt += dmg_res.requested;
            self.credit_hit(
                payload.owner,
                payload.instance_id,
                eff_damage,
                total_damage - eff_damage,
            );
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                EventPhase::Trigger,
                payload.owner,
                || EventKind::DirectDamage {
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
        }

        self.gain_shield(phase, owner, source, eff_shield);
        self.gain_heal(phase, owner, source, eff_heal);
        if total_damage > 0.0 && (payload.intrinsic_lifesteal || payload.lifesteal > 0.0) {
            self.apply_lifesteal(phase, owner, source, total_damage);
        }
        self.apply_burn(phase, owner, source, payload.burn);
        self.apply_poison(phase, owner, source, payload.poison);
        mult
    }

    /// Heals the tower of `owner` once for a share of `damage`.
    fn apply_lifesteal(&mut self, phase: EventPhase, owner: Side, source: u64, damage: f64) {
        let ls = lifesteal_amount(damage);
        if ls <= 0.0 {
            return;
        }
        // Of several Red Roses only the last one in turn order counts, even if another is stronger.
        let quirks = self.state.clock.quirks;
        let shares = if quirks.has(GameQuirk::RedRoseSharesAreHigher) {
            [0.2, 0.4, 0.6, 0.8]
        } else {
            [0.2, 0.3, 0.4, 0.8]
        };
        let mut roses = self.state.tower(owner).items.iter().rev();
        let rose = roses.find(|it| it.active && it.slug == "red_rose");
        let share = rose.map_or(0.0, |it| shares[usize::from(it.tier)]);
        let new_max_hp = (ls * share).round_ties_even();
        let before = self.state.vital_snapshot();
        let tower = self.state.tower_mut(owner);
        // The heal comes first, so the higher maximum only helps later ones.
        apply_heal(&mut tower.health, ls);
        tower.max_hp += new_max_hp;
        self.count_heal(owner, source, ls);
        self.draw_visual(NUMBER_WORDS);
        self.use_vitality_charge(owner, source, ls);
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
        self.signal(phase, owner, CombatSignal::Lifestole { source });
    }

    /// Moves all projectiles of one kind and resolves their hits.
    fn step_projectiles(&mut self, kind: ProjectileKind) {
        let clock = self.state.clock;
        let timing = frame_timing(
            &self.frame_times,
            self.state.tick,
            self.config,
            self.state.clock,
        );
        let steps = self.projectile_steps();
        let mut index = 0;
        // Projectiles launched by the hits go to the end of the list and wait for the next tick.
        let mut end = self.state.projectiles.len();
        while index < end {
            let proj = &mut self.state.projectiles[index];
            if proj.active.kind != kind || proj.first_step > self.state.tick {
                index += 1;
                continue;
            }
            let mut result = StepResult::Flying;
            for _ in 0..steps {
                result = proj
                    .active
                    .step(clock, timing, proj.parent_pos, &mut self.state.rng);
                if result != StepResult::Flying {
                    break;
                }
            }
            if result == StepResult::Flying {
                if self.config.emit_projectile_steps {
                    self.record_projectile_step(index);
                }
                index += 1;
                continue;
            }
            let proj = self.state.projectiles.remove(index);
            end -= 1;
            if let StepResult::Impact {
                deals_impact_damage: true,
                ..
            } = result
            {
                self.draw_visual(impact_words(proj.active.kind).0);
                self.resolve_projectile_impact(&proj);
            }
        }
    }

    fn record_projectile_step(&mut self, index: usize) {
        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        let proj = &self.state.projectiles[index];
        self.recorder.push(
            EventPhase::ProjectileStep,
            proj.owner,
            || EventKind::Custom {
                name: "projectile_step".to_owned(),
                value: Observed::Observed(proj.active.position.x),
                note: format!("id={} y={:.3}", proj.id, proj.active.position.y),
            },
            vitals,
            vitals,
            cursor,
        );
    }

    /// Handles the launch tick and returns the first tick on which the projectile moves normally.
    ///
    /// A projectile launched during the turns of a tick drifts once at launch speed, even if its
    /// kind would still have a turn. One launched by a timer moves normally on the same tick, so a
    /// curve takes its first step at launch speed.
    fn launch(&self, projectile: &mut ActiveProjectile) -> u32 {
        if self.current_rank.is_none() {
            return self.state.tick;
        }
        projectile.drift();
        self.state.tick + 1
    }

    /// Resolves projectile impact damage and secondary effects.
    fn resolve_projectile_impact(&mut self, proj: &CombatProjectile) {
        let rolls_again = self
            .state
            .clock
            .quirks
            .has(GameQuirk::RangedCastRollsTwoCrits);
        let is_crit = if rolls_again {
            crit_roll(self.state.rng.crit(proj.crit_percent), proj.crit_percent).is_crit
        } else {
            proj.cast_is_crit
        };
        let mult = if is_crit {
            if self.draws_estimated_visuals() {
                let _ = crit_vfx_rng_burn(self.state.rng.cosmetic());
            }
            let stars = self.state.tower(proj.owner).active_sapphire_stars();
            sapphire_crit_multiplier(stars)
        } else {
            1.0
        };

        let eff_damage = if is_crit {
            scale_crit_value(proj.damage, mult)
        } else {
            proj.damage
        };
        let (owner, source) = (proj.owner, proj.source_instance_id);
        let phase = EventPhase::ProjectileImpact;

        // Bleed applies before the damage, which includes the Bleed on the target.
        if proj.bleed > 0.0 {
            self.apply_bleed(phase, owner, proj.target_side, source, proj.bleed);
        }

        let total_damage = if eff_damage > 0.0 {
            eff_damage + self.state.tower(proj.target_side).statuses.bleed
        } else {
            0.0
        };

        let before = self.state.vital_snapshot();
        let dmg_res = if total_damage > 0.0 {
            self.draw_attack(proj.target_side, total_damage);
            let res = apply_direct_damage(
                &mut self.state.tower_mut(proj.target_side).health,
                total_damage,
                true,
            );
            self.state.tower_mut(proj.owner).total_damage_dealt += res.requested;
            self.credit_hit(
                proj.owner,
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
            || EventKind::ProjectileImpact {
                projectile_id: Observed::Observed(proj.id),
                source_instance_id: Observed::Observed(proj.source_instance_id),
                target_side: proj.target_side,
                damage: Observed::Observed(dmg_res.requested),
                is_crit: Observed::Observed(is_crit),
                shield_absorbed: Observed::Observed(dmg_res.shield_absorbed),
            },
            before,
            after,
            cursor,
        );

        if proj.has_lifesteal {
            self.apply_lifesteal(phase, owner, source, dmg_res.requested);
        }

        self.gain_shield(phase, owner, source, proj.shield);
        self.apply_burn(phase, owner, source, proj.burn);
        self.apply_poison(phase, owner, source, proj.poison);
        self.apply_shock(phase, owner, source, proj.shock);
        if proj.active.kind != ProjectileKind::Artillery {
            let events = {
                let mut items = self.state.tower(owner).items.iter();
                items
                    .find(|it| it.instance_id == source)
                    .map_or(0, |it| shock_events_on_hit(&it.slug, it.tier))
            };
            self.discharge_after_hit(proj.target_side, events);
        }
        self.draw_visual(impact_words(proj.active.kind).1);
    }

    /// Gives Shield to the tower of `owner`.
    fn gain_shield(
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
    fn gain_heal(&mut self, phase: EventPhase, owner: Side, source_instance_id: u64, heal: f64) {
        if heal <= 0.0 {
            return;
        }
        let before = self.state.vital_snapshot();
        apply_heal(&mut self.state.tower_mut(owner).health, heal);
        self.count_heal(owner, source_instance_id, heal);
        self.draw_visual(NUMBER_WORDS);
        self.use_vitality_charge(owner, source_instance_id, heal);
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
        self.signal(
            phase,
            owner,
            CombatSignal::Healed {
                source: source_instance_id,
            },
        );
    }

    /// Applies Burn to the enemy of `owner`.
    fn apply_burn(&mut self, phase: EventPhase, owner: Side, source_instance_id: u64, burn: f64) {
        if burn <= 0.0 {
            return;
        }
        let clock = self.state.clock;
        let target_side = CombatState::opposing_side(owner);
        let before = self.state.vital_snapshot();
        // Only used for the first interval. Later intervals follow the Staffs of `owner`.
        let staff_side = if clock
            .quirks
            .has(GameQuirk::FirstBurnIntervalUsesOpponentStaff)
        {
            Side::Opponent
        } else {
            owner
        };
        // The target can be the tower with the Staffs.
        let zeus_stars: Vec<u8> = self.state.tower(staff_side).active_zeus_stars().collect();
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
            target
                .status_timers
                .apply_burn(&mut target.statuses, total_burn, clock, zeus_stars);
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
        if self.draws_estimated_visuals() {
            let _ = status_vfx_draw(self.state.rng.cosmetic());
        }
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
    fn apply_poison(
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
        let before = self.state.vital_snapshot();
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
    fn apply_shock(&mut self, phase: EventPhase, owner: Side, source_instance_id: u64, shock: f64) {
        if shock <= 0.0 {
            return;
        }
        let clock = self.state.clock;
        let target_side = CombatState::opposing_side(owner);
        let before = self.state.vital_snapshot();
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
        // Every projectile still in the air hits now, wherever it is.
        for proj in std::mem::take(&mut self.state.projectiles) {
            // Homing orbs never deal damage on impact.
            if proj.active.kind != ProjectileKind::HomingOrb {
                self.resolve_projectile_impact(&proj);
            }
        }
        // Hits after the result check only change Shield.
        if let Some([player, opponent]) = self.final_hp {
            self.state.player.health.hp = player;
            self.state.opponent.health.hp = opponent;
        }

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
            || EventKind::Death {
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
