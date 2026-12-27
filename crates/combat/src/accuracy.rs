//! Compare recorded fights with seeded replays, keeping only aggregate counts.

use crate::{CombatReplaySimulator, SimConfig, observation_to_fight_record};
use oakentower_catalog::TypedItemCatalog;
use oakentower_records::{FightObservation, Observed, PrngSnapshot, ReplaySimulator};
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
        let mut fight = observation_to_fight_record(observation, Some(catalog))?;
        let expected = fight.outcome;
        let oak = observation.meta.encounter.as_deref() == Some("the_oak");
        if !oak && matches!(expected.winner, Observed::Unavailable) {
            return Err("duel has no recorded winner".into());
        }
        let config = SimConfig {
            record_events: false,
            ..config
        };
        let mut matches = 0;
        let mut exact = true;
        for seed in 0..self.runs.get() {
            fight.initial.prng = PrngSnapshot {
                saved_seed: Observed::Observed(seed),
                ..PrngSnapshot::default()
            };
            let result = CombatReplaySimulator::with_catalog(catalog, config)
                .simulate(&fight.initial)
                .map_err(|error| format!("seed {seed}: {error}"))?
                .outcome;
            matches += u32::from(result.winner == expected.winner);
            exact &= result.player_hp == expected.player_hp
                && result.opponent_hp == expected.opponent_hp;
        }
        let group = if oak {
            &mut self.oak
        } else {
            self.right_winner += usize::from(matches >= self.runs.get().div_ceil(2));
            &mut self.duels
        };
        group.count += 1;
        group.exact += usize::from(exact);
        Ok(())
    }
}
