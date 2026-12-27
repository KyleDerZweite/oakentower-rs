//! Many fights with the same towers.

use super::{
    Ending, Fight, FightSetup, FightSide, ItemDamage, ItemGains, SideResult, SideTotals, Winner,
};
use crate::error::in_range;
use crate::{ApiError, BatchBlock, Request, Tower};
use oakentower_combat::SideSummary;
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

impl From<&SideResult> for SampleSide {
    fn from(side: &SideResult) -> Self {
        Self {
            hp: side.hp,
            shield: side.shield,
            damage: side.totals.damage,
        }
    }
}

fn add(sum: &mut f64, value: f64) {
    *sum += (value * AMOUNT_STEPS).round() / AMOUNT_STEPS;
}

fn add_seconds(sum: &mut f64, value: f64) {
    *sum += (value * SECOND_STEPS).round() / SECOND_STEPS;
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

    fn add(&mut self, side: &SideResult) {
        add(&mut self.hp_left, side.hp.max(0.0));
        add(&mut self.overkill, (-side.hp).max(0.0));
        add(&mut self.shield, side.shield);
        let (sums, totals) = (&mut self.totals, &side.totals);
        add(&mut sums.damage, totals.damage);
        add(&mut sums.max_hp_gain, totals.max_hp_gain);
        add(&mut sums.shock_damage_gain, totals.shock_damage_gain);
        add(&mut sums.gold_gain, totals.gold_gain);
        for (sum, item) in sums.items.iter_mut().zip(&totals.items) {
            sum.damage.add(&item.damage);
            sum.gains.add(&item.gains);
        }
    }
}

impl ItemDamage {
    fn add(&mut self, damage: &Self) {
        add(&mut self.direct, damage.direct);
        add(&mut self.bleed, damage.bleed);
        add(&mut self.burn, damage.burn);
        add(&mut self.poison, damage.poison);
        add(&mut self.shock, damage.shock);
    }
}

impl ItemGains {
    fn add(&mut self, gains: &Self) {
        add_seconds(&mut self.cooldown, gains.cooldown);
        add(&mut self.damage, gains.damage);
        add(&mut self.crit, gains.crit);
        add(&mut self.shield, gains.shield);
        add(&mut self.heal, gains.heal);
        add(&mut self.bleed, gains.bleed);
        add(&mut self.burn, gains.burn);
        add(&mut self.poison, gains.poison);
        add(&mut self.shock, gains.shock);
        add(&mut self.multicast, gains.multicast);
    }
}

impl Fight {
    /// Repeats a fight with the random streams of a block.
    pub fn batch(&self, request: &FightBatchRequest) -> Result<FightTally, ApiError> {
        let FightBatchRequest { setup, block } = request;
        in_range("count", block.count, 1, MAX_FIGHTS)?;
        let streams = block.streams()?;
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
        for (index, random) in (block.offset..).zip(streams) {
            let (result, summary) = self.simulate(&mut prepared, &random)?;
            let end = Ending::new(setup, &result, &summary);
            // Only reuse the ending. A run that continues needs its own RNG state.
            let repeat = index == block.offset && result.first_decision.is_none();
            let count = if repeat { block.count } else { 1 };
            for index in index..index + count {
                *match end.winner {
                    Winner::Player => &mut tally.wins,
                    Winner::Opponent => &mut tally.losses,
                    Winner::Draw => &mut tally.draws,
                } += 1;
                tally.ticks += u64::from(end.ticks);
                tally.player.add(&end.player);
                tally.opponent.add(&end.opponent);
                tally.samples.push(FightSample {
                    index,
                    winner: end.winner,
                    ticks: end.ticks,
                    player: (&end.player).into(),
                    opponent: (&end.opponent).into(),
                });
            }
            if repeat {
                break;
            }
        }
        Ok(tally)
    }
}
