//! Combat simulation engine.
//!
//! This file holds the engine and the order of a tick. Its submodules hold what happens in it.

mod apply;
mod cast;
mod draws;
mod projectiles;
mod record;
mod timers;
mod triggers;

use std::sync::Arc;

use oakentower_catalog::TypedItemCatalog;
use oakentower_records::{
    EventKind, EventPhase, FrameTime, InitialState, Observed, OutcomeWinner, Side, TickSample,
    VitalSnapshot,
};
use oakentower_rng::Well512;

use crate::accounting::CombatSummary;
use crate::config::SimConfig;
use crate::effects::TransformPools;
use crate::mechanics::cooldown::freeze_pause_cooldown;
use crate::mechanics::healing::clamp_hp_upper;
use crate::mechanics::projectile::{
    FrameTiming, Point, ProjectileKind, SpriteBBox, StepResult, Team,
};
use crate::quirks::GameQuirk;
use crate::result::CombatResult;
use crate::setup::{SetupError, build_combat_state};
use crate::state::CombatState;
use crate::timeline::event::ScheduledStep;
use crate::timeline::ordering::{ItemRef, global_item_order, sort_tower_items};
use crate::timeline::quiet::skip_quiet_ticks;
use crate::timeline::scheduler::{FrameDriver, run_frame};
use crate::timeline::tick::Speed;
use crate::timeline::turns::{Turn, TurnActor, build_turns_from_order};
use crate::trace::EventRecorder;
use crate::visuals::{AmbientParticles, Flames, NUMBER_WORDS};

