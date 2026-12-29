//! `build-code`: reads and writes the codes that players copy from the game.

use std::fmt::{Display, Write};
use std::path::Path;
use std::process::ExitCode;

use clap::{Args, Subcommand};
use oakentower_api::build_code::{
    BuildCode, CodeWarning, Date, DecodeRequest, DecodedTower, EncodeRequest, RunValues,
};
use oakentower_api::{StatOverrides, Tower, TowerItem};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog;
use crate::io::{self, OutputFormat};

#[derive(Debug, Args)]
pub struct BuildCodeArgs {
    #[command(subcommand)]
    pub command: BuildCodeCommand,
}

#[derive(Debug, Subcommand)]
pub enum BuildCodeCommand {
    /// Show the tower in a build code
    Decode(DecodeArgs),
    /// Write a tower as a build code
    Encode(EncodeArgs),
}

#[derive(Debug, Args)]
pub struct DecodeArgs {
    /// Build code from the game, or - for stdin
    pub code: String,
    /// Output format
    #[arg(short = 'f', long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
}

#[derive(Debug, Args)]
pub struct EncodeArgs {
    /// Tower, output of `build-code decode` or encode request, as JSON, a file or - for stdin
    #[arg(long, value_name = "DATA|FILE|-")]
    pub json: Option<String>,
    /// Date in the code. The one in the JSON or today (UTC) if left out
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub date: Option<String>,
    /// Output format
    #[arg(short = 'f', long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
}

/// An `EncodeRequest` without the need for a date, or a `DecodedTower`.
#[derive(Deserialize)]
struct EncodeInput {
    tower: Tower,
    #[serde(default)]
    run: RunValues,
    #[serde(default)]
    date: Option<Date>,
}

