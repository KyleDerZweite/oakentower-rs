//! Scores one layout against a passive target or a rival.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{
    CombatEngine, CombatSummary, DEFAULT_MAX_TICKS, PermanentGain, SimConfig, simulate_seeds,
};
use oakentower_model::{ItemStats, SLOT_COUNT};
use oakentower_records::{
    BoardSnapshot, EncounterChoice, InitialState, ItemSnapshot, Observed, PrngSnapshot,
    RecordedStats, SlotSnapshot,
};

use crate::build::{Board, PlacedItem, SearchError};
use crate::candidate::Layout;
use crate::optimizer::SearchConfig;

/// Length of the opening window in seconds.
pub(crate) const BURST_SECONDS: u32 = 10;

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

/// Result of one simulated fight.
struct Fight {
    /// Damage during the opening window.
    burst: f64,
    /// Damage over the whole fight.
    total: f64,
    summary: CombatSummary,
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
    let (mut burst, mut sustained, mut carry) = (0.0, 0.0, 0.0);
    for seed in 0..seeds {
        let fight = simulate(board, layout, &stats, 0.0, catalog, config, seconds, seed)?;
        burst += fight.burst / f64::from(BURST_SECONDS);
        sustained += (fight.total - fight.burst) / f64::from(seconds - BURST_SECONDS);
        if config.carry_weight != 0.0 {
            carry += carry_gain(
                board, layout, &stats, &fight, catalog, config, seconds, seed,
            )?;
        }
    }
    let mean = |sum: f64| sum / f64::from(seeds);
    let (burst_dps, sustained_dps, carry_gain) = (mean(burst), mean(sustained), mean(carry));
    Ok(Score {
        total: config.burst_weight * burst_dps
            + config.sustained_weight * sustained_dps
            + config.carry_weight * carry_gain,
        burst_dps,
        sustained_dps,
        carry_gain,
        rival: None,
    })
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

/// Repeats the fight with the permanent gains it produced and returns the DPS difference.
#[allow(clippy::too_many_arguments)]
fn carry_gain(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    fight: &Fight,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seed: u32,
) -> Result<f64, SearchError> {
    let side = &fight.summary.player;
    if side.permanent_gains.iter().all(PermanentGain::is_zero) && side.shock_damage_gain == 0.0 {
        return Ok(0.0);
    }
    let carried: Vec<ItemStats> = board
        .items
        .iter()
        .zip(stats)
        .map(|(item, stats)| {
            let mut next = *stats;
            if let Some(gain) = side
                .permanent_gains
                .iter()
                .find(|gain| gain.instance_id == item.id)
            {
                gain.apply(&mut next);
            }
            next
        })
        .collect();
    let next = simulate(
        board,
        layout,
        &carried,
        side.shock_damage_gain,
        catalog,
        config,
        seconds,
        seed,
    )?;
    Ok((next.total - fight.total) / f64::from(seconds))
}

/// `seconds` are those at 1x speed. At 2x speed, the same fight takes half of the ticks.
#[allow(clippy::too_many_arguments)]
fn simulate(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    shock_damage_gain: f64,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seed: u32,
) -> Result<Fight, SearchError> {
    let ticks_per_second = config.fps / u32::from(config.speed);
    let initial = initial_state(board, layout, stats, config, seed);
    let sim_config = SimConfig {
        max_ticks: DEFAULT_MAX_TICKS / 60 * config.fps,
        record_events: false,
        ..SimConfig::default()
    };
    let mut engine = CombatEngine::from_initial(&initial, Some(catalog), sim_config)
        .map_err(|e| SearchError::Simulation(e.to_string()))?;
    engine.state.opponent.shock_damage += shock_damage_gain;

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
    Ok(Fight {
        burst,
        total: engine.state.player.damage_ledger.total(),
        summary: engine.summary(),
    })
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
