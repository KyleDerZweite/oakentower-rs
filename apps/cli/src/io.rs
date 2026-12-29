//! Reads the inputs that several commands share: JSON, towers and dates.

use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use oakentower_api::Tower;
use oakentower_api::build_code::{BuildCode, CodeWarning, Date, DecodeRequest};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputFormat {
    #[default]
    Text,
    Json,
}

/// A tower as printed by the decoder. Its other fields are ignored.
#[derive(Deserialize)]
struct DecodedTowerInput {
    tower: Tower,
    #[serde(default)]
    estimated_day: Option<u16>,
}

/// Reads JSON text from stdin (`-`), the argument itself or a file.
pub fn read_json_input(spec: &str) -> Result<String, String> {
    if spec == "-" {
        read_stdin()
    } else if is_json(spec) {
        Ok(spec.to_owned())
    } else {
        read_file(Path::new(spec))
    }
}

/// Reads text from stdin (`-`) or the argument itself.
pub fn read_text_or_stdin(spec: &str) -> Result<String, String> {
    if spec == "-" {
        read_stdin()
    } else {
        Ok(spec.to_owned())
    }
}

/// Reads a tower from stdin (`-`), a file or the argument itself. Each can hold JSON or a build
/// code. Returns the estimated day and the warnings of the decoder if there are any.
pub fn resolve_tower_input(
    build_code: &BuildCode,
    input: &str,
) -> Result<(Tower, Option<u16>, Vec<CodeWarning>), String> {
    let path = Path::new(input);
    let (source, text) = if input == "-" {
        ("stdin", read_stdin()?)
    } else if path.is_file() {
        (input, read_file(path)?)
    } else {
        ("argument", input.to_owned())
    };
    if is_json(&text) {
        let (tower, day) =
            parse_tower(&text).map_err(|err| format!("{source}: invalid tower JSON: {err}"))?;
        return Ok((tower, day, Vec::new()));
    }
    let code = text.trim().to_owned();
    let decoded = build_code
        .decode(&DecodeRequest { code })
        .map_err(|err| format!("{source}: not a file, tower JSON or valid build code: {err}"))?;
    Ok((decoded.tower, decoded.estimated_day, decoded.warnings))
}

fn parse_tower(text: &str) -> Result<(Tower, Option<u16>), serde_json::Error> {
    let value: Value = serde_json::from_str(text)?;
    if value.get("tower").is_some() {
        let input: DecodedTowerInput = serde_json::from_value(value)?;
        Ok((input.tower, input.estimated_day))
    } else {
        Ok((serde_json::from_value(value)?, None))
    }
}

fn is_json(text: &str) -> bool {
    text.trim_start().starts_with(['{', '['])
}

fn read_stdin() -> Result<String, String> {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|err| format!("failed to read stdin: {err}"))?;
    Ok(text)
}

fn read_file(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read file '{}': {err}", path.display()))
}

/// The current day in UTC, or 2026-01-01 if the clock is before 1970.
pub fn today_date() -> Date {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|time| date_from_unix_days(time.as_secs() / 86_400))
        .unwrap_or(Date {
            year: 2026,
            month: 1,
            day: 1,
        })
}

/// `civil_from_days` by Howard Hinnant, for days since 1970-01-01. `None` if the year is too large.
fn date_from_unix_days(days: u64) -> Option<Date> {
    // Eras of 400 years start on 0000-03-01, so that a leap day is the last day of its year.
    let days = days + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    Some(Date {
        year: year.try_into().ok()?,
        month: month.try_into().ok()?,
        day: day.try_into().ok()?,
    })
}

