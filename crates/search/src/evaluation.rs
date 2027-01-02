//! Scores one layout against a passive target or a rival.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{
    CombatEngine, DEFAULT_MAX_TICKS, PermanentStats, SimConfig, simulate_seeds,
};
use oakentower_model::{ItemStats, SLOT_COUNT};
use oakentower_records::{
    BoardSnapshot, EncounterChoice, InitialState, ItemSnapshot, Observed, OutcomeWinner,
    PrngSnapshot, RecordedStats, SlotSnapshot,
};

use crate::build::{Board, PlacedItem, SearchError};
use crate::candidate::Layout;
use crate::optimizer::SearchConfig;

/// Length of the opening window in seconds.
pub(crate) const BURST_SECONDS: u32 = 10;

/// Minimum seed count before passive CRN racing activates.
pub(crate) const CRN_MIN_SEEDS: u32 = 16;
/// Minimum paired seeds evaluated before passive racing can stop early.
const CRN_WARMUP_SEEDS: u32 = 8;
/// Minimum seeds that must remain for an early stop to be worthwhile.
const CRN_MIN_REMAINING: u32 = 4;
/// Upper confidence bound multiplier on paired seed differences.
const CRN_Z_THRESHOLD: f64 = 4.5;
/// Seeds required before stopping when paired differences have near-zero variance.
const CRN_ZERO_VAR_WARMUP: u32 = 16;

/// High enough that neither tower dies during a simulation.
const TARGET_HP: f64 = 1e12;
const TOWER_HP: f64 = 1e9;

/// Score of a layout.
///
/// Without a rival, all values are damage per second at 1x speed, whatever the speed of the fight
/// is. With one, only `total` and `rival` are set.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Score {
    /// Decides between layouts. Without a rival, the weighted sum of the DPS values. With one, the
    /// win rate plus a share of the HP lead that is always worth less than a single win.
    pub total: f64,
    /// DPS during the first 10 seconds.
    pub burst_dps: f64,
    /// DPS from second 10 to the end of the simulation.
    pub sustained_dps: f64,
    /// DPS added to the next fight by permanent gains.
    pub carry_gain: f64,
    /// Results against [`SearchConfig::rival`].
    pub rival: Option<RivalScore>,
}

/// Results of the fights against a rival, averaged over the seeds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RivalScore {
    /// Share of fights won, from 0 to 1. A draw is not a win.
    pub win_rate: f64,
    /// HP left minus the HP the rival has left. A defeated tower counts as 0.
    pub hp_lead: f64,
}

/// Permanent gains collected from one passive-target fight without cloning slugs or summaries.
struct PermanentGains {
    items: [(u64, PermanentStats); SLOT_COUNT as usize],
    len: usize,
    shock_damage_gain: f64,
    has_any: bool,
}

impl PermanentGains {
    fn from_engine(engine: &CombatEngine) -> Self {
        let tower = &engine.state.player;
        let mut items = [(0u64, PermanentStats::default()); SLOT_COUNT as usize];
        let mut len = 0usize;
        let mut has_any = tower.shock_damage_gain != 0.0;
        for item in &tower.items {
            if item.profile.created_tick.is_none() {
                let delta = PermanentStats::of(item).minus(item.profile.starting_stats);
                if !delta.is_zero() {
                    has_any = true;
                }
                items[len] = (item.instance_id, delta);
                len += 1;
            }
        }
        Self {
            items,
            len,
            shock_damage_gain: tower.shock_damage_gain,
            has_any,
        }
    }

    fn delta_for(&self, id: u64) -> Option<&PermanentStats> {
        self.items[..self.len]
            .iter()
            .find(|(item_id, _)| *item_id == id)
            .map(|(_, delta)| delta)
    }
}

/// Result of one simulated fight.
struct Fight {
    /// Damage during the opening window.
    burst: f64,
    /// Damage over the whole fight.
    total: f64,
    deterministic: bool,
    gains: Option<PermanentGains>,
}

