//! Runs the `optimize`, `build-code`, `fight` and `api` commands from start to end.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const TOWER: &str = r#"{"max_hp": 100, "perks": ["perk4"], "slots": [
    {"kind": "poison", "item": {"id": 1, "item": "bone_club", "star": 1}},
    {"item": {"id": 2, "item": "novice_blade"}}]}"#;
const RIVAL: &str = r#"{"max_hp": 100, "slots": [{"item": {"id": 1, "item": "novice_blade"}}]}"#;
const DATE: &str = "2026-05-01";

struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, text: &str) -> Self {
        let file = format!("oakentower_cli_v1_{}_{name}.json", std::process::id());
        let path = std::env::temp_dir().join(file);
        fs::write(&path, text).expect("write temp file");
        Self(path)
    }

    fn as_str(&self) -> &str {
        self.0.to_str().expect("valid UTF-8 temp path")
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Stdin is empty, so that a command that reads it by mistake fails instead of hanging.
fn output(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn success(args: &[&str], output: Output) -> String {
    assert_eq!(
        output.status.code(),
        Some(0),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn run(args: &[&str]) -> String {
    success(args, output(args))
}

fn run_with_stdin(args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The handle is dropped here, which closes the pipe. A write error is not the point: the exit
    // code and stderr of the command tell more.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    success(args, child.wait_with_output().unwrap())
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|err| panic!("{err} in:\n{text}"))
}

/// A code that a player copied from the game, with a single item.
fn real_code() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/build-codes/01.json");
    let codes = parse(&fs::read_to_string(path).unwrap());
    codes[3].as_str().unwrap().to_owned()
}

fn encode(json: &str) -> String {
    let code = run(&["build-code", "encode", "--json", json, "--date", DATE]);
    code.trim().to_owned()
}

fn assert_help(args: &[&str], usage: &str) {
    let help = run(args);
    let line = help.lines().find(|line| line.starts_with("Usage: "));
    assert!(
        line.is_some_and(|line| line.starts_with(&format!("Usage: oaken-rs {usage}"))),
        "{help}"
    );
    assert!(help.contains("Options:"), "{help}");
    assert!(help.contains("--data-dir"), "{help}");
}

/// The slots of the items, in the order of their IDs.
fn slots(placement: &Value) -> Vec<(u64, u64)> {
    let items = placement["items"].as_array().unwrap();
    let mut slots: Vec<_> = items
        .iter()
        .map(|item| (item["id"].as_u64().unwrap(), item["slot"].as_u64().unwrap()))
        .collect();
    slots.sort_unstable();
    slots
}

fn assert_placements(result: &Value) {
    assert_eq!(slots(&result["current"]), [(1, 0), (2, 1)]);
    assert_eq!(slots(&result["best"]).len(), 2);
    assert!(result["notes"].is_array(), "{result}");
    let total = |name: &str| result[name]["score"]["total"].as_f64().unwrap();
    assert!(total("current") > 0.0, "{result}");
    assert!(total("best") >= total("current"), "{result}");
}

#[test]
fn commands_without_input_print_their_help() {
    assert_help(&["optimize"], "optimize [OPTIONS]");
    assert_help(&["fight"], "fight [OPTIONS]");
    assert_help(&["api"], "api [OPTIONS]");
    assert_help(&["build-code", "encode"], "build-code encode [OPTIONS]");
}

#[test]
fn optimize_takes_a_real_build_code() {
    let code = real_code();
    let text = run(&["optimize", &code]);
    for part in [
        "Goal: damage to a target",
        "Current: ",
        "Best: ",
        "Best order",
    ] {
        assert!(text.contains(part), "{part} is missing in:\n{text}");
    }

    let result = parse(&run(&["optimize", &code, "--format", "json"]));
    assert_eq!(slots(&result["current"]).len(), 1);
    assert_eq!(slots(&result["best"]).len(), 1);
    assert!(result["best"]["score"]["burst_dps"].is_number(), "{result}");
    assert!(result["notes"].is_array(), "{result}");
}

#[test]
fn optimize_reads_the_same_json_from_an_argument_a_file_and_stdin() {
    let inline = run(&["optimize", "--json", TOWER, "--format", "json"]);
    let result = parse(&inline);
    assert_placements(&result);
    let score = &result["best"]["score"];
    assert!(score["sustained_dps"].is_number(), "{result}");
    assert!(score.get("win_rate").is_none(), "{result}");

    let file = TempFile::new("optimize", TOWER);
    let args = ["optimize", "--json", file.as_str(), "--format", "json"];
    assert_eq!(run(&args), inline);
    let args = ["optimize", "--json", "-", "--format", "json"];
    assert_eq!(run_with_stdin(&args, TOWER), inline);
}

#[test]
fn optimize_against_the_oak_reports_both_goals() {
    let args = [
        "optimize", "--json", TOWER, "--day", "5", "--speed", "2", "--oak", "--format", "json",
    ];
    let result = parse(&run(&args));
    assert_eq!(slots(&result["current"]), [(1, 0), (2, 1)]);
    for (best, damage) in [
        ("best_opening", "opening_damage"),
        ("best_total", "total_damage"),
    ] {
        assert_eq!(slots(&result[best]).len(), 2);
        let of = |name: &str| result[name][damage].as_f64().unwrap();
        assert!(of("current") > 0.0, "{result}");
        assert!(of(best) >= of("current"), "{result}");
    }
}

#[test]
fn optimize_against_a_rival_reports_wins() {
    // The rival of a full setup and the flag have the same effect.
    let flag = run(&[
        "optimize", "--json", TOWER, "--rival", RIVAL, "--format", "json",
    ]);
    let setup = format!(r#"{{"day": 1, "tower": {TOWER}, "rival": {RIVAL}}}"#);
    assert_eq!(run(&["optimize", "--json", &setup, "-f", "json"]), flag);

    let result = parse(&flag);
    assert_placements(&result);
    for name in ["current", "best"] {
        let score = &result[name]["score"];
        let win_rate = score["win_rate"].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&win_rate), "{result}");
        assert!(score["hp_lead"].is_number(), "{result}");
        assert!(score.get("burst_dps").is_none(), "{result}");
    }
}

#[test]
fn build_code_encodes_and_decodes() {
    let code = encode(TOWER);
    assert!(!code.is_empty() && !code.contains(char::is_whitespace));
    let args = [
        "build-code",
        "encode",
        "--json",
        TOWER,
        "--date",
        DATE,
        "--format",
        "json",
    ];
    assert_eq!(parse(&run(&args)), json!({ "code": code }));

    let text = run(&["build-code", "decode", &code]);
    for part in [
        "HP: 100 / 100",
        "Perks: perk4",
        "0 [poison] bone_club (star 1)",
        "1 [normal] novice_blade (star 0)",
    ] {
        assert!(text.contains(part), "{part} is missing in:\n{text}");
    }

    let decoded = parse(&run(&["build-code", "decode", &code, "--format", "json"]));
    assert_eq!(decoded["tower"]["max_hp"], 100.0);
    assert_eq!(decoded["tower"]["slots"][0]["item"]["item"], "bone_club");
    assert!(decoded["run"].is_object(), "{decoded}");
    assert_eq!(decoded["estimated_day"], 1);
    assert!(decoded["warnings"].is_array(), "{decoded}");
}

#[test]
fn decoded_json_can_be_piped_back_into_encode() {
    for code in [encode(TOWER), real_code()] {
        let decoded = run(&["build-code", "decode", &code, "--format", "json"]);
        let args = ["build-code", "encode", "--json", "-", "--date", DATE];
        let encoded = run_with_stdin(&args, &decoded);
        let args = ["build-code", "decode", "-", "--format", "json"];
        assert_eq!(run_with_stdin(&args, &encoded), decoded);
    }
}

#[test]
fn decoded_json_can_be_piped_into_optimize_and_fight() {
    let decoded = run(&["build-code", "decode", &encode(TOWER), "--format", "json"]);

    let args = ["optimize", "--json", "-", "--format", "json"];
    assert_placements(&parse(&run_with_stdin(&args, &decoded)));

    let args = ["fight", "--json", "-", "--oak", "--format", "json"];
    let trace = parse(&run_with_stdin(&args, &decoded));
    assert_eq!(trace["player"]["items"][0]["item"], "bone_club");
    assert!(trace["player"]["damage"].as_f64().unwrap() > 0.0);
}

#[test]
fn fight_runs_a_single_seed() {
    let opponent = encode(RIVAL);
    let text = run(&["fight", TOWER, &opponent]);
    for part in [
        "winner: player",
        "duration: ",
        "#1 bone_club",
        "opponent items",
    ] {
        assert!(text.contains(part), "{part} is missing in:\n{text}");
    }

    let trace = parse(&run(&["fight", TOWER, &opponent, "--format", "json"]));
    assert_eq!(trace["winner"], "player");
    assert!(trace["ticks"].as_u64().unwrap() > 0);
    assert!(trace["opponent"]["hp"].as_f64().unwrap() < 1.0);
    for list in ["vitals", "events"] {
        assert!(!trace[list].as_array().unwrap().is_empty(), "{list}");
    }
}

#[test]
fn fight_adds_up_several_seeds() {
    let args = ["fight", TOWER, "--oak", "--seeds", "5", "--seed", "7"];
    let text = run(&args);
    assert!(text.starts_with("fights: 5\n"), "{text}");
    assert!(text.contains("oak damage: "), "{text}");

    let json_args = [&args[..], &["--format", "json"]].concat();
    let json = run(&json_args);
    assert_eq!(run(&json_args), json, "the same seed gives the same fights");
    let tally = parse(&json);
    assert_eq!(tally["fights"], 5);
    let count = |name: &str| tally[name].as_u64().unwrap();
    assert_eq!(count("wins") + count("losses") + count("draws"), 5);
    assert_eq!(tally["samples"].as_array().unwrap().len(), 5);
}

#[test]
fn fight_reads_a_setup_from_stdin() {
    let setup = format!(
        r#"{{"day": 3, "player": {TOWER}, "opponent": {{"type": "tower", "tower": {RIVAL}}}}}"#
    );
    let from_setup = run_with_stdin(&["fight", "--json", "-", "--format", "json"], &setup);
    assert_eq!(parse(&from_setup)["winner"], "player");
    let args = ["fight", TOWER, RIVAL, "--day", "3", "--format", "json"];
    assert_eq!(run(&args), from_setup);
}

#[test]
fn api_lists_its_endpoints() {
    let list = run(&["api", "--list"]);
    let endpoints: Vec<&str> = list.lines().collect();
    for endpoint in [
        "shop.start",
        "fight.run",
        "placement.score",
        "build_code.decode",
        "static_rules",
    ] {
        assert!(endpoints.contains(&endpoint), "{endpoint} is missing");
    }
}

#[test]
fn api_calls_endpoints() {
    let rules = parse(&run(&["api", "static_rules"]));
    let version = include_str!("../../../GAME_VERSION").trim();
    assert_eq!(rules["game_version"], version);

    let request = r#"{"start_max_hp":500,"to_level":3}"#;
    let table = parse(&run(&["api", "health.table", "--json", request]));
    let levels = table["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 3);
    assert_eq!(levels[0]["max_hp"], 500);

    // Stdin is also the default.
    let request = r#"{"shops": 10, "rerolls_per_day": 4}"#;
    for args in [
        &["api", "shop.plan", "--json", "-"][..],
        &["api", "shop.plan"],
    ] {
        let plan = parse(&run_with_stdin(args, request));
        assert_eq!((&plan["days"], &plan["rerolls"]), (&json!(2), &json!(8)));
        assert!(plan["gold"].is_number(), "{plan}");
    }
}

#[test]
fn api_runs_progression_calculations() {
    let started = parse(&run(&["api", "progression.start", "--json", "{}"]));
    assert_eq!(started["state"]["gold"], 55);
    assert_eq!(started["state"]["max_hp"], 500);

    let request = r#"{
        "state": {"day": 1, "level": 1, "xp": 0, "gold": 55, "income": 45, "max_hp": 500},
        "action": {"type": "next_day", "won": true}
    }"#;
    let morning = parse(&run(&["api", "progression.apply", "--json", request]));
    assert_eq!(morning["state"]["day"], 2);
    assert_eq!(morning["state"]["gold"], 100);
    assert_eq!(morning["state"]["xp"], 12);
    assert_eq!(morning["report"]["type"], "next_day");

    let buy = r#"{
        "state": {"day": 2, "level": 1, "xp": 12, "gold": 100, "income": 45, "max_hp": 500},
        "action": {"type": "buy_level"}
    }"#;
    let leveled = parse(&run(&["api", "progression.apply", "--json", buy]));
    assert_eq!(leveled["state"]["level"], 2);
    assert_eq!(leveled["state"]["gold"], 60);
    assert_eq!(leveled["state"]["max_hp"], 658);
    assert_eq!(leveled["report"]["gold_spent"], 40);

    // An unaffordable purchase is an API error on stderr, not a loss or a panic.
    let poor = r#"{
        "state": {"day": 2, "level": 1, "xp": 12, "gold": 2, "income": 45, "max_hp": 500},
        "action": {"type": "buy_xp"}
    }"#;
    let output = output(&["api", "progression.apply", "--json", poor]);
    assert_eq!(output.status.code(), Some(1));
    let error = parse(&String::from_utf8(output.stderr).unwrap());
    assert_eq!(error["code"], "not_enough_gold");
}

#[test]
fn api_reports_errors_as_json_on_stderr() {
    for args in [
        &["api", "unknown.endpoint"][..],
        &["api", "health.table", "--json", "/nonexistent/request.json"],
    ] {
        let output = output(args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let error = parse(&String::from_utf8(output.stderr).unwrap());
        assert_eq!(error["code"], "invalid_input");
        assert!(error["message"].is_string(), "{error}");
    }
}
