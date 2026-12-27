//! Compare recorded fights with seeded replays, keeping only aggregate counts.

use crate::{CombatReplaySimulator, SimConfig, observation_to_fight_record};
use oakentower_catalog::TypedItemCatalog;
use oakentower_records::{
    FightObservation, FinalState, InitialState, Observed, PrngSnapshot, ReplaySimulator,
    diff_outcome,
};
use std::num::NonZeroU32;

/// Counts for one group of recordings.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HpAccuracy {
    pub count: usize,
    /// Both final HP values matched on every seed, including negative HP.
    pub exact: usize,
}

/// Accuracy across recordings. Only duels contribute to the winner count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accuracy {
    runs: NonZeroU32,
    pub duels: HpAccuracy,
    pub oak: HpAccuracy,
    /// Duels where at least half the replays matched the recorded winner.
    pub right_winner: usize,
}

/// Seed counts for a duel below the winner threshold. The extended sample includes the baseline.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct WinnerMiss {
    pub baseline_matches: u32,
    pub winner_matches: u32,
    pub outcome_matches: u32,
    pub first_outcome_seed: Option<u32>,
}

impl Accuracy {
    /// Use the same seeds from zero through `runs - 1` for every recording.
    pub fn new(runs: NonZeroU32) -> Self {
        Self {
            runs,
            duels: HpAccuracy::default(),
            oak: HpAccuracy::default(),
            right_winner: 0,
        }
    }

    /// Add one recording. Failed replays and duels without a winner leave all counts unchanged.
    pub fn observe(
        &mut self,
        observation: &FightObservation,
        catalog: &TypedItemCatalog,
        config: SimConfig,
    ) -> Result<(), String> {
        self.observe_with_check(observation, catalog, config, self.runs.get())
            .map(|_| ())
    }

    /// For a missed duel, sample up to the larger of the baseline and `check_runs`.
    /// Extra seeds never change the aggregate counts. A match covers observed final fields only.
    pub fn observe_with_check(
        &mut self,
        observation: &FightObservation,
        catalog: &TypedItemCatalog,
        config: SimConfig,
        check_runs: u32,
    ) -> Result<Option<WinnerMiss>, String> {
        let mut fight = observation_to_fight_record(observation, Some(catalog))?;
        let mut expected = fight.outcome;
        if let Some(duration) = observation.duration_sec {
            expected.final_tick =
                Observed::Observed((duration * f64::from(fight.initial.room_speed)).round() as u32);
        }
        let oak = observation.meta.encounter.as_deref() == Some("the_oak");
        if !oak && matches!(expected.winner, Observed::Unavailable) {
            return Err("duel has no recorded winner".into());
        }
        let mut sample = WinnerMiss::default();
        let baseline = self.runs.get();
        let threshold = baseline.div_ceil(2);
        let mut exact = true;
        for seed in 0..baseline.max(check_runs) {
            if seed == baseline && (oak || sample.baseline_matches >= threshold) {
                break;
            }
            let result = seeded_outcome(&mut fight.initial, catalog, config, seed)?;
            sample.winner_matches += u32::from(result.winner == expected.winner);
            if !oak && diff_outcome(&expected, &result, 1e-6).is_none() {
                sample.outcome_matches += 1;
                sample.first_outcome_seed.get_or_insert(seed);
            }
            if seed < baseline {
                sample.baseline_matches = sample.winner_matches;
                exact &= result.player_hp == expected.player_hp
                    && result.opponent_hp == expected.opponent_hp;
            }
        }
        let group = if oak {
            &mut self.oak
        } else {
            self.right_winner += usize::from(sample.baseline_matches >= threshold);
            &mut self.duels
        };
        group.count += 1;
        group.exact += usize::from(exact);
        Ok((!oak && sample.baseline_matches < threshold).then_some(sample))
    }
}

/// Shared sample size for fixture verification and winner diagnostics.
pub const STOCHASTIC_SEEDS: u32 = 100;

/// Replace the initial RNG snapshot and replay one seed without collecting events.
pub fn seeded_outcome(
    initial: &mut InitialState,
    catalog: &TypedItemCatalog,
    config: SimConfig,
    seed: u32,
) -> Result<FinalState, String> {
    initial.prng = PrngSnapshot {
        saved_seed: Observed::Observed(seed),
        ..PrngSnapshot::default()
    };
    CombatReplaySimulator::with_catalog(
        catalog,
        SimConfig {
            record_events: false,
            ..config
        },
    )
    .simulate(initial)
    .map(|run| run.outcome)
    .map_err(|error| format!("seed {seed}: {error}"))
}