/// Scores `layout` with the seeds `0..seeds`. Fights against a rival run to their end, others for
/// `seconds`.
pub(crate) fn score(
    board: &Board,
    layout: &Layout,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seeds: u32,
) -> Result<Score, SearchError> {
    let stats: Vec<ItemStats> = board.items.iter().map(|i| i.stats).collect();
    if let Some(rival) = &config.rival {
        let initial = initial_state(board, layout, &stats, config, 0);
        return score_against(rival, &initial, catalog, seeds);
    }
    let (score, _) = score_passive_impl(
        board, layout, &stats, catalog, config, seconds, seeds, false, None,
    )?
    .expect("unbounded passive scoring always completes");
    Ok(score)
}

/// Scores `layout` against a passive target over `0..seeds` and records each seed's weighted
/// total for paired CRN racing.
pub(crate) fn score_passive_recorded(
    board: &Board,
    layout: &Layout,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seeds: u32,
) -> Result<(Score, Vec<f64>), SearchError> {
    let stats: Vec<ItemStats> = board.items.iter().map(|i| i.stats).collect();
    Ok(score_passive_impl(
        board, layout, &stats, catalog, config, seconds, seeds, true, None,
    )?
    .expect("recorded passive scoring always completes"))
}

/// Scores `layout` against a passive target using paired CRN racing against `best_per_seed`.
/// Returns `None` when stopped early as statistically worse than the incumbent.
pub(crate) fn score_passive_racing(
    board: &Board,
    layout: &Layout,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seeds: u32,
    best_per_seed: &[f64],
) -> Result<Option<(Score, Vec<f64>)>, SearchError> {
    let stats: Vec<ItemStats> = board.items.iter().map(|i| i.stats).collect();
    score_passive_impl(
        board,
        layout,
        &stats,
        catalog,
        config,
        seconds,
        seeds,
        true,
        Some(best_per_seed),
    )
}

#[allow(clippy::too_many_arguments)]
fn score_passive_impl(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seeds: u32,
    record_per_seed: bool,
    best_per_seed: Option<&[f64]>,
) -> Result<Option<(Score, Vec<f64>)>, SearchError> {
    let collect_gains = config.carry_weight != 0.0;
    let template = prepare_engine(board, layout, stats, 0.0, catalog, config, 0)?;
    let (mut burst, mut sustained, mut carry) = (0.0, 0.0, 0.0);
    let mut cached_fight: Option<Fight> = None;
    let mut cached_carry_template: Option<CombatEngine> = None;
    let mut per_seed = if record_per_seed {
        Vec::with_capacity(seeds as usize)
    } else {
        Vec::new()
    };
    let mut n = 0u32;
    let mut diff_mean = 0.0;
    let mut diff_m2 = 0.0;

    let seed_total = |burst_sample: f64, sustained_sample: f64, carry_sample: f64| {
        config.burst_weight * burst_sample
            + config.sustained_weight * sustained_sample
            + config.carry_weight * carry_sample
    };

    for seed in 0..seeds {
        let fight = if let Some(first) = &cached_fight {
            first
        } else {
            let engine = if seed == 0 {
                template.clone()
            } else {
                template.clone_with_seed(seed)
            };
            let run = run_passive(engine, config, seconds, collect_gains);
            if seed == 0 && run.deterministic {
                cached_fight.insert(run)
            } else {
                let burst_sample = run.burst / f64::from(BURST_SECONDS);
                let sustained_sample = (run.total - run.burst) / f64::from(seconds - BURST_SECONDS);
                burst += burst_sample;
                sustained += sustained_sample;
                let carry_sample = if collect_gains {
                    let (gain, _) = carry_gain(
                        board, layout, stats, &run, None, catalog, config, seconds, seed,
                    )?;
                    carry += gain;
                    gain
                } else {
                    0.0
                };
                let cand_total = seed_total(burst_sample, sustained_sample, carry_sample);
                if record_per_seed {
                    per_seed.push(cand_total);
                }
                if let Some(best) = best_per_seed
                    && should_stop_racing(
                        cand_total - best[seed as usize],
                        seeds,
                        &mut n,
                        &mut diff_mean,
                        &mut diff_m2,
                    )
                {
                    return Ok(None);
                }
                continue;
            }
        };

        let burst_sample = fight.burst / f64::from(BURST_SECONDS);
        let sustained_sample = (fight.total - fight.burst) / f64::from(seconds - BURST_SECONDS);
        if !collect_gains || fight.gains.as_ref().is_none_or(|g| !g.has_any) {
            let cand_total = seed_total(burst_sample, sustained_sample, 0.0);
            // Preserve the exact summation order and sample count.
            for _ in seed..seeds {
                burst += burst_sample;
                sustained += sustained_sample;
                if record_per_seed {
                    per_seed.push(cand_total);
                }
            }
            break;
        }
        if cached_carry_template.is_none() {
            let gains = fight.gains.as_ref().expect("collected gains");
            let carried = apply_gains(board, stats, gains);
            cached_carry_template = Some(prepare_engine(
                board,
                layout,
                &carried,
                gains.shock_damage_gain,
                catalog,
                config,
                0,
            )?);
        }
        let (carry_sample, carry_det) = carry_gain(
            board,
            layout,
            stats,
            fight,
            cached_carry_template.as_ref(),
            catalog,
            config,
            seconds,
            seed,
        )?;
        let cand_total = seed_total(burst_sample, sustained_sample, carry_sample);
        if seed == 0 && carry_det {
            for _ in 0..seeds {
                burst += burst_sample;
                sustained += sustained_sample;
                carry += carry_sample;
                if record_per_seed {
                    per_seed.push(cand_total);
                }
            }
            break;
        }
        burst += burst_sample;
        sustained += sustained_sample;
        carry += carry_sample;
        if record_per_seed {
            per_seed.push(cand_total);
        }
        if let Some(best) = best_per_seed
            && should_stop_racing(
                cand_total - best[seed as usize],
                seeds,
                &mut n,
                &mut diff_mean,
                &mut diff_m2,
            )
        {
            return Ok(None);
        }
    }
    let mean = |sum: f64| sum / f64::from(seeds);
    let (burst_dps, sustained_dps, carry_gain) = (mean(burst), mean(sustained), mean(carry));
    let score = Score {
        total: config.burst_weight * burst_dps
            + config.sustained_weight * sustained_dps
            + config.carry_weight * carry_gain,
        burst_dps,
        sustained_dps,
        carry_gain,
        rival: None,
    };
    Ok(Some((score, per_seed)))
}

