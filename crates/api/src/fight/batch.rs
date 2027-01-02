//! Many fights with the same towers.

use super::{Fight, FightSetup, FightSide, ItemDamage, ItemGains, SideTotals, Winner, instance_id};
use crate::error::in_range;
use crate::{ApiError, BatchBlock, Request, Tower};
use oakentower_combat::{PermanentStats, SideSummary, TowerCombatState};
use oakentower_records::OutcomeWinner;
use serde::{Deserialize, Serialize};

/// Most fights in one block. A result lists every fight, so larger ones would get unwieldy.
pub const MAX_FIGHTS: u32 = 10_000;

/// Sums only have multiples of these. Adding such numbers is exact in any order, up to
/// 8 trillion for amounts and 8 billion for seconds. The values themselves can be any fraction,
/// for example a share of Burn damage, and rounding errors would depend on the order.
const AMOUNT_STEPS: f64 = 1024.0;
const SECOND_STEPS: f64 = 1_048_576.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FightBatchRequest {
    pub setup: FightSetup,
    pub block: BatchBlock,
}

impl Request for FightBatchRequest {}

/// Counts and sums of one block. Add those of all blocks, and join the `samples`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FightTally {
    pub fights: u32,
    /// Fights the player won.
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub ticks: u64,
    pub player: SideTally,
    pub opponent: SideTally,
    /// Every fight of the block in order.
    pub samples: Vec<FightSample>,
}

/// Sums over all fights. Each value is rounded to 1/1024 first, cooldowns to about a millionth.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SideTally {
    /// HP left. A tower below 0 HP counts as 0.
    pub hp_left: f64,
    /// Damage below 0 HP. For the Oak, this is all damage it took.
    pub overkill: f64,
    pub shield: f64,
    #[serde(flatten)]
    pub totals: SideTotals,
}

/// One fight, not rounded. `Fight::run` with the same seed and this `index` shows it in full.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FightSample {
    pub index: u32,
    pub winner: Winner,
    pub ticks: u32,
    pub player: SampleSide,
    pub opponent: SampleSide,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SampleSide {
    pub hp: f64,
    pub shield: f64,
    pub damage: f64,
}

impl SampleSide {
    fn of(tower: &TowerCombatState) -> Self {
        Self {
            hp: tower.health.hp,
            shield: tower.health.shield,
            damage: tower.damage_ledger.total(),
        }
    }
}

fn add(sum: &mut f64, value: f64, count: f64) {
    *sum += ((value * AMOUNT_STEPS).round() / AMOUNT_STEPS) * count;
}

fn add_seconds(sum: &mut f64, value: f64, count: f64) {
    *sum += ((value * SECOND_STEPS).round() / SECOND_STEPS) * count;
}

impl SideTally {
    fn new(tower: Option<&Tower>, side: FightSide) -> Self {
        Self {
            hp_left: 0.0,
            overkill: 0.0,
            shield: 0.0,
            totals: SideTotals::of(tower, side, &SideSummary::default()),
        }
    }

    fn add_tower(&mut self, tower: &TowerCombatState, side: FightSide, count: u32) {
        let count = f64::from(count);
        let hp = tower.health.hp;
        add(&mut self.hp_left, hp.max(0.0), count);
        add(&mut self.overkill, (-hp).max(0.0), count);
        add(&mut self.shield, tower.health.shield, count);
        let sums = &mut self.totals;
        add(&mut sums.damage, tower.damage_ledger.total(), count);
        add(
            &mut sums.max_hp_gain,
            tower.max_hp - tower.starting_max_hp,
            count,
        );
        add(&mut sums.shock_damage_gain, tower.shock_damage_gain, count);
        add(&mut sums.gold_gain, tower.gold_gain, count);
        let sources = tower.damage_ledger.entries();
        for sum in &mut sums.items {
            let id = instance_id(side, sum.id);
            if let Some(source) = sources.iter().find(|s| s.instance_id == id) {
                sum.damage.add_source(source, count);
            }
            if let Some(item) = tower
                .items
                .iter()
                .find(|it| it.profile.created_tick.is_none() && it.instance_id == id)
            {
                let delta = PermanentStats::of(item).minus(item.profile.starting_stats);
                sum.gains.add_delta(&delta, count);
            }
        }
    }
}

