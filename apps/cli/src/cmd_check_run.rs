//! `check-run`: validates a recorded run and optionally checks linked fight files.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use oakentower_records::{
    FightLinkStatus, Observed, RunCoverage, RunRecord, analyze_run_completeness, read_from_path,
    validate_run, verify_fight_links,
};

#[derive(Debug, Args)]
pub struct CheckRunArgs {
    /// Recorded run, as .otrr
    pub run_path: PathBuf,
    /// Directory with the recorded fights of the run
    #[arg(long)]
    pub fights_dir: Option<PathBuf>,
    /// Print how complete the run is
    #[arg(long)]
    pub report: bool,
}

pub fn run_check_run(args: &CheckRunArgs) -> ExitCode {
    let fights_dir = args.fights_dir.as_deref();
    if let Some(dir) = fights_dir
        && !dir.is_dir()
    {
        eprintln!("error: {}: not a directory", dir.display());
        return ExitCode::FAILURE;
    }
    check_run(&args.run_path, fights_dir, args.report)
}

/// Validates a run record and prints how much it covers.
fn check_run(path: &Path, fights_dir: Option<&Path>, report: bool) -> ExitCode {
    let run: RunRecord = match read_from_path(path) {
        Ok(run) => run,
        Err(err) => {
            eprintln!("error: {}: decode failed: {err}", path.display());
            if let Some(hint) = err.recovery_hint() {
                eprintln!("hint: {hint}");
            }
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