fn should_stop_racing(diff: f64, seeds: u32, n: &mut u32, mean: &mut f64, m2: &mut f64) -> bool {
    *n += 1;
    let delta = diff - *mean;
    *mean += delta / f64::from(*n);
    let delta2 = diff - *mean;
    *m2 += delta * delta2;
    if *n >= CRN_WARMUP_SEEDS && seeds - *n >= CRN_MIN_REMAINING && *mean < 0.0 {
        let sd = (*m2 / f64::from(*n - 1)).sqrt();
        let eps = 1e-9 * mean.abs().max(1.0);
        return (sd > eps && *mean + CRN_Z_THRESHOLD * (sd / f64::from(*n).sqrt()) < 0.0)
            || (sd <= eps && *n >= CRN_ZERO_VAR_WARMUP);
    }
    false
}

fn score_against(
    rival: &BoardSnapshot,
    initial: &InitialState,
    catalog: &TypedItemCatalog,
    seeds: u32,
) -> Result<Score, SearchError> {
    let summary = simulate_seeds(initial, Some(catalog), SimConfig::default(), 0, seeds)
        .map_err(|e| SearchError::Simulation(e.to_string()))?;
    let win_rate = summary.player_win_rate.mean;
    let hp_lead = summary.player_hp.mean - summary.opponent_hp.mean;
    // Between -1 and 1 and growing with the lead, however large it gets.
    let share = hp_lead / (initial.player.max_hp + rival.max_hp + hp_lead.abs());
    Ok(Score {
        // Two leads differ by at most half of a win.
        total: win_rate + share / (4.0 * f64::from(seeds)),
        rival: Some(RivalScore { win_rate, hp_lead }),
        ..Score::default()
    })
}

