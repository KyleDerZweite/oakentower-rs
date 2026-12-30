//! `replay`: simulates a recorded fight and compares the result, or lists game quirks.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{
    CombatReplaySimulator, Estimate, GameQuirk, QuirkSet, SimConfig, observation_to_fight_record,
    particle_carry, simulate_seeds, verify_otfr_file_with_catalog,
};
use oakentower_records::{
    FightObservation, FightRecord, Observed, OutcomeWinner, ReplaySimulator, ReplaySummary,
    diff_outcome, read_from_path, validate_fight, verify_replay,
};

use crate::catalog;

#[derive(Debug, Args)]
pub struct ReplayArgs {
    /// Recorded fight, as .otfr or .json
    #[arg(required_unless_present = "list_quirks")]
    pub fixture: Option<PathBuf>,
    /// Largest difference between two numbers that still counts as equal
    #[arg(long, default_value = "1e-6", value_parser = parse_tolerance)]
    pub tol: f64,
    /// Repeat the recorded random draws exactly
    #[arg(long)]
    pub strict: bool,
    /// Compare only the result of the fight
    #[arg(long)]
    pub outcome_only: bool,
    /// Number of seeds to average over
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    pub seeds: u32,
    /// First seed. The recorded seed if left out
    #[arg(long)]
    pub start_seed: Option<u32>,
    /// Turn off a game quirk. Can be repeated
    #[arg(long, value_name = "SLUG", value_parser = parse_quirk)]
    pub without_quirk: Vec<GameQuirk>,
    /// List the game quirks and exit
    #[arg(long)]
    pub list_quirks: bool,
}

fn parse_tolerance(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(value) if value >= 0.0 && value.is_finite() => Ok(value),
        _ => Err("expected a finite number that is at least 0".to_owned()),
    }
}

fn parse_quirk(slug: &str) -> Result<GameQuirk, String> {
    GameQuirk::from_slug(slug).ok_or_else(|| "unknown quirk, see --list-quirks".to_owned())
}

