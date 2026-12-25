//! Scores one layout against a passive target.

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{CombatEngine, CombatSummary, PermanentGain, SimConfig};
use oakentower_model::{ItemStats, SLOT_COUNT};
use oakentower_otfr::{
    BoardSnapshot, InitialState, ItemSnapshot, NumericTag, Observed, PrngSnapshot, SlotSnapshot,
};

use crate::build::{Board, SearchError};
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
            side.permanent_gains
                .iter()
                .find(|gain| gain.instance_id == item.id)
                .map_or(*stats, |gain| carry_over(stats, gain))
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

fn carry_over(stats: &ItemStats, gain: &PermanentGain) -> ItemStats {
    let d = &gain.delta;
    ItemStats {
        cooldown: (stats.cooldown + d.cooldown).max(0.0),
        damage: stats.damage + d.damage,
        crit: stats.crit + d.crit,
        shield: stats.shield + d.shield,
        heal: stats.heal + d.heal,
        bleed: stats.bleed + d.bleed,
        burn: stats.burn + d.burn,
        poison: stats.poison + d.poison,
        shock: stats.shock + d.shock,
        multicast: (stats.multicast + d.multicast).max(0.0),
        ..*stats
    }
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

fn initial_state(board: &Board, layout: &Layout, stats: &[ItemStats], seed: u32) -> InitialState {
    let mut items: Vec<ItemSnapshot> = board
        .items
        .iter()
        .zip(layout)
        .zip(stats)
        .map(|((item, &(slot, rotation)), stats)| {
            let tag = |key: &str, value: f64| NumericTag {
                key: key.to_owned(),
                value,
            };
            let mut extra_tags = vec![
                tag("shield", stats.shield),
                tag("heal", stats.heal),
                tag("bleed", stats.bleed),
                tag("burn", stats.burn),
                tag("poison", stats.poison),
                tag("shock", stats.shock),
                tag("multicast", stats.multicast),
                tag("lifesteal", stats.lifesteal),
            ];
            extra_tags.extend(stats.charges.map(|charges| tag("charges", charges)));
            let mut snapshot = ItemSnapshot {
                instance_id: item.id,
                slug: item.slug.clone(),
                slot_index: u16::from(slot),
                tier: item.star + 1,
                cooldown: stats.cooldown,
                base_cooldown: stats.cooldown,
                damage: stats.damage,
                crit_percent: stats.crit,
                position: Observed::Unavailable,
                extra_tags,
            };
            if let Some(rotation) = rotation {
                snapshot.set_rotation(rotation);
            }
            snapshot
        })
        .collect();
    // Items without a known activation priority act in slot order.
    items.sort_by_key(|item| item.slot_index);

    let tower = |hp: f64, slots: Vec<SlotSnapshot>, items: Vec<ItemSnapshot>| BoardSnapshot {
        hp,
        max_hp: hp,
        shield: 0.0,
        slots,
        items,
        perks: Vec::new(),
        potions: Vec::new(),
    };
    let slots = (0..SLOT_COUNT)
        .zip(&board.slots)
        .map(|(index, kind)| SlotSnapshot {
            index,
            slot_kind: kind.as_slug().to_owned(),
            position: Observed::Unavailable,
        })
        .collect();
    InitialState {
        room_speed: TICKS_PER_SECOND,
        speedup: 1,
        day: Observed::Observed(board.day),
        encounter_kind: Observed::Unavailable,
        prng: PrngSnapshot {
            saved_seed: Observed::Observed(seed),
            ..PrngSnapshot::default()
        },
        player: BoardSnapshot {
            perks: board.perks.clone(),
            ..tower(TOWER_HP, slots, items)
        },
        opponent: tower(TARGET_HP, Vec::new(), Vec::new()),
    }
}