/// Scores `layout` against the configured rival, stopping early as soon as it can no longer tie
/// `min_wins_to_tie` wins. Returns `None` when stopped early.
pub(crate) fn score_rival_until(
    board: &Board,
    layout: &Layout,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seeds: u32,
    min_wins_to_tie: u32,
) -> Result<Option<Score>, SearchError> {
    let rival = config.rival.as_ref().expect("rival configured");
    let stats: Vec<ItemStats> = board.items.iter().map(|i| i.stats).collect();
    let initial = initial_state(board, layout, &stats, config, 0);
    let sim_config = SimConfig {
        record_events: false,
        ..SimConfig::default()
    };
    let template = CombatEngine::from_initial(&initial, Some(catalog), sim_config)
        .map_err(|e| SearchError::Simulation(e.to_string()))?;
    let mut wins = 0u32;
    let mut player_hp_sum = 0.0;
    let mut opponent_hp_sum = 0.0;
    for offset in 0..seeds {
        let mut engine = if offset == 0 {
            template.clone()
        } else {
            template.clone_with_seed(offset)
        };
        engine.state.tick = 0;
        engine.step_to(engine.config.max_ticks);
        let winner = engine.state.winner.unwrap_or(OutcomeWinner::Draw);
        let won = u32::from(winner == OutcomeWinner::Player);
        let player_hp = engine.state.player.health.hp.max(0.0);
        let opponent_hp = engine.state.opponent.health.hp.max(0.0);
        if offset == 0 && engine.first_decision().is_none() {
            wins = won * seeds;
            if wins < min_wins_to_tie {
                return Ok(None);
            }
            for _ in 0..seeds {
                player_hp_sum += player_hp;
                opponent_hp_sum += opponent_hp;
            }
            break;
        }
        wins += won;
        player_hp_sum += player_hp;
        opponent_hp_sum += opponent_hp;
        let remaining = seeds - (offset + 1);
        if wins + remaining < min_wins_to_tie {
            return Ok(None);
        }
    }
    let count = f64::from(seeds);
    let win_rate = f64::from(wins) / count;
    let hp_lead = player_hp_sum / count - opponent_hp_sum / count;
    let share = hp_lead / (initial.player.max_hp + rival.max_hp + hp_lead.abs());
    Ok(Some(Score {
        total: win_rate + share / (4.0 * count),
        rival: Some(RivalScore { win_rate, hp_lead }),
        ..Score::default()
    }))
}

fn apply_gains(board: &Board, stats: &[ItemStats], gains: &PermanentGains) -> Vec<ItemStats> {
    board
        .items
        .iter()
        .zip(stats)
        .map(|(item, stats)| {
            let mut next = *stats;
            if let Some(delta) = gains.delta_for(item.id) {
                delta.apply(&mut next);
            }
            next
        })
        .collect()
}

/// Repeats the fight with the permanent gains it produced and returns the DPS difference and
/// whether the repeated fight was deterministic.
#[allow(clippy::too_many_arguments)]
fn carry_gain(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    fight: &Fight,
    template: Option<&CombatEngine>,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seed: u32,
) -> Result<(f64, bool), SearchError> {
    let Some(gains) = &fight.gains else {
        return Ok((0.0, true));
    };
    if !gains.has_any {
        return Ok((0.0, true));
    }
    let engine = match template {
        Some(template) if seed == 0 => template.clone(),
        Some(template) => template.clone_with_seed(seed),
        None => {
            let carried = apply_gains(board, stats, gains);
            prepare_engine(
                board,
                layout,
                &carried,
                gains.shock_damage_gain,
                catalog,
                config,
                seed,
            )?
        }
    };
    let next = run_passive(engine, config, seconds, false);
    Ok((
        (next.total - fight.total) / f64::from(seconds),
        next.deterministic,
    ))
}

fn prepare_engine(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    shock_damage_gain: f64,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seed: u32,
) -> Result<CombatEngine, SearchError> {
    let initial = initial_state(board, layout, stats, config, seed);
    let sim_config = SimConfig {
        max_ticks: DEFAULT_MAX_TICKS / 60 * config.fps,
        record_events: false,
        ..SimConfig::default()
    };
    let mut engine = CombatEngine::from_initial(&initial, Some(catalog), sim_config)
        .map_err(|e| SearchError::Simulation(e.to_string()))?;
    engine.state.opponent.shock_damage += shock_damage_gain;
    Ok(engine)
}