impl ItemDamage {
    fn add_source(&mut self, source: &oakentower_combat::SourceDamage, count: f64) {
        add(&mut self.direct, source.direct, count);
        add(&mut self.bleed, source.bleed, count);
        add(&mut self.burn, source.burn, count);
        add(&mut self.poison, source.poison, count);
        add(&mut self.shock, source.shock, count);
    }
}

impl ItemGains {
    fn add_delta(&mut self, delta: &PermanentStats, count: f64) {
        add_seconds(&mut self.cooldown, delta.cooldown, count);
        add(&mut self.damage, delta.damage, count);
        add(&mut self.crit, delta.crit, count);
        add(&mut self.shield, delta.shield, count);
        add(&mut self.heal, delta.heal, count);
        add(&mut self.bleed, delta.bleed, count);
        add(&mut self.burn, delta.burn, count);
        add(&mut self.poison, delta.poison, count);
        add(&mut self.shock, delta.shock, count);
        add(&mut self.multicast, delta.multicast, count);
    }
}

impl Fight {
    /// Repeats a fight with the random streams of a block.
    pub fn batch(&self, request: &FightBatchRequest) -> Result<FightTally, ApiError> {
        let FightBatchRequest { setup, block } = request;
        in_range("count", block.count, 1, MAX_FIGHTS)?;
        let mut streams = block.streams()?;
        let mut prepared = self.prepare(setup, false)?;
        let mut tally = FightTally {
            fights: block.count,
            wins: 0,
            losses: 0,
            draws: 0,
            ticks: 0,
            player: SideTally::new(Some(&setup.player), FightSide::Player),
            opponent: SideTally::new(setup.opponent.tower(), FightSide::Opponent),
            samples: Vec::with_capacity(block.count as usize),
        };
        let Some(first_random) = streams.next() else {
            return Ok(tally);
        };
        let template = self.engine(&mut prepared, &first_random)?;
        for (offset, random) in std::iter::once(None).chain(streams.map(Some)).enumerate() {
            let index = block.offset + offset as u32;
            let mut engine = match random {
                None => template.clone(),
                Some(rng) => template.clone_with_rng(rng),
            };
            engine.state.tick = 0;
            engine.step_to(engine.config.max_ticks);
            let winner = match engine.state.winner.unwrap_or(OutcomeWinner::Draw) {
                OutcomeWinner::Player => Winner::Player,
                OutcomeWinner::Opponent => Winner::Opponent,
                OutcomeWinner::Draw => Winner::Draw,
            };
            let ticks = engine.state.tick;
            // Only reuse the ending. A run that continues needs its own RNG state.
            let repeat = offset == 0 && engine.first_decision().is_none();
            let count = if repeat { block.count } else { 1 };
            *match winner {
                Winner::Player => &mut tally.wins,
                Winner::Opponent => &mut tally.losses,
                Winner::Draw => &mut tally.draws,
            } += count;
            tally.ticks += u64::from(ticks) * u64::from(count);
            tally
                .player
                .add_tower(&engine.state.player, FightSide::Player, count);
            tally
                .opponent
                .add_tower(&engine.state.opponent, FightSide::Opponent, count);
            let player_sample = SampleSide::of(&engine.state.player);
            let opponent_sample = SampleSide::of(&engine.state.opponent);
            for sample_index in index..index + count {
                tally.samples.push(FightSample {
                    index: sample_index,
                    winner,
                    ticks,
                    player: player_sample,
                    opponent: opponent_sample,
                });
            }
            if repeat {
                break;
            }
        }
        Ok(tally)
    }
}
