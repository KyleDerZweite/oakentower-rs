//! Compare recorded fights with seeded replays, keeping only aggregate counts.

use crate::effects::TransformPools;
use crate::{CombatEngine, SimConfig, observation_to_fight_record};
use oakentower_catalog::TypedItemCatalog;
use oakentower_records::{
    FightObservation, FightRecord, FinalState, InitialState, Observed, PrngSnapshot, diff_outcome,
};
use std::num::NonZeroU32;
use std::sync::Arc;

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
        let (mut fight, oak) = prepare(observation, catalog)?;
        let expected = fight.outcome;
        let pools = recorded_pools(&fight.initial, catalog)?;
        let mut sample = WinnerMiss::default();
        let baseline = self.runs.get();
        let threshold = baseline.div_ceil(2);
        let mut exact = true;
        for seed in 0..baseline.max(check_runs) {
            if seed == baseline && (oak || sample.baseline_matches >= threshold) {
                break;
            }
            let result =
                seeded_result(&mut fight.initial, catalog, config, seed, pools.as_ref())?.outcome;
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

/// Sample size for diagnosing missed winners.
pub const STOCHASTIC_SEEDS: u32 = 100;

/// Replace the initial RNG snapshot and replay one seed without collecting events.
pub fn seeded_outcome(
    initial: &mut InitialState,
    catalog: &TypedItemCatalog,
    config: SimConfig,
    seed: u32,
) -> Result<FinalState, String> {
    let pools = recorded_pools(initial, catalog)?;
    seeded_result(initial, catalog, config, seed, pools.as_ref()).map(|result| result.outcome)
}

fn recorded_pools(
    initial: &InitialState,
    catalog: &TypedItemCatalog,
) -> Result<Option<Arc<TransformPools>>, String> {
    TransformPools::of_recorded(initial, Some(catalog)).map_err(|error| error.to_string())
}

fn seeded_result(
    initial: &mut InitialState,
    catalog: &TypedItemCatalog,
    config: SimConfig,
    seed: u32,
    pools: Option<&Arc<TransformPools>>,
) -> Result<crate::CombatResult, String> {
    initial.prng = PrngSnapshot {
        saved_seed: Observed::Observed(seed),
        ..PrngSnapshot::default()
    };
    CombatEngine::with_recorded_pools(
        initial,
        Some(catalog),
        SimConfig {
            record_events: false,
            ..config
        },
        pools,
    )
    .map(CombatEngine::run)
    .map_err(|error| format!("seed {seed}: {error}"))
}

fn prepare(
    observation: &FightObservation,
    catalog: &TypedItemCatalog,
) -> Result<(FightRecord, bool), String> {
    let mut fight = observation_to_fight_record(observation, Some(catalog))?;
    let expected = &mut fight.outcome;
    if let Some(duration) = observation.duration_sec {
        expected.final_tick =
            Observed::Observed((duration * f64::from(fight.initial.room_speed)).round() as u32);
    }
    let oak = observation.meta.encounter.as_deref() == Some("the_oak");
    if !oak && matches!(expected.winner, Observed::Unavailable) {
        return Err("duel has no recorded winner".into());
    }
    Ok((fight, oak))
}

/// Best agreement with one recording. All compared fields come from the same seed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reproduction {
    Exact {
        seed: u32,
    },
    DifferentOutcome {
        seed: u32,
        hp_error: f64,
        relative_error: f64,
    },
    WrongWinner,
}

pub const REPLAY_LIMIT: u32 = 10_000;

/// Counts in descending order of agreement. A wrong winner earns no points.
#[derive(Default, Debug)]
pub struct Bands {
    pub exact: usize,
    pub under_five: usize,
    pub under_fifty: usize,
    pub at_least_fifty: usize,
    pub wrong_winner: usize,
}

impl Bands {
    /// Points per recording, published with the counts for consumers.
    pub const WEIGHTS: Self = Self {
        exact: 100,
        under_five: 75,
        under_fifty: 50,
        at_least_fifty: 25,
        wrong_winner: 0,
    };

    pub fn add(&mut self, result: Reproduction) {
        match result {
            Reproduction::Exact { .. } => self.exact += 1,
            Reproduction::WrongWinner => self.wrong_winner += 1,
            Reproduction::DifferentOutcome { relative_error, .. } if relative_error < 0.05 => {
                self.under_five += 1
            }
            Reproduction::DifferentOutcome { relative_error, .. } if relative_error < 0.50 => {
                self.under_fifty += 1
            }
            Reproduction::DifferentOutcome { .. } => self.at_least_fifty += 1,
        }
    }

    pub fn count(&self) -> usize {
        self.exact + self.under_five + self.under_fifty + self.at_least_fifty + self.wrong_winner
    }

    pub fn points(&self) -> usize {
        let w = Self::WEIGHTS;
        w.exact * self.exact
            + w.under_five * self.under_five
            + w.under_fifty * self.under_fifty
            + w.at_least_fifty * self.at_least_fifty
            + w.wrong_winner * self.wrong_winner
    }
}

pub struct Evaluation {
    pub outcome: Reproduction,
    pub first_decision: Option<crate::state::random::Decision>,
}

/// A first replay without any seed-dependent decision needs no further samples.
pub fn reproduce(
    observation: &FightObservation,
    catalog: &TypedItemCatalog,
    config: SimConfig,
) -> Result<Evaluation, String> {
    let (mut fight, oak) = prepare(observation, catalog)?;
    let pools = recorded_pools(&fight.initial, catalog)?;
    let first = seeded_result(&mut fight.initial, catalog, config, 0, pools.as_ref())?;
    let limit = if first.first_decision.is_none() {
        1
    } else {
        REPLAY_LIMIT
    };
    let rest = (1..limit).map(|seed| {
        seeded_result(&mut fight.initial, catalog, config, seed, pools.as_ref())
            .map(|result| result.outcome)
    });
    let outcome = best_outcome(
        &fight.outcome,
        oak,
        std::iter::once(Ok(first.outcome)).chain(rest),
    )?;
    Ok(Evaluation {
        outcome,
        first_decision: first.first_decision,
    })
}