/// Parses `YYYY-MM-DD`.
pub fn parse_date(s: &str) -> Result<Date, String> {
    let invalid = || format!("invalid date '{s}', expected YYYY-MM-DD");
    let parts: Vec<&str> = s.split('-').collect();
    let &[year, month, day] = parts.as_slice() else {
        return Err(invalid());
    };
    let is_number = |part: &str, len| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
    if !(is_number(year, 4) && is_number(month, 2) && is_number(day, 2)) {
        return Err(invalid());
    }
    let date = Date {
        year: year.parse().map_err(|_| invalid())?,
        month: month.parse().map_err(|_| invalid())?,
        day: day.parse().map_err(|_| invalid())?,
    };
    if date.day == 0 || date.day > days_in_month(date.year, date.month) {
        return Err(format!("invalid date '{s}', this day does not exist"));
    }
    Ok(date)
}

/// 0 for an unknown month.
fn days_in_month(year: u16, month: u8) -> u8 {
    let is_leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap => 29,
        2 => 28,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::load_embedded_catalog;
    use oakentower_api::build_code::{EncodeRequest, RunValues};

    fn date(year: u16, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn json_input_is_inline_or_a_file() {
        for text in ["{\"a\": 1}", "  [1, 2]"] {
            assert_eq!(read_json_input(text).unwrap(), text);
        }
        let path = std::env::temp_dir().join(format!("oaken_cli_io_{}.json", std::process::id()));
        std::fs::write(&path, "{}").unwrap();
        let text = read_json_input(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(text.unwrap(), "{}");
        let err = read_json_input("/nonexistent/input.json").unwrap_err();
        assert!(err.contains("/nonexistent/input.json"), "{err}");
    }

    #[test]
    fn towers_come_from_json_files_and_build_codes() {
        let build_code = BuildCode::new(&load_embedded_catalog().unwrap()).unwrap();
        let plain = r#"{"max_hp": 300}"#;
        let (tower, day, warnings) = resolve_tower_input(&build_code, plain).unwrap();
        assert_eq!((tower.max_hp, day), (300.0, None));
        assert!(warnings.is_empty());

        let decoded = r#"{"tower": {"max_hp": 300}, "estimated_day": 4, "warnings": []}"#;
        let (same, day, _) = resolve_tower_input(&build_code, decoded).unwrap();
        assert_eq!((&same, day), (&tower, Some(4)));

        let request = EncodeRequest {
            tower,
            run: RunValues::default(),
            date: date(2026, 1, 1),
        };
        let code = build_code.encode(&request).unwrap().code;
        let expected = build_code
            .decode(&DecodeRequest { code: code.clone() })
            .unwrap();
        let expected = (expected.tower, expected.estimated_day, expected.warnings);
        assert_eq!(resolve_tower_input(&build_code, &code).unwrap(), expected);

        let path = std::env::temp_dir().join(format!("oaken_cli_code_{}.txt", std::process::id()));
        std::fs::write(&path, code + "\n").unwrap();
        let from_file = resolve_tower_input(&build_code, path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(from_file.unwrap(), expected);

        for input in ["{", r#"{"max_hp": 1, "unknown": 1}"#, "no code"] {
            assert!(resolve_tower_input(&build_code, input).is_err(), "{input}");
        }
    }

    #[test]
    fn unix_days_become_dates() {
        for (days, expected) in [
            (0, date(1970, 1, 1)),
            (11_016, date(2000, 2, 29)),
            (11_017, date(2000, 3, 1)),
            (20_453, date(2025, 12, 31)),
            (20_454, date(2026, 1, 1)),
        ] {
            assert_eq!(date_from_unix_days(days), Some(expected));
        }
        assert_eq!(date_from_unix_days(u64::from(u32::MAX)), None);
        assert!(today_date().year >= 2026);
    }

    #[test]
    fn dates_are_parsed_strictly() {
        assert_eq!(parse_date("2026-07-09"), Ok(date(2026, 7, 9)));
        assert_eq!(parse_date("2028-02-29"), Ok(date(2028, 2, 29)));
        for text in [
            "",
            "2026-7-9",
            "2026-07",
            "2026-07-09-1",
            "2026-00-01",
            "2026-13-01",
            "2026-01-00",
            "2026-02-29",
            "2026-+1-01",
            "09.07.2026",
        ] {
            assert!(parse_date(text).is_err(), "{text}");
        }
    }
}
