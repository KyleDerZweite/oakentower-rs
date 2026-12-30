//! Simulates fights between two builds or against the Oak.

use std::path::Path;
use std::process::ExitCode;

use clap::Args;
use oakentower_api::build_code::BuildCode;
use oakentower_api::fight::{
    Fight, FightBatchRequest, FightRequest, FightSetup, FightTally, FightTrace, ItemDamage,
    ItemGains, MAX_FIGHTS, Opponent, SideTally, SideTotals, Winner,
};
use oakentower_api::{BatchBlock, RandomInput, Tower};
use serde::Serialize;
use serde_json::Value;

use crate::catalog;
use crate::io::{self, OutputFormat};

#[derive(Debug, Args)]
pub struct FightArgs {
    /// Build of the player: a build code, tower JSON, a file or - for stdin
    pub player: Option<String>,
    /// Build of the opponent, in the same forms
    #[arg(value_name = "OPPONENT", conflicts_with_all = ["opponent", "oak"])]
    pub opponent_pos: Option<String>,
    /// Fight request, fight setup, decoded build or tower as JSON, a file or - for stdin
    #[arg(long, value_name = "DATA|FILE|-")]
    pub json: Option<String>,
    /// Build of the opponent, instead of the second argument
    #[arg(long, value_name = "CODE|JSON", conflicts_with = "oak")]
    pub opponent: Option<String>,
    /// Fight against the Oak
    #[arg(long)]
    pub oak: bool,
    /// Day of the run. If left out, the day of the JSON, the day estimated from the build of the
    /// player, or 1
    #[arg(long)]
    pub day: Option<u16>,
    /// Active packs, separated by commas
    #[arg(long, value_delimiter = ',')]
    pub packs: Vec<String>,
    /// Speed setting of the game, 1 or 2. If left out, the speed of the JSON or 1
    #[arg(long)]
    pub speed: Option<u8>,
    /// Frame rate setting of the game, 60, 90 or 120. If left out, the one of the JSON or 60
    #[arg(long)]
    pub fps: Option<u32>,
    /// Seed of the random numbers. If left out, the one of the JSON or 0
    #[arg(long)]
    pub seed: Option<u32>,
    /// Number of fights to simulate
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    pub seeds: u32,
    /// Turn off a game quirk. Can be repeated
    #[arg(long = "without-quirk", value_name = "SLUG")]
    pub without_quirks: Vec<String>,
    /// Output format
    #[arg(short = 'f', long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
}

/// Why no fight was simulated.
#[derive(Debug, PartialEq)]
enum FightError {
    /// The arguments do not fit together. Exit code 2, like the errors of clap.
    Usage(String),
    Failed(String),
}

impl From<String> for FightError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

fn usage(message: &str) -> FightError {
    FightError::Usage(message.to_owned())
}