/// `seconds` are those at 1x speed. At 2x speed, the same fight takes half of the ticks.
fn run_passive(
    mut engine: CombatEngine,
    config: &SearchConfig,
    seconds: u32,
    collect_gains: bool,
) -> Fight {
    let ticks_per_second = config.fps / u32::from(config.speed);
    let mut burst = 0.0;
    for (last, is_burst) in [(BURST_SECONDS, true), (seconds, false)] {
        let last = last * ticks_per_second;
        // The end of a fight does not stop the clock.
        while engine.state.tick < last {
            engine.step_to(last);
        }
        if is_burst {
            burst = engine.state.player.damage_ledger.total();
        }
    }
    Fight {
        burst,
        total: engine.state.player.damage_ledger.total(),
        deterministic: engine.first_decision().is_none(),
        gains: collect_gains.then(|| PermanentGains::from_engine(&engine)),
    }
}

fn further_stats(item: &PlacedItem) -> impl Iterator<Item = (&str, f64)> {
    let tags = item.further_stats.iter();
    tags.map(|tag| (tag.key.as_str(), tag.value))
}

/// `stats` are the current ones of the items. They can include gains of an earlier fight.
fn initial_state(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    config: &SearchConfig,
    seed: u32,
) -> InitialState {
    let mut items: Vec<ItemSnapshot> = board
        .items
        .iter()
        .zip(layout)
        .zip(stats)
        .map(|((item, &(slot, rotation)), stats)| {
            // A lasting gain changes both cooldowns.
            let gained = stats.cooldown - item.stats.cooldown;
            let base_cooldown = item.base_cooldown.map(|base| (base + gained).max(0.0));
            ItemSnapshot {
                instance_id: item.id,
                slug: item.slug.clone(),
                slot_index: u16::from(slot),
                tier: item.star + 1,
                cooldown: stats.cooldown,
                base_cooldown: base_cooldown.unwrap_or(stats.cooldown),
                damage: stats.damage,
                crit_percent: stats.crit,
                rotation: rotation.into(),
                granted_tags: Observed::Observed(item.granted_types.clone()),
                stats: RecordedStats {
                    shield: Observed::Observed(stats.shield),
                    heal: Observed::Observed(stats.heal),
                    bleed: Observed::Observed(stats.bleed),
                    burn: Observed::Observed(stats.burn),
                    poison: Observed::Observed(stats.poison),
                    shock: Observed::Observed(stats.shock),
                    multicast: Observed::Observed(stats.multicast),
                    lifesteal: Observed::Observed(stats.lifesteal),
                    charges: stats.charges.into(),
                    ..RecordedStats::default()
                },
                ..ItemSnapshot::default()
            }
            .with_stats(further_stats(item))
        })
        .collect();
    // Items without a known activation priority act in slot order.
    items.sort_by_key(|item| item.slot_index);

    let (hp, max_hp, shield, opponent) = match &config.rival {
        Some(rival) => {
            let max_hp = board.max_hp.expect("checked with the rival");
            let hp = board.hp.unwrap_or(max_hp);
            (hp, max_hp, board.start_shield, rival.clone())
        }
        None => {
            let target = BoardSnapshot {
                hp: TARGET_HP,
                max_hp: TARGET_HP,
                ..BoardSnapshot::default()
            };
            (TOWER_HP, TOWER_HP, 0.0, target)
        }
    };
    let slots = (0..SLOT_COUNT)
        .zip(board.slots.iter().zip(board.slot_stats))
        .map(|(index, (kind, stat))| SlotSnapshot {
            index,
            stat: stat.into(),
            slot_kind: Observed::Observed(kind.as_slug().to_owned()),
            ..SlotSnapshot::default()
        })
        .collect();
    InitialState {
        room_speed: config.fps,
        speedup: config.speed,
        day: Observed::Observed(board.day),
        encounter_kind: Observed::Unavailable,
        packs: (!board.packs.is_empty())
            .then(|| board.packs.clone())
            .into(),
        frame_times: Vec::new(),
        prng: PrngSnapshot {
            saved_seed: Observed::Observed(seed),
            ..PrngSnapshot::default()
        },
        player: BoardSnapshot {
            hp,
            max_hp,
            shield,
            slots,
            items,
            level: board.level.into(),
            shock_damage: board.shock_damage.into(),
            encounters: Observed::Observed(board.perks.iter().map(EncounterChoice::new).collect()),
        },
        opponent,
        particle_carry: Observed::Unavailable,
    }
}
