//! Scores one layout against a passive target.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, CombatSummary, PermanentGain, SimConfig};
use oakentower_model::{ItemStats, SLOT_COUNT};
use oakentower_records::{
    BoardSnapshot, EncounterChoice, InitialState, ItemSnapshot, Observed, PrngSnapshot,
    RecordedStats, SlotSnapshot,
};

use crate::build::{Board, PlacedItem, SearchError};
use crate::candidate::Layout;
use crate::optimizer::SearchConfig;

const TICKS_PER_SECOND: u32 = 60;

/// Length of the opening window in seconds.
pub(crate) const BURST_SECONDS: u32 = 10;

/// High enough that neither tower dies during a simulation.
const TARGET_HP: f64 = 1e12;
const TOWER_HP: f64 = 1e9;

/// Score of a layout. All values are damage per second at 1x speed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Score {
    /// Weighted sum of the other values.
    pub total: f64,
    /// DPS during the first 10 seconds.
    pub burst_dps: f64,
    /// DPS from second 10 to the end of the simulation.
    pub sustained_dps: f64,
    /// DPS added to the next fight by permanent gains.
    pub carry_gain: f64,
}

/// Result of one simulated fight.
struct Fight {
    /// Damage during the opening window.
    burst: f64,
    /// Damage over the whole fight.
    total: f64,
    summary: CombatSummary,
}

/// Simulates `layout` for `seconds` with each seed and averages the results.
pub(crate) fn score(
    board: &Board,
    layout: &Layout,
    catalog: &TypedItemCatalog,
    config: &SearchConfig,
    seconds: u32,
    seeds: impl Iterator<Item = u32>,
) -> Result<Score, SearchError> {
    let stats: Vec<ItemStats> = board.items.iter().map(|i| i.stats).collect();
    let (mut burst, mut sustained, mut carry, mut runs) = (0.0, 0.0, 0.0, 0u32);
    for seed in seeds {
        let fight = simulate(board, layout, &stats, 0.0, catalog, seconds, seed)?;
        burst += fight.burst / f64::from(BURST_SECONDS);
        sustained += (fight.total - fight.burst) / f64::from(seconds - BURST_SECONDS);
        if config.carry_weight != 0.0 {
            carry += carry_gain(board, layout, &stats, &fight, catalog, seconds, seed)?;
        }
        runs += 1;
    }
    let mean = |sum: f64| sum / f64::from(runs.max(1));
    let (burst_dps, sustained_dps, carry_gain) = (mean(burst), mean(sustained), mean(carry));
    Ok(Score {
        total: config.burst_weight * burst_dps
            + config.sustained_weight * sustained_dps
            + config.carry_weight * carry_gain,
        burst_dps,
        sustained_dps,
        carry_gain,
    })
}

/// Repeats the fight with the permanent gains it produced and returns the DPS difference.
fn carry_gain(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    fight: &Fight,
    catalog: &TypedItemCatalog,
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
        seconds,
        seed,
    )?;
    Ok((next.total - fight.total) / f64::from(seconds))
}

fn simulate(
    board: &Board,
    layout: &Layout,
    stats: &[ItemStats],
    shock_damage_gain: f64,
    catalog: &TypedItemCatalog,
    seconds: u32,
    seed: u32,
) -> Result<Fight, SearchError> {
    let config = SimConfig {
        record_events: false,
        ..SimConfig::default()
    };
    let initial = initial_state(board, layout, stats, seed);
    let mut engine = CombatEngine::from_initial(&initial, Some(catalog), config)
        .map_err(|e| SearchError::Simulation(e.to_string()))?;
    engine.state.opponent.shock_damage += shock_damage_gain;

    let mut burst = 0.0;
    for tick in 1..=seconds * TICKS_PER_SECOND {
        engine.step_tick(tick);
        if tick == BURST_SECONDS * TICKS_PER_SECOND {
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

fn initial_state(board: &Board, layout: &Layout, stats: &[ItemStats], seed: u32) -> InitialState {
    let mut items: Vec<ItemSnapshot> = board
        .items
        .iter()
        .zip(layout)
        .zip(stats)
        .map(|((item, &(slot, rotation)), stats)| {
            ItemSnapshot {
                instance_id: item.id,
                slug: item.slug.clone(),
                slot_index: u16::from(slot),
                tier: item.star + 1,
                cooldown: stats.cooldown,
                base_cooldown: stats.cooldown,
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

    let tower = |hp: f64, slots: Vec<SlotSnapshot>, items: Vec<ItemSnapshot>| BoardSnapshot {
        hp,
        max_hp: hp,
        slots,
        items,
        ..BoardSnapshot::default()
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
        room_speed: TICKS_PER_SECOND,
        speedup: 1,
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
            level: board.level.into(),
            shock_damage: board.shock_damage.into(),
            encounters: Observed::Observed(board.perks.iter().map(EncounterChoice::new).collect()),
            ..tower(TOWER_HP, slots, items)
        },
        opponent: tower(TARGET_HP, Vec::new(), Vec::new()),
    }
}