pub fn run_fight(args: &FightArgs, data_dir: Option<&Path>, print_help: impl FnOnce()) -> ExitCode {
    if args.player.is_none() && args.json.is_none() {
        print_help();
        return ExitCode::SUCCESS;
    }
    match simulate(args, data_dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(FightError::Usage(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
        Err(FightError::Failed(message)) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn simulate(args: &FightArgs, data_dir: Option<&Path>) -> Result<(), FightError> {
    let catalog = catalog::load_catalog(data_dir)?;
    let build_code = BuildCode::new(&catalog).map_err(|err| err.to_string())?;
    let (setup, json_random) = build_setup(args, &build_code)?;
    let random = match args.seed {
        Some(seed) => RandomInput::Seed { seed, index: 0 },
        None => json_random.unwrap_or(RandomInput::Seed { seed: 0, index: 0 }),
    };
    let fight = Fight::new(&catalog).map_err(|err| err.to_string())?;

    if args.seeds == 1 {
        let request = FightRequest { setup, random };
        let trace = fight.run(&request).map_err(|err| err.to_string())?;
        match args.format {
            OutputFormat::Json => print_json(&trace)?,
            OutputFormat::Text => print_trace(&request.setup, &trace),
        }
    } else {
        let RandomInput::Seed { seed, .. } = random else {
            return Err(usage(
                "the JSON has one fixed random state, so --seeds also needs --seed",
            ));
        };
        let tally = run_blocks(&fight, &setup, seed, args.seeds, MAX_FIGHTS)?;
        match args.format {
            OutputFormat::Json => print_json(&tally)?,
            OutputFormat::Text => print_tally(&setup, &tally),
        }
    }
    Ok(())
}

/// What `--json` holds.
enum JsonInput {
    Setup {
        setup: Box<FightSetup>,
        random: Option<RandomInput>,
    },
    Tower {
        tower: Box<Tower>,
        estimated_day: Option<u16>,
    },
}

/// Tells the four forms apart by their fields, so that an error is about the form that was meant.
fn parse_json(build_code: &BuildCode, text: &str) -> Result<JsonInput, String> {
    let invalid = |err: serde_json::Error| format!("--json: {err}");
    let value: Value = serde_json::from_str(text).map_err(invalid)?;
    if !value.is_object() {
        return Err("--json: expected an object".to_owned());
    }
    let has = |field| value.get(field).is_some();
    if has("setup") {
        let FightRequest { setup, random } = serde_json::from_str(text).map_err(invalid)?;
        Ok(JsonInput::Setup {
            setup: Box::new(setup),
            random: Some(random),
        })
    } else if has("player") || has("opponent") {
        Ok(JsonInput::Setup {
            setup: serde_json::from_str(text).map_err(invalid)?,
            random: None,
        })
    } else {
        let (tower, estimated_day, _) =
            io::resolve_tower_input(build_code, text).map_err(|err| format!("--json: {err}"))?;
        Ok(JsonInput::Tower {
            tower: Box::new(tower),
            estimated_day,
        })
    }
}

/// Reads a build and prints the warnings of the decoder.
fn read_build(
    build_code: &BuildCode,
    side: &str,
    input: &str,
) -> Result<(Tower, Option<u16>), String> {
    let (tower, day, warnings) =
        io::resolve_tower_input(build_code, input).map_err(|err| format!("{side}: {err}"))?;
    for warning in warnings {
        eprintln!("warning: {side}: {}", warning.message);
    }
    Ok((tower, day))
}

fn build_setup(
    args: &FightArgs,
    build_code: &BuildCode,
) -> Result<(FightSetup, Option<RandomInput>), FightError> {
    let opponent_input = args.opponent.as_deref().or(args.opponent_pos.as_deref());
    let inputs = [args.json.as_deref(), args.player.as_deref(), opponent_input];
    if inputs.iter().filter(|input| **input == Some("-")).count() > 1 {
        return Err(usage("only one input can come from stdin"));
    }

    let json = match args.json.as_deref() {
        Some(spec) => Some(parse_json(build_code, &io::read_json_input(spec)?)?),
        None => None,
    };
    let (base, random, json_tower) = match json {
        Some(JsonInput::Setup { setup, random }) => (Some(*setup), random, None),
        Some(JsonInput::Tower {
            tower,
            estimated_day,
        }) => (None, None, Some((*tower, estimated_day))),
        None => (None, None, None),
    };
    if json_tower.is_some() && args.player.is_some() {
        return Err(usage(
            "--json already has the tower of the player, use --opponent for the other one",
        ));
    }
    if base.is_none() && opponent_input.is_none() && !args.oak {
        return Err(usage("specify an opponent build or --oak"));
    }

    let player = match args.player.as_deref() {
        Some(input) => Some(read_build(build_code, "player", input)?),
        None => json_tower,
    };
    let opponent = if args.oak {
        Some(Opponent::Oak {})
    } else if let Some(input) = opponent_input {
        let (tower, _) = read_build(build_code, "opponent", input)?;
        Some(Opponent::Tower {
            tower: Box::new(tower),
        })
    } else {
        None
    };

    let mut setup = match (base, player, opponent) {
        (Some(mut setup), player, opponent) => {
            if let Some((tower, _)) = player {
                setup.player = tower;
            }
            if let Some(opponent) = opponent {
                setup.opponent = opponent;
            }
            setup
        }
        (None, Some((player, estimated_day)), Some(opponent)) => {
            if args.day.or(estimated_day).is_none() {
                eprintln!("note: the day is unknown, using day 1. Set it with --day");
            }
            FightSetup {
                day: estimated_day.unwrap_or(1),
                player,
                opponent,
                speed: 1,
                fps: 60,
                packs: Vec::new(),
                duos: false,
                extra_copies: Vec::new(),
                disabled_quirks: Vec::new(),
            }
        }
        (None, _, _) => return Err(usage("specify the builds of both sides")),
    };
    if let Some(day) = args.day {
        setup.day = day;
    }
    if let Some(speed) = args.speed {
        setup.speed = speed;
    }
    if let Some(fps) = args.fps {
        setup.fps = fps;
    }
    if !args.packs.is_empty() {
        setup.packs.clone_from(&args.packs);
    }
    setup
        .disabled_quirks
        .extend(args.without_quirks.iter().cloned());
    Ok((setup, random))
}

/// Simulates fights 0 to `count - 1` of a seed in blocks of at most `block_size`.
fn run_blocks(
    fight: &Fight,
    setup: &FightSetup,
    seed: u32,
    count: u32,
    block_size: u32,
) -> Result<FightTally, String> {
    let run = |offset: u32| {
        let request = FightBatchRequest {
            setup: setup.clone(),
            block: BatchBlock {
                seed,
                offset,
                count: block_size.min(count - offset),
            },
        };
        fight.batch(&request).map_err(|err| err.to_string())
    };
    let mut tally = run(0)?;
    while tally.fights < count {
        let block = run(tally.fights)?;
        merge(&mut tally, block);
    }
    Ok(tally)
}

// The merge functions name every field, so that a new one cannot be forgotten.

fn merge(sum: &mut FightTally, block: FightTally) {
    let FightTally {
        fights,
        wins,
        losses,
        draws,
        ticks,
        player,
        opponent,
        samples,
    } = block;
    sum.fights += fights;
    sum.wins += wins;
    sum.losses += losses;
    sum.draws += draws;
    sum.ticks += ticks;
    merge_side(&mut sum.player, &player);
    merge_side(&mut sum.opponent, &opponent);
    sum.samples.extend(samples);
}

fn merge_side(sum: &mut SideTally, block: &SideTally) {
    let SideTally {
        hp_left,
        overkill,
        shield,
        totals:
            SideTotals {
                damage,
                max_hp_gain,
                shock_damage_gain,
                gold_gain,
                items,
            },
    } = block;
    sum.hp_left += hp_left;
    sum.overkill += overkill;
    sum.shield += shield;
    sum.totals.damage += damage;
    sum.totals.max_hp_gain += max_hp_gain;
    sum.totals.shock_damage_gain += shock_damage_gain;
    sum.totals.gold_gain += gold_gain;
    for (sum, item) in sum.totals.items.iter_mut().zip(items) {
        merge_damage(&mut sum.damage, item.damage);
        merge_gains(&mut sum.gains, item.gains);
    }
}

fn merge_damage(sum: &mut ItemDamage, block: ItemDamage) {
    let ItemDamage {
        direct,
        bleed,
        burn,
        poison,
        shock,
    } = block;
    sum.direct += direct;
    sum.bleed += bleed;
    sum.burn += burn;
    sum.poison += poison;
    sum.shock += shock;
}

fn merge_gains(sum: &mut ItemGains, block: ItemGains) {
    let ItemGains {
        cooldown,
        damage,
        crit,
        shield,
        heal,
        bleed,
        burn,
        poison,
        shock,
        multicast,
    } = block;
    sum.cooldown += cooldown;
    sum.damage += damage;
    sum.crit += crit;
    sum.shield += shield;
    sum.heal += heal;
    sum.bleed += bleed;
    sum.burn += burn;
    sum.poison += poison;
    sum.shock += shock;
    sum.multicast += multicast;
}

fn print_json(value: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string(value).map_err(|err| err.to_string())?;
    println!("{text}");
    Ok(())
}

fn print_trace(setup: &FightSetup, trace: &FightTrace) {
    let winner = match trace.winner {
        Winner::Player => "player",
        Winner::Opponent => "opponent",
        Winner::Draw => "draw",
    };
    let tie = if trace.tie_breaker {
        " (both towers fell at once)"
    } else {
        ""
    };
    println!("winner: {winner}{tie}");
    println!("day: {}", setup.day);
    println!(
        "duration: {:.2} s ({} ticks)",
        f64::from(trace.ticks) / f64::from(setup.fps),
        trace.ticks
    );
    let (player, opponent) = (&trace.player, &trace.opponent);
    println!();
    print_side_header("hp");
    print_side("player", [player.hp, player.shield, player.totals.damage]);
    if setup.opponent == (Opponent::Oak {}) {
        // From 0, because negating an untouched 0 would print "-0.00".
        println!("oak damage: {:.2}", 0.0 - opponent.hp);
    } else {
        print_side(
            "opponent",
            [opponent.hp, opponent.shield, opponent.totals.damage],
        );
    }
    print_items("player", &player.totals, 1.0);
    print_items("opponent", &opponent.totals, 1.0);
}

fn print_tally(setup: &FightSetup, tally: &FightTally) {
    let fights = f64::from(tally.fights);
    let percent = |count: u32| 100.0 * f64::from(count) / fights;
    println!("fights: {}", tally.fights);
    println!("day: {}", setup.day);
    println!("wins: {} ({:.2}%)", tally.wins, percent(tally.wins));
    println!("losses: {} ({:.2}%)", tally.losses, percent(tally.losses));
    println!("draws: {} ({:.2}%)", tally.draws, percent(tally.draws));
    let ticks = tally.ticks as f64 / fights;
    println!(
        "mean duration: {:.2} s ({ticks:.1} ticks)",
        ticks / f64::from(setup.fps)
    );
    let means =
        |side: &SideTally| [side.hp_left, side.shield, side.totals.damage].map(|sum| sum / fights);
    println!();
    println!("mean per fight");
    print_side_header("hp left");
    print_side("player", means(&tally.player));
    if setup.opponent == (Opponent::Oak {}) {
        println!("oak damage: {:.2}", tally.opponent.overkill / fights);
    } else {
        print_side("opponent", means(&tally.opponent));
    }
    print_items("player", &tally.player.totals, fights);
    print_items("opponent", &tally.opponent.totals, fights);
}

fn print_side_header(hp: &str) {
    println!("{:<10}{hp:>12}{:>12}{:>12}", "", "shield", "damage");
}

fn print_side(name: &str, [hp, shield, damage]: [f64; 3]) {
    println!("{name:<10}{hp:>12.2}{shield:>12.2}{damage:>12.2}");
}

/// Prints the damage of each item, divided by the number of fights.
fn print_items(side: &str, totals: &SideTotals, fights: f64) {
    if totals.items.is_empty() {
        return;
    }
    println!();
    println!(
        "{:<32}{:>10}{:>10}{:>10}{:>10}{:>10}{:>10}",
        format!("{side} items"),
        "damage",
        "direct",
        "bleed",
        "burn",
        "poison",
        "shock"
    );
    for item in &totals.items {
        let ItemDamage {
            direct,
            bleed,
            burn,
            poison,
            shock,
        } = item.damage;
        let kinds = [direct, bleed, burn, poison, shock];
        print!("{:<32}", format!("#{} {}", item.id, item.item));
        print!("{:>10.2}", kinds.iter().sum::<f64>() / fights);
        for damage in kinds {
            print!("{:>10.2}", damage / fights);
        }
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::load_embedded_catalog;
    use clap::Parser;

    #[derive(Parser)]
    struct TestCli {
        #[command(flatten)]
        args: FightArgs,
    }

    const TOWER: &str =
        r#"{"max_hp": 300, "slots": [{"item": {"id": 1, "item": "novice_blade"}}]}"#;

    fn parse(args: &[&str]) -> Result<FightArgs, clap::Error> {
        let args = ["fight"].iter().chain(args);
        TestCli::try_parse_from(args).map(|cli| cli.args)
    }

    fn setup(args: &[&str]) -> Result<(FightSetup, Option<RandomInput>), FightError> {
        let build_code = BuildCode::new(&load_embedded_catalog().unwrap()).unwrap();
        build_setup(&parse(args).unwrap(), &build_code)
    }

    #[test]
    fn invalid_arguments_are_rejected() {
        for args in [
            &[TOWER, "--oak", "--seeds", "0"][..],
            &[TOWER, TOWER, "--oak"],
            &[TOWER, TOWER, "--opponent", TOWER],
            &[TOWER, "--opponent", TOWER, "--oak"],
        ] {
            assert_eq!(parse(args).unwrap_err().exit_code(), 2, "{args:?}");
        }
        for args in [
            &[TOWER][..],
            &["--json", TOWER],
            &["--json", TOWER, TOWER, "--oak"],
            &["-", "-"],
        ] {
            let result = setup(args);
            assert!(matches!(result, Err(FightError::Usage(_))), "{args:?}");
        }
    }

    #[test]
    fn all_json_forms_are_read() {
        let decoded = format!(r#"{{"tower": {TOWER}, "estimated_day": 4}}"#);
        let fight = format!(
            r#"{{"day": 6, "player": {TOWER}, "opponent": {{"type": "oak"}}, "speed": 2}}"#
        );
        let request =
            format!(r#"{{"setup": {fight}, "random": {{"from": "seed", "seed": 7, "index": 3}}}}"#);

        let (plain, _) = setup(&["--json", TOWER, "--oak"]).unwrap();
        assert_eq!((plain.day, plain.speed), (1, 1));
        let (from_decoded, _) = setup(&["--json", &decoded, "--oak"]).unwrap();
        assert_eq!(from_decoded.day, 4);
        let (from_setup, random) = setup(&["--json", &fight]).unwrap();
        assert_eq!((from_setup.day, from_setup.speed), (6, 2));
        assert_eq!(random, None);
        let (from_request, random) = setup(&["--json", &request]).unwrap();
        assert_eq!(from_request, from_setup);
        assert_eq!(random, Some(RandomInput::Seed { seed: 7, index: 3 }));

        // The error is about the form that was meant.
        let broken = setup(&["--json", r#"{"player": {"max_hp": 1}, "day": 1}"#]);
        let Err(FightError::Failed(message)) = broken else {
            panic!("a setup without an opponent was accepted");
        };
        assert!(message.contains("opponent"), "{message}");
    }

    #[test]
    fn arguments_replace_values_of_the_json() {
        let fight = format!(
            r#"{{"day": 6, "player": {TOWER}, "opponent": {{"type": "oak"}}, "disabled_quirks": ["a"]}}"#
        );
        let (setup, _) = setup(&[
            r#"{"max_hp": 500}"#,
            r#"{"max_hp": 400}"#,
            "--json",
            &fight,
            "--day",
            "9",
            "--speed",
            "2",
            "--packs",
            "x,y",
            "--without-quirk",
            "b",
        ])
        .unwrap();
        assert_eq!(setup.player.max_hp, 500.0);
        let Opponent::Tower { tower } = &setup.opponent else {
            panic!("the opponent was not replaced");
        };
        assert_eq!(tower.max_hp, 400.0);
        assert_eq!((setup.day, setup.speed), (9, 2));
        assert_eq!(setup.packs, ["x", "y"]);
        assert_eq!(setup.disabled_quirks, ["a", "b"]);
    }

    #[test]
    fn merged_blocks_equal_one_large_block() {
        let fight = Fight::new(&load_embedded_catalog().unwrap()).unwrap();
        for args in [&[TOWER, TOWER][..], &[TOWER, "--oak"]] {
            let (setup, _) = setup(args).unwrap();
            let whole = run_blocks(&fight, &setup, 5, 20, 20).unwrap();
            let merged = run_blocks(&fight, &setup, 5, 20, 7).unwrap();
            assert_eq!(whole.fights, 20);
            assert_eq!(merged, whole);
        }
    }
}
