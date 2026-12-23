use std::path::PathBuf;
use std::process::ExitCode;

use oakentower_catalog::{Catalog, TypedItemCatalog, resolve_data_dir};
use oakentower_combat::{
    CombatReplaySimulator, SimConfig, verify_otfr_file, verify_otfr_file_with_catalog,
};
use oakentower_otfr::{ReplaySimulator, diff_outcome, read_fixture_from_path, validate_fixture};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("combat") if args.len() == 2 && args[1].parse::<u64>().is_ok() => {
            let r = oakentower_rs::benchmark(args[1].parse().unwrap());
            println!("hits={} damage={} dps={:.2}", r.hits, r.damage, r.dps);
            ExitCode::SUCCESS
        }
        Some("shop") if args.len() == 2 && args[1].parse::<i32>().is_ok() => {
            let [c, r, e, l] = oakentower_rs::shop_odds(args[1].parse().unwrap());
            println!("common={c}% rare={r}% epic={e}% legendary={l}%");
            ExitCode::SUCCESS
        }
        Some("replay") => run_replay(&args[1..]),
        _ => {
            eprintln!(
                "Usage:\n  oaken-rs combat <seed>\n  oaken-rs shop <level>\n  oaken-rs replay <file.otfr> [--data-dir <dir>] [--tol <f64>]"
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
            "--outcome-only" => {
                outcome_only = true;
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
        eprintln!(
            "Usage: oaken-rs replay <file.otfr> [--data-dir <dir>] [--tol <f64>] [--outcome-only]"
        );
        return ExitCode::from(2);
    };

    let catalog = match data_dir.or_else(resolve_data_dir) {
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

    let config = SimConfig::default();
    if outcome_only {
        let fixture = match read_fixture_from_path(&path) {
            Ok(f) => f,
            Err(err) => {
                eprintln!("error: decode failed for '{}': {err}", path.display());
                return ExitCode::FAILURE;
            }
        };
        if let Err(issues) = validate_fixture(&fixture) {
            let joined = issues
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            eprintln!(
                "error: validation failed for '{}': {joined}",
                path.display()
            );
            return ExitCode::FAILURE;
        }
        let mut sim = CombatReplaySimulator {
            catalog: catalog.as_ref(),
            config,
        };
        let output = sim.simulate(&fixture.initial);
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

    match result {
        Ok(summary) => {
            println!(
                "OK {} (events_compared={}, final_tick={:?}, winner={:?})",
                path.display(),
                summary.events_compared,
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