fn best_outcome(
    expected: &FinalState,
    oak: bool,
    results: impl Iterator<Item = Result<FinalState, String>>,
) -> Result<Reproduction, String> {
    let mut best = None;
    for (seed, result) in (0u32..).zip(results) {
        let result = result?;
        if !oak && result.winner != expected.winner {
            continue;
        }
        let player = expected
            .player_hp
            .into_option()
            .ok_or("missing recorded player HP")?;
        let opponent = expected
            .opponent_hp
            .into_option()
            .ok_or("missing recorded opponent HP")?;
        let player_error =
            (player - result.player_hp.into_option().ok_or("missing player HP")?).abs();
        let opponent_error = (opponent
            - result
                .opponent_hp
                .into_option()
                .ok_or("missing opponent HP")?)
        .abs();
        let exact = if oak {
            player_error <= 1e-6 && opponent_error <= 1e-6
        } else {
            diff_outcome(expected, &result, 1e-6).is_none()
        };
        if exact {
            return Ok(Reproduction::Exact { seed });
        }
        let hp_error = player_error + opponent_error;
        let score =
            relative_error(player_error, player).max(relative_error(opponent_error, opponent));
        if best.is_none_or(|(previous, previous_hp, _)| (score, hp_error) < (previous, previous_hp))
        {
            best = Some((score, hp_error, seed));
        }
    }
    Ok(match best {
        Some((relative_error, hp_error, seed)) => Reproduction::DifferentOutcome {
            seed,
            hp_error,
            relative_error,
        },
        None => Reproduction::WrongWinner,
    })
}

fn relative_error(error: f64, recorded: f64) -> f64 {
    if error <= 1e-6 {
        0.0
    } else if recorded == 0.0 {
        f64::INFINITY
    } else {
        error / recorded.abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_records::OutcomeWinner;

    fn duel(hp: f64, enemy: f64) -> FinalState {
        FinalState {
            winner: Observed::Observed(OutcomeWinner::Player),
            player_hp: Observed::Observed(hp),
            opponent_hp: Observed::Observed(enemy),
            ..FinalState::default()
        }
    }

    fn wrong() -> FinalState {
        FinalState {
            winner: Observed::Observed(OutcomeWinner::Opponent),
            ..duel(0., 1.)
        }
    }

    #[test]
    fn one_full_match_beats_every_other_seed() {
        let expected = duel(10., -4.);
        let results = (0..99).map(|_| Ok(wrong())).chain([Ok(duel(10., -4.))]);
        assert_eq!(
            best_outcome(&expected, false, results),
            Ok(Reproduction::Exact { seed: 99 })
        );
        assert_eq!(
            best_outcome(&expected, false, [Ok(wrong())].into_iter()),
            Ok(Reproduction::WrongWinner)
        );
    }

    #[test]
    fn best_hp_uses_one_seed_with_the_right_winner() {
        let results = [wrong(), duel(1., -8.), duel(4., -1.), duel(1., -4.)];
        assert_eq!(
            best_outcome(&duel(1., -1.), false, results.into_iter().map(Ok)),
            Ok(Reproduction::DifferentOutcome {
                seed: 2,
                hp_error: 3.,
                relative_error: 3.
            })
        );
    }

    #[test]
    fn equal_hp_does_not_hide_a_timing_difference() {
        let expected = FinalState {
            final_tick: Observed::Observed(12),
            ..duel(5., -2.)
        };
        let actual = FinalState {
            final_tick: Observed::Observed(13),
            ..duel(5., -2.)
        };
        assert_eq!(
            best_outcome(&expected, false, [Ok(actual)].into_iter()),
            Ok(Reproduction::DifferentOutcome {
                seed: 0,
                hp_error: 0.,
                relative_error: 0.
            })
        );
    }

    #[test]
    fn oak_uses_the_smaller_worst_relative_error_on_one_seed() {
        let recorded = duel(-100., -1000.);
        let score = |results: Vec<FinalState>| {
            best_outcome(&recorded, true, results.into_iter().map(Ok)).unwrap()
        };
        assert_eq!(
            score(vec![duel(-126., -1000.), duel(-100., -750.)]),
            Reproduction::DifferentOutcome {
                seed: 1,
                hp_error: 250.,
                relative_error: 0.25
            }
        );
        assert_eq!(
            score(vec![duel(-130., -1000.), duel(-100., -1260.)]),
            Reproduction::DifferentOutcome {
                seed: 1,
                hp_error: 260.,
                relative_error: 0.26
            }
        );
        assert_eq!(
            score(vec![duel(-100., -1000.)]),
            Reproduction::Exact { seed: 0 }
        );
        assert_eq!(relative_error(0., 0.), 0.);
        assert!(relative_error(1., 0.).is_infinite());
    }

    #[test]
    fn score_boundaries_are_exclusive() {
        let mut bands = Bands::default();
        for relative_error in [0., 0.05, 0.5] {
            bands.add(Reproduction::DifferentOutcome {
                seed: 0,
                hp_error: 0.,
                relative_error,
            });
        }
        bands.add(Reproduction::WrongWinner);
        bands.add(Reproduction::Exact { seed: 9999 });
        assert_eq!((bands.count(), bands.points()), (5, 250));
    }
}