/// Prints the help of `encode` if it has no input.
pub fn run_build_code(
    args: &BuildCodeArgs,
    data_dir: Option<&Path>,
    print_encode_help: impl FnOnce(),
) -> ExitCode {
    let result = match &args.command {
        BuildCodeCommand::Decode(args) => decode(args, data_dir),
        BuildCodeCommand::Encode(args) => match &args.json {
            Some(spec) => encode(args, spec, data_dir),
            None => {
                print_encode_help();
                return ExitCode::SUCCESS;
            }
        },
    };
    match result {
        Ok(output) => {
            println!("{}", output.trim_end());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn load(data_dir: Option<&Path>) -> Result<BuildCode, String> {
    BuildCode::new(&catalog::load_catalog(data_dir)?).map_err(|err| err.to_string())
}

fn decode(args: &DecodeArgs, data_dir: Option<&Path>) -> Result<String, String> {
    let code = io::read_text_or_stdin(&args.code)?.trim().to_owned();
    let decoded = load(data_dir)?
        .decode(&DecodeRequest { code })
        .map_err(|err| err.to_string())?;
    match args.format {
        OutputFormat::Json => to_json(&decoded),
        OutputFormat::Text => Ok(describe(&decoded)),
    }
}

fn encode(args: &EncodeArgs, spec: &str, data_dir: Option<&Path>) -> Result<String, String> {
    let date = args.date.as_deref().map(io::parse_date).transpose()?;
    let request = parse_encode_input(&io::read_json_input(spec)?, date)?;
    let encoded = load(data_dir)?
        .encode(&request)
        .map_err(|err| err.to_string())?;
    match args.format {
        OutputFormat::Json => to_json(&encoded),
        OutputFormat::Text => Ok(encoded.code),
    }
}

/// `date` replaces the one in the JSON. Without any, it is today.
fn parse_encode_input(text: &str, date: Option<Date>) -> Result<EncodeRequest, String> {
    let invalid = |err: serde_json::Error| format!("invalid tower JSON: {err}");
    let value: Value = serde_json::from_str(text).map_err(invalid)?;
    let input = if value.get("tower").is_some() {
        serde_json::from_value(value).map_err(invalid)?
    } else {
        EncodeInput {
            tower: serde_json::from_value(value).map_err(invalid)?,
            run: RunValues::default(),
            date: None,
        }
    };
    Ok(EncodeRequest {
        tower: input.tower,
        run: input.run,
        date: date.or(input.date).unwrap_or_else(io::today_date),
    })
}

pub(crate) fn to_json(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|err| format!("failed to write JSON: {err}"))
}

/// Name and star of an item.
pub(crate) fn describe_item(item: &TowerItem) -> String {
    format!("{} (star {})", item.item, item.star)
}

/// A warning of the decoder without its stable name. Its message counts slots from 1 like the code,
/// so the slot in our own count follows.
pub(crate) fn describe_warning(warning: &CodeWarning) -> String {
    match warning.slot {
        Some(slot) => format!("{} (slot {slot} in this output)", warning.message),
        None => warning.message.clone(),
    }
}

fn describe(decoded: &DecodedTower) -> String {
    let DecodedTower {
        tower,
        run,
        estimated_day,
        warnings,
    } = decoded;
    let mut lines = vec![
        format!("Estimated day: {}", or_unknown(*estimated_day)),
        format!(
            "HP: {} / {}",
            tower.hp.unwrap_or(tower.max_hp),
            tower.max_hp
        ),
        format!("Shield: {}", tower.start_shield),
        format!("Level: {}", or_unknown(tower.level)),
        format!("Shock damage: {}", or_unknown(tower.shock_damage)),
        format!("Perks: {}", list(tower.perks.iter().cloned())),
    ];
    let encounters = tower.encounters.iter().map(|choice| match choice.day {
        Some(day) => format!("{} (day {day})", choice.id),
        None => choice.id.clone(),
    });
    lines.push(format!("Encounters: {}", list(encounters)));

    lines.push("\nSlots:".to_owned());
    for (index, slot) in tower.slots.iter().enumerate() {
        let mut line = format!("  {index} [{}] ", slot.kind);
        match &slot.item {
            Some(item) => {
                line += &describe_item(item);
                if let Some(rotation) = item.rotation {
                    line += &format!(", facing {}", label(&rotation));
                }
                if !item.types.is_empty() {
                    line += &format!(", added types: {}", item.types.join(", "));
                }
                let stats = describe_stats(&item.stats);
                if !stats.is_empty() {
                    line += &format!("\n      {stats}");
                }
            }
            None => line += "empty",
        }
        lines.push(line);
    }

    lines.push("\nRun:".to_owned());
    lines.push(format!("  Luck: {}", or_unknown(run.luck)));
    lines.push(format!("  Lives: {}", or_unknown(run.lives)));
    lines.push(format!("  Trophies: {}", or_unknown(run.trophies)));
    let revived = run
        .revived
        .map(|revived| if revived { "yes" } else { "no" });
    lines.push(format!("  Revival used: {}", or_unknown(revived)));

    let mut text = lines.join("\n");
    push_section(&mut text, "Warnings", warnings.iter().map(describe_warning));
    text
}

/// Adds a list with a heading, or nothing if the list is empty.
pub(crate) fn push_section(
    text: &mut String,
    heading: &str,
    entries: impl IntoIterator<Item = String>,
) {
    let mut entries = entries.into_iter().peekable();
    if entries.peek().is_some() {
        let _ = write!(text, "\n\n{heading}:");
    }
    for entry in entries {
        let _ = write!(text, "\n  - {entry}");
    }
}

/// The name of a plain enum variant in JSON, with spaces.
pub(crate) fn label(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name.replace('_', " "),
        _ => "unknown".to_owned(),
    }
}

/// Leaves out stats that are zero or off.
fn describe_stats(stats: &StatOverrides) -> String {
    let Ok(Value::Object(stats)) = serde_json::to_value(stats) else {
        return String::new();
    };
    let stats = stats.iter().filter_map(|(name, value)| {
        let name = name.replace('_', " ");
        match value {
            Value::Bool(true) => Some(name),
            Value::Number(number) => {
                let number = number.as_f64().filter(|&number| number != 0.0)?;
                Some(format!("{name} {number}"))
            }
            _ => None,
        }
    });
    stats.collect::<Vec<_>>().join(", ")
}

fn or_unknown(value: Option<impl Display>) -> String {
    value.map_or_else(|| "unknown".to_owned(), |value| value.to_string())
}

fn list(entries: impl Iterator<Item = String>) -> String {
    let entries: Vec<_> = entries.collect();
    if entries.is_empty() {
        "none".to_owned()
    } else {
        entries.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATE: Date = Date {
        year: 2026,
        month: 7,
        day: 9,
    };

    #[test]
    fn encode_takes_requests_decoded_and_plain_towers() {
        let request = r#"{"tower": {"max_hp": 300}, "run": {"lives": 2},
            "date": {"year": 2026, "month": 1, "day": 2}}"#;
        let parsed = parse_encode_input(request, None).unwrap();
        assert_eq!((parsed.run.lives, parsed.date.day), (Some(2), 2));
        assert_eq!(parse_encode_input(request, Some(DATE)).unwrap().date, DATE);

        let decoded = r#"{"tower": {"max_hp": 300}, "run": {"lives": 2},
            "estimated_day": 3, "warnings": []}"#;
        let parsed = parse_encode_input(decoded, Some(DATE)).unwrap();
        assert_eq!((parsed.run.lives, parsed.date), (Some(2), DATE));

        let parsed = parse_encode_input(r#"{"max_hp": 300}"#, Some(DATE)).unwrap();
        assert_eq!(parsed.tower.max_hp, 300.0);
        assert_eq!(parsed.run, RunValues::default());

        for text in [
            "{",
            "[]",
            r#"{"tower": {}}"#,
            r#"{"max_hp": 1, "other": 1}"#,
        ] {
            assert!(parse_encode_input(text, None).is_err(), "{text}");
        }
    }

    #[test]
    fn a_decoded_tower_is_described_and_can_be_encoded_again() {
        let codes = load(None).unwrap();
        let tower = r#"{"max_hp": 300, "perks": ["perk4"], "slots": [{"kind": "poison"},
            {"item": {"id": 1, "item": "bone_club", "star": 1}}]}"#;
        let code = codes
            .encode(&parse_encode_input(tower, Some(DATE)).unwrap())
            .unwrap()
            .code;
        let request = DecodeRequest { code: code.clone() };
        let decoded = codes.decode(&request).unwrap();
        let text = describe(&decoded);
        for part in [
            "HP: 300 / 300",
            "perk4",
            "0 [poison] empty",
            "bone_club (star 1)",
        ] {
            assert!(text.contains(part), "{part} is missing in:\n{text}");
        }
        let again = parse_encode_input(&to_json(&decoded).unwrap(), Some(DATE)).unwrap();
        assert_eq!(codes.encode(&again).unwrap().code, code);
    }
}