pub fn run_replay(args: &ReplayArgs, data_dir: Option<&Path>) -> ExitCode {
    if args.list_quirks {
        list_quirks();
        return ExitCode::SUCCESS;
    }
    let &ReplayArgs {
        tol: float_tol,
        strict,
        outcome_only,
        seeds,
        start_seed,
        ..
    } = args;
    let Some(path) = args.fixture.as_deref() else {
        eprintln!("error: missing fixture");
        return ExitCode::from(2);
    };
    let quirks = args
        .without_quirk
        .iter()
        .fold(QuirkSet::default(), |set, quirk| set.without(*quirk));

    let is_json = path.extension().is_some_and(|ext| ext == "json");
    if strict && (is_json || seeds > 1 || start_seed.is_some()) {
        eprintln!(
            "error: --strict needs an .otfr record and cannot be combined with several seeds or --start-seed"
        );
        return ExitCode::from(2);
    }

    let catalog = match catalog::load_item_catalog(data_dir) {
        Ok(catalog) => catalog,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let config = SimConfig {
        quirks,
        exact_visuals: strict,
        ..SimConfig::default()
    };
    // JSON fixtures hold no events to compare.
    if outcome_only || strict || is_json || seeds > 1 || start_seed.is_some() {
        let mut fixture = match load_fight(path, is_json, &catalog) {
            Ok(fixture) => fixture,
            Err(err) => {
                eprintln!("error: {}: {err}", path.display());
                return ExitCode::FAILURE;
            }
        };
        if seeds > 1 || start_seed.is_some() {
            let start_seed = start_seed
                .or(fixture.initial.prng.saved_seed.into_option())
                .unwrap_or(0);
            return report_seeds(&fixture, &catalog, config, start_seed, seeds);
        }
        if strict && let Err(err) = prepare_strict(&mut fixture) {
            eprintln!("error: {}: {err}", path.display());
            return ExitCode::FAILURE;
        }
        let mut sim = CombatReplaySimulator {
            catalog: Some(&catalog),
            config,
        };
        if strict && !outcome_only {
            let result = verify_replay(&fixture, &mut sim, float_tol);
            let result = result.map_err(|err| format!("{}: {err}", path.display()));
            return report_replay(path, result);
        }
        let output = match sim.simulate(&fixture.initial) {
            Ok(output) => output,
            Err(err) => {
                eprintln!("error: {}: simulation failed: {err}", path.display());
                return ExitCode::FAILURE;
            }
        };
        match diff_outcome(&fixture.outcome, &output.outcome, float_tol) {
            None => {
                println!(
                    "OK {} (outcome matched: winner={:?}, final_tick={:?}, p_hp={:?}, o_hp={:?})",
                    path.display(),
                    output.outcome.winner,
                    output.outcome.final_tick,
                    output.outcome.player_hp,
                    output.outcome.opponent_hp,
                );
                return ExitCode::SUCCESS;
            }
            Some(div) => {
                eprintln!(
                    "OUTCOME_DIFF {}: {} | exp(w={:?}, t={:?}, p={:?}/{:?}, o={:?}/{:?}) act(w={:?}, t={:?}, p={:?}/{:?}, o={:?}/{:?})",
                    path.display(),
                    div,
                    fixture.outcome.winner,
                    fixture.outcome.final_tick,
                    fixture.outcome.player_hp,
                    fixture.outcome.player_shield,
                    fixture.outcome.opponent_hp,
                    fixture.outcome.opponent_shield,
                    output.outcome.winner,
                    output.outcome.final_tick,
                    output.outcome.player_hp,
                    output.outcome.player_shield,
                    output.outcome.opponent_hp,
                    output.outcome.opponent_shield,
                );
                return ExitCode::FAILURE;
            }
        }
    }

    let result = verify_otfr_file_with_catalog(path, &catalog, config, float_tol);
    report_replay(path, result)
}

fn report_replay(path: &Path, result: Result<ReplaySummary, String>) -> ExitCode {
    match result {
        Ok(summary) => {
            println!(
                "OK {} (events_compared={}, ticks_compared={}, final_tick={:?}, winner={:?})",
                path.display(),
                summary.events_compared,
                summary.ticks_compared,
                summary.final_tick,
                summary.winner
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("DIVERGENCE {err}");
            ExitCode::FAILURE
        }
    }
}

/// Prints every game quirk the simulator reproduces.
pub fn list_quirks() {
    for quirk in GameQuirk::ALL {
        let info = quirk.info();
        println!("{} (confirmed in {})", info.slug, info.confirmed_in);
        println!("  current:  {}", info.current);
        println!("  intended: {}", info.intended);
    }
}

fn load_fight(
    path: &Path,
    is_json: bool,
    catalog: &TypedItemCatalog,
) -> Result<FightRecord, String> {
    let record = if is_json {
        let observation = FightObservation::from_path(path)?;
        let mut fight = observation_to_fight_record(&observation, Some(catalog))?;
        let room_speed = f64::from(fight.initial.room_speed);
        let final_tick = observation
            .duration_sec
            .map(|s| (s * room_speed).round() as u32);
        fight.outcome.final_tick = Observed::from_option(final_tick);
        fight
    } else {
        read_from_path(path).map_err(|err| {
            let mut message = format!("decode failed: {err}");
            if let Some(hint) = err.recovery_hint() {
                message.push_str(". hint: ");
                message.push_str(hint);
            }
            message
        })?
    };
    validate_fight(&record).map_err(|issues| {
        let issues: Vec<String> = issues.iter().map(ToString::to_string).collect();
        format!("validation failed: {}", issues.join("; "))
    })?;
    Ok(record)
}

/// Fills in a missing `particle_carry` and says so. Fails if `fight` has no random state to repeat.
fn prepare_strict(fight: &mut FightRecord) -> Result<(), String> {
    let prng = &fight.initial.prng;
    if prng.words.is_unavailable() || prng.cursor.is_unavailable() {
        return Err("--strict needs the recorded random state".to_owned());
    }
    if fight.initial.particle_carry.is_unavailable() {
        fight.initial.particle_carry = particle_carry(fight);
        if fight.initial.particle_carry.is_observed() {
            eprintln!("note: particle_carry is not recorded and was estimated from the ticks");
        } else {
            eprintln!(
                "note: particle_carry is not recorded and cannot be estimated, so the random draws \
                 will differ"
            );
        }
    }
    Ok(())
}

/// Prints the average result over several seeds next to the recorded one.
fn report_seeds(
    fight: &FightRecord,
    catalog: &TypedItemCatalog,
    config: SimConfig,
    start_seed: u32,
    seeds: u32,
) -> ExitCode {
    let summary = match simulate_seeds(&fight.initial, Some(catalog), config, start_seed, seeds) {
        Ok(summary) => summary,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let recorded = &fight.outcome;
    let hp = |value: Observed<f64>| value.into_option().map(|hp| hp.max(0.0));
    let win = |side| {
        let winner = recorded.winner.into_option()?;
        Some(if winner == side { 100.0 } else { 0.0 })
    };
    let percent = |rate: Estimate| Estimate {
        mean: rate.mean * 100.0,
        std_dev: rate.std_dev * 100.0,
        std_error: rate.std_error * 100.0,
    };
    let room_speed = f64::from(fight.initial.room_speed);
    let seconds = recorded
        .final_tick
        .into_option()
        .map(|t| f64::from(t) / room_speed);
    let rows = [
        (
            "player_win_%",
            percent(summary.player_win_rate),
            win(OutcomeWinner::Player),
        ),
        (
            "opponent_win_%",
            percent(summary.opponent_win_rate),
            win(OutcomeWinner::Opponent),
        ),
        ("player_hp", summary.player_hp, hp(recorded.player_hp)),
        ("opponent_hp", summary.opponent_hp, hp(recorded.opponent_hp)),
        ("player_dps", summary.player_dps, None),
        ("opponent_dps", summary.opponent_dps, None),
        ("seconds", summary.seconds, seconds),
    ];
    println!("fights={seeds} start_seed={start_seed}");
    println!(
        "{:<15}{:>12}{:>12}{:>12}{:>12}",
        "", "mean", "std_dev", "std_error", "recorded"
    );
    for (name, value, recorded) in rows {
        let recorded = recorded.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"));
        println!(
            "{name:<15}{:>12.2}{:>12.2}{:>12.2}{recorded:>12}",
            value.mean, value.std_dev, value.std_error
        );
    }
    ExitCode::SUCCESS
}
