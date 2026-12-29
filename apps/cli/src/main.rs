use std::path::{Path, PathBuf};
use std::process::ExitCode;

use oakentower_api::static_rules::static_rules;
use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{
    CombatReplaySimulator, Estimate, GameQuirk, QuirkSet, SimConfig, observation_to_fight_record,
    particle_carry, simulate_seeds, verify_otfr_file, verify_otfr_file_with_catalog,
};
use oakentower_records::{
    FightLinkStatus, FightObservation, FightRecord, Observed, OutcomeWinner, ReplaySimulator,
    ReplaySummary, RunCoverage, RunRecord, analyze_run_completeness, diff_outcome, read_from_path,
    validate_fight, validate_run, verify_fight_links, verify_replay,
};

const REPLAY_USAGE: &str = "oaken-rs replay <fight.otfr|fight.json> [--data-dir <dir>] [--tol <f64>] [--strict] [--outcome-only] [--seeds <n>] [--start-seed <seed>] [--without-quirk <slug>]...";

const CHECK_RUN_USAGE: &str = "oaken-rs check-run <run.otrr> [--fights-dir <dir>] [--report]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("combat") if args.len() == 2 && args[1].parse::<u64>().is_ok() => {
            let r = benchmark(args[1].parse().unwrap());
            println!("hits={} damage={} dps={:.2}", r.hits, r.damage, r.dps);
            ExitCode::SUCCESS
        }
        Some("shop") if args.len() == 2 && args[1].parse::<i32>().is_ok() => {
            let [c, r, e, l] = oakentower_shop::shop_odds(args[1].parse().unwrap());
            println!("common={c}% rare={r}% epic={e}% legendary={l}%");
            ExitCode::SUCCESS
        }
        Some("replay") => run_replay(&args[1..]),
        Some("check-run") => run_check_run(&args[1..]),
        Some("bundle") if args.len() == 2 => write_bundle(Path::new(&args[1])),
        Some("rules") if args.len() == 2 => write_rules(Path::new(&args[1])),
        Some("--list-quirks") => {
            list_quirks();
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "Usage:\n  oaken-rs combat <seed>\n  oaken-rs shop <level>\n  {REPLAY_USAGE}\n  {CHECK_RUN_USAGE}\n  oaken-rs bundle <out.json>\n  oaken-rs rules <out.json>\n  oaken-rs --list-quirks"
            );
            ExitCode::from(2)
        }
    }
}

