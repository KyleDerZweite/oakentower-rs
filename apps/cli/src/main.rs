mod catalog;
mod cmd_api;
mod cmd_build_code;
mod cmd_check_run;
mod cmd_export;
mod cmd_fight;
mod cmd_optimize;
mod cmd_replay;
mod io;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, CommandFactory, Parser, Subcommand};

/// Simulator for the game OakenTower.
#[derive(Debug, Parser)]
#[command(
    name = "oaken-rs",
    version,
    arg_required_else_help = true,
    subcommand_required = false
)]
struct Cli {
    /// Directory with GAME_VERSION and data/ to use as the catalog
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// List the game quirks and exit
    #[arg(long)]
    list_quirks: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Find the best order of the items on a tower
    Optimize(cmd_optimize::OptimizeArgs),
    /// Decode or encode game build codes
    BuildCode(cmd_build_code::BuildCodeArgs),
    /// Simulate a fight between two builds or against the Oak
    Fight(Box<cmd_fight::FightArgs>),
    /// Call any JSON endpoint of oakentower-api
    Api(cmd_api::ApiArgs),
    /// Run a ten-second synthetic fight
    Combat(CombatArgs),
    /// Print the shop odds of a level
    Shop(ShopArgs),
    /// Simulate a recorded fight and compare the results
    Replay(cmd_replay::ReplayArgs),
    /// Validate a recorded run
    CheckRun(cmd_check_run::CheckRunArgs),
    /// Write the whole catalog as one JSON file
    Bundle(cmd_export::BundleArgs),
    /// Write the fixed numbers and rules as one JSON file
    Rules(cmd_export::RulesArgs),
}

#[derive(Debug, Args)]
struct CombatArgs {
    /// Seed of the random numbers
    seed: u64,
}

#[derive(Debug, Args)]
struct ShopArgs {
    /// Level of the player
    #[arg(allow_hyphen_values = true)]
    level: i32,
}

fn print_subcommand_help(path: &[&str]) {
    let mut cmd = Cli::command();
    cmd.build();
    let mut target = &mut cmd;
    for name in path {
        target = target
            .find_subcommand_mut(name)
            .expect("subcommand name must exist in Cli");
    }
    let _ = target.print_help();
    println!();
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

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.list_quirks {
        cmd_replay::list_quirks();
        return ExitCode::SUCCESS;
    }
    let data_dir = cli.data_dir.as_deref();
    match &cli.command {
        Some(Command::Optimize(args)) => {
            cmd_optimize::run_optimize(args, data_dir, || print_subcommand_help(&["optimize"]))
        }
        Some(Command::BuildCode(args)) => cmd_build_code::run_build_code(args, data_dir, || {
            print_subcommand_help(&["build-code", "encode"])
        }),
        Some(Command::Fight(args)) => {
            cmd_fight::run_fight(args, data_dir, || print_subcommand_help(&["fight"]))
        }
        Some(Command::Api(args)) => {
            cmd_api::run_api(args, data_dir, || print_subcommand_help(&["api"]))
        }
        Some(Command::Combat(args)) => {
            let r = benchmark(args.seed);
            println!("hits={} damage={} dps={:.2}", r.hits, r.damage, r.dps);
            ExitCode::SUCCESS
        }
        Some(Command::Shop(args)) => {
            let [c, r, e, l] = oakentower_shop::shop_odds(args.level);
            println!("common={c}% rare={r}% epic={e}% legendary={l}%");
            ExitCode::SUCCESS
        }
        Some(Command::Replay(args)) => cmd_replay::run_replay(args, data_dir),
        Some(Command::CheckRun(args)) => cmd_check_run::run_check_run(args),
        Some(Command::Bundle(args)) => cmd_export::run_bundle(args, data_dir),
        Some(Command::Rules(args)) => cmd_export::run_rules(args, data_dir),
        None => {
            eprintln!("error: missing command, see --help");
            ExitCode::from(2)
        }
    }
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
