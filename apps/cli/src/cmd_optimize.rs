//! `optimize`: finds the best order of the items on a tower.

use std::path::Path;
use std::process::ExitCode;

use clap::Args;
use oakentower_api::build_code::BuildCode;
use oakentower_api::fight::{FightSetup, Opponent, SupportNote, TowerPart};
use oakentower_api::placement::{
    FinishRequest, LayoutBlock, OakFinishRequest, OakPlacement, OakPlacements, OakScoreRequest,
    PlacedAt, PlacementScore, PlacementSetup, Placements, Placer, ScoreRequest,
};
use oakentower_api::{ApiError, Tower};
use serde::Deserialize;
use serde_json::Value;

use crate::catalog;
use crate::cmd_build_code::{describe_item, describe_warning, label, push_section, to_json};
use crate::io::{self, OutputFormat};

/// Most layouts the API takes in one block.
const BLOCK_SIZE: u32 = 10_000;

#[derive(Debug, Args)]
pub struct OptimizeArgs {
    /// Build code from the game. Also takes a file with a code or a tower, or - for stdin
    #[arg(conflicts_with = "json")]
    pub build_code: Option<String>,
    /// Placement setup, output of `build-code decode` or tower, as JSON, a file or - for stdin
    #[arg(long, value_name = "DATA|FILE|-")]
    pub json: Option<String>,
    /// Day of the run. The one in the JSON, the estimate from the code or 1 if left out
    #[arg(long)]
    pub day: Option<u16>,
    /// Tower to win against, as a build code, JSON, a file or - for stdin
    #[arg(long, value_name = "CODE|JSON", conflicts_with = "oak")]
    pub rival: Option<String>,
    /// Find the most damage to the Oak. Replaces a rival in the JSON
    #[arg(long, conflicts_with = "rival")]
    pub oak: bool,
    /// Active packs, separated by commas. Can be repeated
    #[arg(long, value_delimiter = ',')]
    pub packs: Vec<String>,
    /// Speed setting of the game, 1 or 2
    #[arg(long)]
    pub speed: Option<u8>,
    /// Frame rate setting of the game, 60, 90 or 120
    #[arg(long)]
    pub fps: Option<u32>,
    /// Output format
    #[arg(short = 'f', long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
}

/// A tower as printed by the decoder. Its other fields are ignored.
#[derive(Deserialize)]
struct DecodedInput {
    tower: Tower,
    #[serde(default)]
    estimated_day: Option<u16>,
}

/// The input before the flags change it.
#[derive(Debug, PartialEq)]
struct Input {
    tower: Tower,
    /// From the setup or the estimate of the decoder.
    day: Option<u16>,
    packs: Vec<String>,
    rival: Option<Tower>,
    speed: Option<u8>,
    fps: Option<u32>,
}

impl Input {
    fn new(tower: Tower, day: Option<u16>) -> Self {
        Self {
            tower,
            day,
            packs: Vec::new(),
            rival: None,
            speed: None,
            fps: None,
        }
    }
}

