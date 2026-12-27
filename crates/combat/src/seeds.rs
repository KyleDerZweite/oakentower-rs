//! Repeats one fight with different seeds and averages the results.

use oakentower_catalog::TypedItemCatalog;
use oakentower_records::{InitialState, Observed, OutcomeWinner, PrngSnapshot};

use crate::config::SimConfig;
use crate::resolver::CombatEngine;
use crate::setup::SetupError;

/// Mean and spread of one value over all fights of a batch.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Estimate {
    pub mean: f64,
    /// Sample standard deviation: how far single fights are from the mean. `0` for one fight.
    pub std_dev: f64,
    /// Standard error: how uncertain the mean itself is.
    pub std_error: f64,
}

impl Estimate {
    pub fn of(samples: &[f64]) -> Self {
        let count = samples.len() as f64;
        if samples.is_empty() {
            return Self::default();
        }
        let mean = samples.iter().sum::<f64>() / count;
        let squares: f64 = samples.iter().map(|value| (value - mean).powi(2)).sum();
        let std_dev = (squares / (count - 1.0).max(1.0)).sqrt();
        Self {
            mean,
            std_dev,
            std_error: std_dev / count.sqrt(),
        }
    }
}

/// Results of the same fight with several seeds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeedSummary {
    pub fights: u32,
    pub start_seed: u32,
    /// Share of fights won, from 0 to 1. The rest are losses and draws.
    pub player_win_rate: Estimate,
    pub opponent_win_rate: Estimate,
    /// HP left at the end. A defeated tower counts as 0.
    pub player_hp: Estimate,
    pub opponent_hp: Estimate,
    /// Damage per second dealt by the items of a tower. Sudden Death is excluded.
    pub player_dps: Estimate,
    pub opponent_dps: Estimate,
    /// Length of the fight in seconds, at the speed of the fight.
    pub seconds: Estimate,
}

/// Simulates `initial` with the seeds `start_seed`, `start_seed + 1` and so on.
///
/// The seeds replace the recorded random state, and equal arguments give equal results. Neighboring
/// seeds never share a random sequence within a batch of up to 20,000 fights.
pub fn simulate_seeds(
    initial: &InitialState,
    catalog: Option<&TypedItemCatalog>,
    config: SimConfig,
    start_seed: u32,
    fights: u32,
) -> Result<SeedSummary, SetupError> {
    let config = SimConfig {
        record_events: false,
        ..config
    };
    let mut initial = initial.clone();
    // One list of samples per value, in the order of the fields above.
    let mut samples: [Vec<f64>; 7] = Default::default();
    for offset in 0..fights {
        initial.prng = PrngSnapshot {
            saved_seed: Observed::Observed(start_seed.wrapping_add(offset)),
            ..PrngSnapshot::default()
        };
        let engine = CombatEngine::from_initial(&initial, catalog, config)?;
        let (result, summary) = engine.run_with_summary();
        let outcome = result.outcome;
        let won = |side| f64::from(u8::from(outcome.winner == Observed::Observed(side)));
        let ticks = outcome.final_tick.unwrap_or(0);
        let seconds = f64::from(ticks) / f64::from(initial.room_speed);
        let dps = |damage: f64| if seconds > 0.0 { damage / seconds } else { 0.0 };
        let values = [
            won(OutcomeWinner::Player),
            won(OutcomeWinner::Opponent),
            outcome.player_hp.unwrap_or(0.0).max(0.0),
            outcome.opponent_hp.unwrap_or(0.0).max(0.0),
            dps(summary.player.total_damage()),
            dps(summary.opponent.total_damage()),
            seconds,
        ];
        for (list, value) in samples.iter_mut().zip(values) {
            list.push(value);
        }
        if offset == 0 && result.first_decision.is_none() {
            // Preserve the original summation order and sample count.
            for list in &mut samples {
                list.resize(fights as usize, list[0]);
            }
            break;
        }
    }
    let [
        player_win_rate,
        opponent_win_rate,
        player_hp,
        opponent_hp,
        player_dps,
        opponent_dps,
        seconds,
    ] = samples.map(|list| Estimate::of(&list));
    Ok(SeedSummary {
        fights,
        start_seed,
        player_win_rate,
        opponent_win_rate,
        player_hp,
        opponent_hp,
        player_dps,
        opponent_dps,
        seconds,
    })
}