/// Snapshot of an item's stats needed to execute an item activation without holding borrows on `state`.
struct CastPayload {
    instance_id: u64,
    owner: Side,
    target_side: Side,
    is_artillery_slot: bool,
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

/// Recorded frame timing of `tick`, or `default_timing` if none was recorded.
#[inline]
fn frame_timing(times: &[FrameTime], tick: u32, default_timing: FrameTiming) -> FrameTiming {
    if times.is_empty() {
        return default_timing;
    }
    match times.binary_search_by_key(&tick, |time| time.tick) {
        Ok(idx) => FrameTiming {
            delta_time_us: times[idx].delta_time_us,
        },
        Err(_) => default_timing,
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
#[derive(Debug, Clone)]
pub struct CombatEngine {
    pub state: CombatState,
    pub config: SimConfig,
    recorder: EventRecorder,
    /// Recorded frame times, sorted by tick.
    frame_times: Arc<[FrameTime]>,
    /// Precomputed timing used when `frame_times` has no entry for a tick.
    default_timing: FrameTiming,
    /// Activation order. It only changes when Wild Magic replaces an item.
    item_order: Arc<[ItemRef]>,
    /// Turns of a tick after the timers.
    turns: Arc<[Turn]>,
    /// For every turn, the projectile kinds from it up to the next turn of another actor.
    kinds_ahead: Arc<[KindsAhead]>,
    /// The turns with a Multicast beat or a Shock timer: items and towers.
    beat_turns: Arc<[Turn]>,
    /// Bit set of the projectile kinds that may be in the air.
    flying_kinds: u64,
    /// Number of in-flight projectiles with a pending launch timer.
    pending_launch_timers: u32,
    /// Rank of the running turn. `None` while timers run.
    current_rank: Option<u32>,
    /// HP of the player and the opponent when the result check ended the fight.
    final_hp: Option<[f64; 2]>,
    is_oak: bool,
    /// False once every item's `soc_timer` has fired (reset when Wild Magic creates an item).
    has_pending_soc: bool,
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
        let turns = build_turns_from_order(&item_order);
        let beat_turns = beat_turns(&turns);
        let kinds_ahead = kinds_ahead(&turns);
        let mut frame_times = initial.frame_times.clone();
        frame_times.sort_by_key(|time| time.tick);
        let default_timing = config
            .frame_timing
            .unwrap_or_else(|| FrameTiming::from_clock(state.clock));
        let has_pending_soc = !item_order.is_empty();
        Ok(Self {
            state,
            config,
            recorder,
            frame_times: frame_times.into(),
            default_timing,
            item_order: item_order.into(),
            beat_turns: beat_turns.into(),
            kinds_ahead: kinds_ahead.into(),
            turns: turns.into(),
            flying_kinds: 0,
            pending_launch_timers: 0,
            current_rank: None,
            final_hp: None,
            is_oak: initial.is_oak(),
            has_pending_soc,
            ambient: config
                .exact_visuals
                .then(|| AmbientParticles::new(initial.particle_carry.unwrap_or(0.0))),
            flames: Flames::default(),
            settling_words: 0,
        })
    }

    /// Clones this engine with a fresh random stream, for unrecorded multi-seed batches.
    pub fn clone_with_rng(&self, rng: Well512) -> Self {
        let mut engine = self.clone();
        engine.state.rng = rng.into();
        engine
    }

    /// Clones this engine with a fresh random stream seeded from `seed`.
    pub fn clone_with_seed(&self, seed: u32) -> Self {
        self.clone_with_rng(Well512::seeded(seed))
    }

    /// First random draw that could affect combat, or `None` if the fight was deterministic so far.
    pub fn first_decision(&self) -> Option<crate::state::random::Decision> {
        self.state.rng.first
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
    pub fn run(mut self) -> CombatResult {
        if self.config.record_events {
            let mut ticks = vec![self.state.tick_sample()];
            for tick in 1..=self.config.max_ticks {
                let ended = self.step_tick(tick);
                ticks.push(self.state.tick_sample());
                if ended {
                    break;
                }
            }
            return self.finish_result(ticks);
        }
        self.state.tick = 0;
        self.step_to(self.config.max_ticks);
        self.finish_result(Vec::new())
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

    fn finish(self, ticks: Vec<TickSample>) -> (CombatResult, CombatSummary) {
        let summary = self.summary();
        let result = self.finish_result(ticks);
        (result, summary)
    }

    fn finish_result(mut self, ticks: Vec<TickSample>) -> CombatResult {
        self.state.events = self.recorder.into_events();
        let outcome = CombatResult::final_state_from(&self.state);
        CombatResult {
            events: self.state.events,
            ticks,
            outcome,
            first_decision: self.state.rng.first,
            random: self.state.rng.into_stream(),
        }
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
        let steps = self.projectile_steps();
        let clock = self.state.clock;
        let (default_timing, frame_times) = (self.default_timing, &self.frame_times);
        if steps == 1 {
            skip_quiet_ticks(
                &mut self.state,
                last,
                |proj, next_tick| {
                    proj.first_step > next_tick
                        || proj.active.launch_timer.is_some()
                        || proj.active.may_hit_next()
                },
                |state| {
                    state.rng.tick = state.tick;
                    let timing = frame_timing(frame_times, state.tick, default_timing);
                    for proj in &mut state.projectiles {
                        let result = proj.active.advance_motion(clock, timing);
                        debug_assert_eq!(result, StepResult::Flying, "hit on a quiet tick");
                    }
                },
            );
        } else {
            skip_quiet_ticks(
                &mut self.state,
                last,
                |proj, next_tick| {
                    proj.first_step > next_tick
                        || proj.active.launch_timer.is_some()
                        || proj.active.may_hit_within(
                            steps,
                            clock,
                            frame_timing(frame_times, next_tick, default_timing),
                        )
                },
                |state| {
                    state.rng.tick = state.tick;
                    let timing = frame_timing(frame_times, state.tick, default_timing);
                    for proj in &mut state.projectiles {
                        for _ in 0..steps {
                            let result = proj.active.advance_motion(clock, timing);
                            debug_assert_eq!(result, StepResult::Flying, "hit on a quiet tick");
                        }
                    }
                },
            );
        }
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
        if self.recorder.is_enabled() {
            self.recorder.set_tick(tick);
            self.state.order = self.recorder.next_order();
        }
        self.sort_new_items();
        if tick == SPEED_SWITCH_TICK {
            self.halve_early_status_timers();
        }

        let ended = run_frame(self);
        if self.recorder.is_enabled() {
            self.state.order = self.recorder.next_order();
        }
        ended
    }

    /// Captures tower vitals only when events are being recorded.
    #[inline]
    pub(super) fn snapshot_vitals(&self) -> VitalSnapshot {
        if self.recorder.is_enabled() {
            self.state.vital_snapshot()
        } else {
            VitalSnapshot::default()
        }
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
        let item_order = global_item_order(&self.state);
        let turns = build_turns_from_order(&item_order);
        let beat_turns = beat_turns(&turns);
        let kinds_ahead = kinds_ahead(&turns);
        self.item_order = item_order.into();
        self.turns = turns.into();
        self.beat_turns = beat_turns.into();
        self.kinds_ahead = kinds_ahead.into();
        self.has_pending_soc = true;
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
        if self.state.projectiles.is_empty() {
            self.flying_kinds = 0;
            self.pending_launch_timers = 0;
        } else {
            self.flying_kinds = self
                .state
                .projectiles
                .iter()
                .fold(0, |kinds, proj| kinds | kind_bit(proj.active.kind));
        }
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
        for tower in [&mut self.state.player, &mut self.state.opponent] {
            if !tower.has_frozen {
                continue;
            }
            for item in &mut tower.items {
                if item.freeze.is_frozen() {
                    item.cooldown_timer = freeze_pause_cooldown(item.cooldown_timer);
                }
            }
        }
    }

    fn step_sudden_death(&mut self) {
        let clock = self.state.clock;
        let before = self.snapshot_vitals();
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
            if self.recorder.is_enabled() {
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
        self.pending_launch_timers = 0;
        self.flying_kinds = 0;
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
        if self.recorder.is_enabled() {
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
        }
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