/// Prints the help if there is no input.
pub fn run_optimize(
    args: &OptimizeArgs,
    data_dir: Option<&Path>,
    print_help: impl FnOnce(),
) -> ExitCode {
    if args.build_code.is_none() && args.json.is_none() {
        print_help();
        return ExitCode::SUCCESS;
    }
    let source = args.json.as_deref().or(args.build_code.as_deref());
    if source == Some("-") && args.rival.as_deref() == Some("-") {
        eprintln!("error: only one input can come from stdin");
        return ExitCode::from(2);
    }
    match optimize(args, data_dir) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn optimize(args: &OptimizeArgs, data_dir: Option<&Path>) -> Result<String, String> {
    let catalog = catalog::load_catalog(data_dir)?;
    let build_code = BuildCode::new(&catalog).map_err(|err| err.to_string())?;
    let placer = Placer::new(&catalog).map_err(|err| err.to_string())?;
    let (setup, warnings) = read_setup(args, &build_code)?;

    let (json, mut text, notes) = if args.oak {
        let result = search_oak(&placer, &setup).map_err(|err| err.to_string())?;
        let text = describe_oak(&setup, &result);
        (to_json(&result)?, text, result.notes)
    } else {
        let result = search(&placer, &setup).map_err(|err| err.to_string())?;
        let text = describe(&setup, &result);
        (to_json(&result)?, text, result.notes)
    };
    match args.format {
        OutputFormat::Json => {
            // The result has no place for them.
            for warning in warnings {
                eprintln!("warning: {warning}");
            }
            Ok(json)
        }
        OutputFormat::Text => {
            push_section(&mut text, "Notes", notes.iter().map(describe_note));
            push_section(&mut text, "Build code warnings", warnings);
            Ok(text)
        }
    }
}

/// Reads all inputs and applies the flags. Also returns the warnings of the decoder.
fn read_setup(
    args: &OptimizeArgs,
    build_code: &BuildCode,
) -> Result<(PlacementSetup, Vec<String>), String> {
    let source = args.json.as_deref().or(args.build_code.as_deref());
    if source == Some("-") && args.rival.as_deref() == Some("-") {
        return Err("only one input can come from stdin".to_owned());
    }
    let mut warnings = Vec::new();
    let input = match (&args.json, &args.build_code) {
        (Some(spec), _) => parse_input(&io::read_json_input(spec)?)?,
        (None, Some(code)) => {
            let (tower, day, found) = io::resolve_tower_input(build_code, code)?;
            warnings.extend(found.iter().map(describe_warning));
            Input::new(tower, day)
        }
        (None, None) => return Err("missing build code or --json".to_owned()),
    };
    let rival = match &args.rival {
        Some(rival) => {
            let (tower, _, found) = io::resolve_tower_input(build_code, rival)
                .map_err(|err| format!("rival: {err}"))?;
            let found = found.iter().map(describe_warning);
            warnings.extend(found.map(|warning| format!("rival: {warning}")));
            Some(tower)
        }
        None => input.rival,
    };
    let setup = PlacementSetup {
        day: args.day.or(input.day).unwrap_or(1),
        tower: input.tower,
        packs: if args.packs.is_empty() {
            input.packs
        } else {
            args.packs.clone()
        },
        rival,
        speed: args.speed.or(input.speed).unwrap_or(1),
        fps: args.fps.or(input.fps).unwrap_or(60),
    };
    Ok((setup, warnings))
}

fn parse_input(text: &str) -> Result<Input, String> {
    let value: Value = serde_json::from_str(text).map_err(|err| format!("invalid JSON: {err}"))?;
    let has = |key: &str| value.get(key).is_some();
    if !has("tower") {
        let tower = serde_json::from_value(value);
        let tower = tower.map_err(|err| format!("invalid tower JSON: {err}"))?;
        return Ok(Input::new(tower, None));
    }
    // An incomplete setup must not pass as a decoded tower, which would drop its other fields.
    if ["day", "packs", "rival", "speed", "fps"]
        .into_iter()
        .any(has)
    {
        let setup: PlacementSetup = serde_json::from_value(value)
            .map_err(|err| format!("invalid placement setup JSON: {err}"))?;
        return Ok(Input {
            tower: setup.tower,
            day: Some(setup.day),
            packs: setup.packs,
            rival: setup.rival,
            speed: Some(setup.speed),
            fps: Some(setup.fps),
        });
    }
    let decoded: DecodedInput = serde_json::from_value(value)
        .map_err(|err| format!("invalid decoded tower JSON: {err}"))?;
    Ok(Input::new(decoded.tower, decoded.estimated_day))
}

/// Runs `score` for one block after the other and joins the candidates. `score` returns the number
/// of all layouts, the number it scored and its candidates.
fn collect_blocks<T>(
    mut score: impl FnMut(LayoutBlock) -> Result<(u32, u32, Vec<T>), ApiError>,
) -> Result<Vec<T>, ApiError> {
    let mut candidates = Vec::new();
    let mut offset = 0;
    loop {
        let count = BLOCK_SIZE;
        let (layouts, scored, best) = score(LayoutBlock { offset, count })?;
        candidates.extend(best);
        offset += scored;
        if scored == 0 || offset >= layouts {
            return Ok(candidates);
        }
    }
}

fn search(placer: &Placer, setup: &PlacementSetup) -> Result<Placements, ApiError> {
    let candidates = collect_blocks(|block| {
        let setup = setup.clone();
        let result = placer.score(&ScoreRequest { setup, block })?;
        Ok((result.layouts, result.scored, result.candidates))
    })?;
    placer.finish(&FinishRequest {
        setup: setup.clone(),
        candidates,
    })
}

fn search_oak(placer: &Placer, setup: &PlacementSetup) -> Result<OakPlacements, ApiError> {
    let setup = FightSetup {
        day: setup.day,
        player: setup.tower.clone(),
        opponent: Opponent::Oak {},
        speed: setup.speed,
        fps: setup.fps,
        packs: setup.packs.clone(),
        duos: false,
        extra_copies: Vec::new(),
        disabled_quirks: Vec::new(),
    };
    let candidates = collect_blocks(|block| {
        let setup = setup.clone();
        let result = placer.oak_score(&OakScoreRequest { setup, block })?;
        Ok((result.layouts, result.scored, result.candidates))
    })?;
    placer.oak_finish(&OakFinishRequest { setup, candidates })
}

fn describe(setup: &PlacementSetup, result: &Placements) -> String {
    let goal = if setup.rival.is_some() {
        "wins against the rival"
    } else {
        "damage to a target"
    };
    let Placements { current, best, .. } = result;
    let mut text = header(setup, goal);
    text += &format!("\nCurrent: {}", describe_score(&current.score));
    text += &format!("\nBest:    {}", describe_score(&best.score));
    push_order(&mut text, "Best order", setup, &current.items, &best.items);
    text
}

fn describe_oak(setup: &PlacementSetup, result: &OakPlacements) -> String {
    let score = |placement: &OakPlacement| {
        let mut text = format!(
            "{:.1} in the first 30 s, {:.1} in total",
            placement.opening_damage, placement.total_damage
        );
        if placement.unfinished > 0 {
            text += &format!(" ({} fights reached the time limit)", placement.unfinished);
        }
        text
    };
    let OakPlacements {
        current,
        best_opening,
        best_total,
        ..
    } = result;
    let mut text = header(setup, "damage to the Oak");
    text += &format!("\nCurrent:      {}", score(current));
    text += &format!("\nBest opening: {}", score(best_opening));
    text += &format!("\nBest total:   {}", score(best_total));
    let mut order = |heading: &str, best: &OakPlacement| {
        push_order(&mut text, heading, setup, &current.items, &best.items);
    };
    if best_opening.layout == best_total.layout {
        order("Best order for both", best_total);
    } else {
        order("Best order for the first 30 s", best_opening);
        order("Best order for the whole fight", best_total);
    }
    text
}

fn header(setup: &PlacementSetup, goal: &str) -> String {
    format!(
        "Goal: {goal}\nDay: {}, speed: {}x\n",
        setup.day, setup.speed
    )
}

fn describe_score(score: &PlacementScore) -> String {
    let mut parts = Vec::new();
    if let Some(rate) = score.win_rate {
        parts.push(format!("{:.1}% wins", rate * 100.0));
    }
    if let Some(lead) = score.hp_lead {
        parts.push(format!("average HP lead {lead:.1}"));
    }
    if let Some(dps) = score.burst_dps {
        parts.push(format!("{dps:.2} DPS in the first 10 s"));
    }
    if let Some(dps) = score.sustained_dps {
        parts.push(format!("{dps:.2} DPS in the next 20 s"));
    }
    if let Some(gain) = score.carry_gain {
        parts.push(format!("{gain:.2} DPS from lasting gains"));
    }
    format!("score {:.3} ({})", score.total, parts.join(", "))
}

/// Lists all slots with the items of the best order.
fn push_order(
    text: &mut String,
    heading: &str,
    setup: &PlacementSetup,
    current: &[PlacedAt],
    best: &[PlacedAt],
) {
    if current == best {
        *text += &format!("\n\n{heading} (same as the current one):");
    } else {
        *text += &format!("\n\n{heading}:");
    }
    let items = || {
        setup
            .tower
            .slots
            .iter()
            .filter_map(|slot| slot.item.as_ref())
    };
    for slot in 0..6 {
        let kind = setup.tower.slots.get(usize::from(slot));
        let kind = kind.map_or("normal", |slot| &slot.kind);
        *text += &format!("\n  {slot} [{kind}] ");
        let Some(place) = best.iter().find(|place| place.slot == slot) else {
            *text += "empty";
            continue;
        };
        match items().find(|item| item.id == place.id) {
            Some(item) => *text += &describe_item(item),
            None => *text += &format!("item {}", place.id),
        }
        if let Some(rotation) = place.rotation {
            *text += &format!(", facing {}", label(&rotation));
        }
        let old = current.iter().find(|old| old.id == place.id);
        if let Some(old) = old.filter(|old| old.slot != slot) {
            *text += &format!(", from slot {}", old.slot);
        }
    }
}

fn describe_note(note: &SupportNote) -> String {
    let part = match &note.part {
        TowerPart::Item {
            item, star, slot, ..
        } => format!("{item} (star {star}) in current slot {slot}"),
        TowerPart::Slot { slot, kind } => format!("{kind} slot {slot}"),
        TowerPart::Encounter { id } => format!("encounter {id}"),
    };
    let mut text = format!("{}: {part}: {}", label(&note.side), label(&note.coverage));
    if let Some(missing) = &note.missing {
        text += &format!(" ({})", label(missing));
    }
    if let Some(detail) = note.detail {
        text += &format!(", {detail}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct TestCli {
        #[command(flatten)]
        args: OptimizeArgs,
    }

    const TOWER: &str = r#"{"max_hp": 300, "slots": [{"kind": "poison"},
        {"item": {"id": 7, "item": "bone_club", "star": 1}}]}"#;

    fn args(list: &[&str]) -> OptimizeArgs {
        let list = std::iter::once("optimize").chain(list.iter().copied());
        TestCli::try_parse_from(list).unwrap().args
    }

    #[test]
    fn json_can_be_a_setup_a_decoded_tower_or_a_tower() {
        let tower: Tower = serde_json::from_str(TOWER).unwrap();
        let plain = parse_input(TOWER).unwrap();
        assert_eq!(plain, Input::new(tower.clone(), None));

        let decoded = format!(r#"{{"tower": {TOWER}, "run": {{}}, "estimated_day": 4}}"#);
        assert_eq!(parse_input(&decoded).unwrap(), Input::new(tower, Some(4)));

        let setup = format!(r#"{{"tower": {TOWER}, "day": 5, "speed": 2, "rival": {TOWER}}}"#);
        let setup = parse_input(&setup).unwrap();
        assert_eq!((setup.day, setup.speed), (Some(5), Some(2)));
        assert!(setup.rival.is_some());

        let incomplete = format!(r#"{{"tower": {TOWER}, "rival": {TOWER}}}"#);
        assert!(parse_input(&incomplete).unwrap_err().contains("day"));
    }

    #[test]
    fn flags_replace_values_of_the_json() {
        let build_code = BuildCode::new(&catalog::load_embedded_catalog().unwrap()).unwrap();
        let json = format!(r#"{{"tower": {TOWER}, "day": 5, "speed": 2, "packs": ["a"]}}"#);
        let read = |list: &[&str]| read_setup(&args(list), &build_code).unwrap().0;

        let setup = read(&["--json", &json]);
        assert_eq!((setup.day, setup.speed), (5, 2));
        assert_eq!(setup.packs, ["a"]);

        let flags = ["--day", "3", "--speed", "1", "--packs", "b,c", "--rival"];
        let setup = read(&[&["--json", &json], &flags[..], &[TOWER]].concat());
        assert_eq!((setup.day, setup.speed), (3, 1));
        assert_eq!(setup.packs, ["b", "c"]);
        assert!(setup.rival.is_some());

        let setup = read(&[TOWER]);
        assert_eq!((setup.day, setup.speed), (1, 1));
        assert!(read_setup(&args(&["-", "--rival", "-"]), &build_code).is_err());
    }

    #[test]
    fn conflicting_inputs_are_rejected() {
        for list in [
            &["code", "--json", "{}"][..],
            &["code", "--oak", "--rival", "x"],
        ] {
            let list = std::iter::once("optimize").chain(list.iter().copied());
            assert!(TestCli::try_parse_from(list).is_err());
        }
    }

    #[test]
    fn blocks_cover_all_layouts_and_stop_without_progress() {
        let mut offsets = Vec::new();
        let layouts = 2 * BLOCK_SIZE + 5;
        let candidates = collect_blocks(|block| {
            offsets.push(block.offset);
            let scored = block.count.min(layouts - block.offset);
            Ok((layouts, scored, vec![block.offset]))
        });
        assert_eq!(candidates.unwrap(), [0, BLOCK_SIZE, 2 * BLOCK_SIZE]);
        assert_eq!(offsets, [0, BLOCK_SIZE, 2 * BLOCK_SIZE]);
        assert!(
            collect_blocks::<u32>(|_| Ok((9, 0, vec![])))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn every_goal_finds_an_order() {
        for (extra, goal) in [
            (&[][..], "damage to a target"),
            (&["--rival", TOWER], "wins against the rival"),
            (&["--oak"], "damage to the Oak"),
        ] {
            let text = optimize(&args(&[&[TOWER], extra].concat()), None).unwrap();
            assert!(text.contains(goal), "{text}");
            assert!(text.contains("bone_club (star 1)"), "{text}");
            let json = [&[TOWER, "--format", "json"], extra].concat();
            let json: Value = serde_json::from_str(&optimize(&args(&json), None).unwrap()).unwrap();
            assert_eq!(json["current"]["items"][0]["id"], 7);
        }
    }
}