fn run_replay(args: &[String]) -> ExitCode {
    let mut fixture_path: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut float_tol: f64 = 1e-6;
    let mut outcome_only = false;
    let mut strict = false;
    let mut seeds: u32 = 1;
    let mut start_seed: Option<u32> = None;
    let mut quirks = QuirkSet::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--data-dir" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("error: missing value for --data-dir");
                    return ExitCode::from(2);
                };
                data_dir = Some(PathBuf::from(val));
            }
            "--tol" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("error: missing value for --tol");
                    return ExitCode::from(2);
                };
                match val.parse::<f64>() {
                    Ok(v) if v >= 0.0 && v.is_finite() => float_tol = v,
                    _ => {
                        eprintln!("error: invalid --tol '{val}'");
                        return ExitCode::from(2);
                    }
                }
            }
            "--list-quirks" => {
                list_quirks();
                return ExitCode::SUCCESS;
            }
            "--without-quirk" => {
                i += 1;
                let Some(slug) = args.get(i) else {
                    eprintln!("error: missing value for --without-quirk");
                    return ExitCode::from(2);
                };
                let Some(quirk) = GameQuirk::from_slug(slug) else {
                    eprintln!("error: unknown quirk '{slug}', see --list-quirks");
                    return ExitCode::from(2);
                };
                quirks = quirks.without(quirk);
            }
            "--strict" => {
                strict = true;
            }
            "--outcome-only" => {
                outcome_only = true;
            }
            flag @ ("--seeds" | "--start-seed") => {
                i += 1;
                let Some(value) = args.get(i).and_then(|v| v.parse::<u32>().ok()) else {
                    eprintln!("error: {flag} needs a whole number");
                    return ExitCode::from(2);
                };
                if flag == "--start-seed" {
                    start_seed = Some(value);
                } else if value == 0 {
                    eprintln!("error: --seeds must be at least 1");
                    return ExitCode::from(2);
                } else {
                    seeds = value;
                }
            }
            flag if flag.starts_with('-') => {
                eprintln!("error: unknown flag '{flag}'");
                return ExitCode::from(2);
            }
            path => {
                if fixture_path.is_some() {
                    eprintln!("error: unexpected extra argument '{path}'");
                    return ExitCode::from(2);
                }
                fixture_path = Some(PathBuf::from(path));
            }
        }
        i += 1;
    }

    let Some(path) = fixture_path else {
        eprintln!("Usage: {REPLAY_USAGE}");
        return ExitCode::from(2);
    };

    let is_json = path.extension().is_some_and(|ext| ext == "json");
    if strict && (is_json || seeds > 1 || start_seed.is_some()) {
        eprintln!(
            "error: --strict needs an .otfr record and cannot be combined with several seeds or --start-seed"
        );
        return ExitCode::from(2);
    }

    let resolved_data_dir = match data_dir {
        Some(dir) => Some(dir),
        None => match resolve_data_dir() {
            Ok(dir) => dir,
            Err(err) => {
                eprintln!("error: {err}");
                return ExitCode::FAILURE;
            }
        },
    };
    let catalog = match resolved_data_dir {
        Some(dir) => match Catalog::load(&dir).and_then(|c| TypedItemCatalog::from_catalog(&c)) {
            Ok(items) => Some(items),
            Err(err) => {
                eprintln!(
                    "error: failed to load catalog from '{}': {err}",
                    dir.display()
                );
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };

    let config = SimConfig {
        quirks,
        exact_visuals: strict,
        ..SimConfig::default()
    };
    // JSON fixtures hold no events to compare.
    if outcome_only || strict || is_json || seeds > 1 || start_seed.is_some() {
        let mut fixture = match load_fight(&path, is_json, catalog.as_ref()) {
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
            return report_seeds(&fixture, catalog.as_ref(), config, start_seed, seeds);
        }
        if strict && let Err(err) = prepare_strict(&mut fixture) {
            eprintln!("error: {}: {err}", path.display());
            return ExitCode::FAILURE;
        }
        let mut sim = CombatReplaySimulator {
            catalog: catalog.as_ref(),
            config,
        };
        if strict && !outcome_only {
            let result = verify_replay(&fixture, &mut sim, float_tol);
            let result = result.map_err(|err| format!("{}: {err}", path.display()));
            return report_replay(&path, result);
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

    let result = match catalog.as_ref() {
        Some(cat) => verify_otfr_file_with_catalog(&path, cat, config, float_tol),
        None => verify_otfr_file(&path, config, float_tol),
    };
    report_replay(&path, result)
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

/// Writes the whole catalog as one JSON file for programs without a filesystem.
fn write_bundle(path: &Path) -> ExitCode {
    write_json(path, |catalog| Ok(catalog.to_bundle()))
}

/// Writes the fixed numbers and rules as one JSON file, for a website that shows them.
fn write_rules(path: &Path) -> ExitCode {
    write_json(path, |catalog| {
        let rules = static_rules(catalog).map_err(|err| err.to_string())?;
        let text = serde_json::to_string(&rules).map_err(|err| err.to_string())?;
        Ok(text + "\n")
    })
}

fn write_json(path: &Path, text: impl FnOnce(&Catalog) -> Result<String, String>) -> ExitCode {
    let catalog = Catalog::load_default().map_err(|err| err.to_string());
    let text = match catalog.and_then(|catalog| text(&catalog)) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(err) = std::fs::write(path, &text) {
        eprintln!("error: {}: {err}", path.display());
        return ExitCode::FAILURE;
    }
    println!("OK {} ({} bytes)", path.display(), text.len());
    ExitCode::SUCCESS
}

fn run_check_run(args: &[String]) -> ExitCode {
    let mut run_path: Option<&Path> = None;
    let mut fights_dir: Option<&Path> = None;
    let mut report = false;

    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--fights-dir" => {
                let Some(dir) = args.next() else {
                    eprintln!("error: missing value for --fights-dir");
                    return ExitCode::from(2);
                };
                fights_dir = Some(Path::new(dir));
            }
            "--report" => report = true,
            flag if flag.starts_with('-') => {
                eprintln!("error: unknown flag '{flag}'");
                return ExitCode::from(2);
            }
            path if run_path.is_some() => {
                eprintln!("error: unexpected extra argument '{path}'");
                return ExitCode::from(2);
            }
            path => run_path = Some(Path::new(path)),
        }
    }
    let Some(run_path) = run_path else {
        eprintln!("Usage: {CHECK_RUN_USAGE}");
        return ExitCode::from(2);
    };
    if let Some(dir) = fights_dir
        && !dir.is_dir()
    {
        eprintln!("error: {}: not a directory", dir.display());
        return ExitCode::FAILURE;
    }
    check_run(run_path, fights_dir, report)
}

/// Validates a run record and prints how much it covers.
fn check_run(path: &Path, fights_dir: Option<&Path>, report: bool) -> ExitCode {
    let run: RunRecord = match read_from_path(path) {
        Ok(run) => run,
        Err(err) => {
            eprintln!("error: {}: decode failed: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };
    if let Err(issues) = validate_run(&run) {
        for issue in issues {
            eprintln!("INVALID {}: {issue}", path.display());
        }
        return ExitCode::FAILURE;
    }
    let result = match run.outcome.result {
        Observed::Observed(result) => result.variant_name(),
        Observed::Unavailable => "Unavailable",
    };
    println!(
        "OK {} (game_version={}, days={}, steps={}, fights={}, result={result})",
        path.display(),
        run.header.game_version,
        run.days.len(),
        run.days.iter().map(|day| day.steps.len()).sum::<usize>(),
        run.fights().count(),
    );
    if report {
        print_run_report(&run);
    }
    match fights_dir {
        Some(dir) if !check_fight_links(&run, dir) => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

/// Prints how complete a run is and which transitions look wrong.
fn print_run_report(run: &RunRecord) {
    let report = analyze_run_completeness(run);
    let cohort = run.start.cohort.clone();
    println!(
        "REPORT complete={} cohort={} gaps={} transitions={}",
        report.is_complete,
        cohort.unwrap_or("Unavailable".to_owned()),
        report.coverage.gaps,
        report.transitions.len(),
    );
    println!(
        "  days={} final_day={} missing_days={:?} attached_mid_run={} has_outcome={} incomplete_reason={}",
        report.total_days,
        report
            .expected_final_day
            .map_or_else(|| "Unavailable".to_owned(), |day| day.to_string()),
        report.missing_days,
        report.attached_mid_run,
        report.has_outcome,
        report.incomplete_reason.as_deref().unwrap_or("Unavailable"),
    );
    print_coverage("total", &report.coverage);
    for day in &report.days {
        print_coverage(&format!("day {}", day.day), &day.coverage);
    }
    for (reason, count) in &report.coverage.gap_reasons {
        println!("  GAP {reason}: {count}");
    }
    for note in &report.transitions {
        println!("  TRANSITION {note}");
    }
}

fn print_coverage(name: &str, coverage: &RunCoverage) {
    let RunCoverage {
        steps,
        steps_with_timestamp,
        steps_with_decision,
        steps_with_progress,
        complete_shops,
        partial_shops,
        unobserved_shops,
        states,
        states_with_board,
        states_with_inventory,
        states_with_progress,
        gaps,
        gap_reasons: _,
        fights,
    } = coverage;
    println!(
        "  {name}: steps={steps} (timestamp={steps_with_timestamp}, decision={steps_with_decision}, progress={steps_with_progress}) shops(complete={complete_shops}, partial={partial_shops}, unobserved={unobserved_shops}) states={states} (board={states_with_board}, inventory={states_with_inventory}, progress={states_with_progress}) gaps={gaps} fights={fights}"
    );
}

/// Compares the linked fights with their files. Returns whether none is missing or different.
fn check_fight_links(run: &RunRecord, dir: &Path) -> bool {
    let report = verify_fight_links(run, dir);
    println!(
        "FIGHTS matched={} missing={} mismatched={} unavailable={}",
        report.matched(),
        report.missing(),
        report.mismatched(),
        report.unavailable(),
    );
    for link in &report.links {
        let id = &link.fight_id;
        match &link.status {
            FightLinkStatus::Matched => {}
            FightLinkStatus::Missing => eprintln!("MISSING {id}"),
            FightLinkStatus::Mismatched(issues) => {
                for issue in issues {
                    eprintln!("MISMATCH {id}: {issue}");
                }
            }
            FightLinkStatus::Unavailable(reason) => eprintln!("UNAVAILABLE {id}: {reason}"),
        }
    }
    report.is_ok()
}

/// Prints every game quirk the simulator reproduces.
fn list_quirks() {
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
    catalog: Option<&TypedItemCatalog>,
) -> Result<FightRecord, String> {
    let record = if is_json {
        let observation = FightObservation::from_path(path)?;
        let mut fight = observation_to_fight_record(&observation, catalog)?;
        let room_speed = f64::from(fight.initial.room_speed);
        let final_tick = observation
            .duration_sec
            .map(|s| (s * room_speed).round() as u32);
        fight.outcome.final_tick = Observed::from_option(final_tick);
        fight
    } else {
        read_from_path(path).map_err(|err| format!("decode failed: {err}"))?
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
    catalog: Option<&TypedItemCatalog>,
    config: SimConfig,
    start_seed: u32,
    seeds: u32,
) -> ExitCode {
    let summary = match simulate_seeds(&fight.initial, catalog, config, start_seed, seeds) {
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

/// A ten-second synthetic scenario for replay checks.
fn benchmark(seed: u64) -> oakentower_combat::Report {
    let attack = oakentower_combat::Attack {
        damage: 10,
        cooldown_ms: 500.try_into().unwrap(),
        crit_percent: 25,
    };
    oakentower_combat::simulate(
        attack,
        10_000.try_into().unwrap(),
        &mut oakentower_rng::Seeded(seed),
    )
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeatable_benchmark() {
        assert_eq!(benchmark(42), benchmark(42));
        assert_eq!(benchmark(42).damage, 270);
        assert_eq!(benchmark(0).damage, 250);
    }
}
