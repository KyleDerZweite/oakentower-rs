use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use oakentower_combat::observation_to_fight_record;
use oakentower_records::{
    BuildHeader, CaptureSource, FightObservation, FightReference, Observed, RunAction, RunDay,
    RunOutcome, RunRecord, RunResult, RunStart, RunStep, write_to_path,
};

struct TempFixture(PathBuf);

impl TempFixture {
    fn new(name: &str, json: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("oakentower_cli_{}_{name}.json", std::process::id()));
        fs::write(&path, json).expect("write temp fixture");
        Self(path)
    }

    fn as_str(&self) -> &str {
        self.0.to_str().expect("valid UTF-8 temp path")
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

const SEED_FIXTURE_JSON: &str = r#"{
  "schema_version": 1,
  "meta": {
    "game_version": "v0.6.5.6",
    "speedup": 1,
    "source": "manual"
  },
  "winner": "opponent",
  "duration_sec": 21.6,
  "player": {
    "start_hp": 300,
    "end_hp": -12,
    "end_shield": 0,
    "slots": [
      {
        "slot_index": 0,
        "slot_kind": null,
        "item": {
          "slug": "novice_blade",
          "tier": 1,
          "cooldown": 2.6,
          "damage": 15.0,
          "crit_percent": 30.0
        }
      }
    ]
  },
  "opponent": {
    "start_hp": 300,
    "end_hp": 173,
    "end_shield": 0,
    "slots": [
      {
        "slot_index": 0,
        "slot_kind": null,
        "item": {
          "slug": "sanguine_blade",
          "tier": 1,
          "cooldown": 2.0,
          "damage": 25.0,
          "crit_percent": 25.0
        }
      }
    ]
  }
}"#;

const EXACT_OVERKILL_FIXTURE_JSON: &str = r#"{
  "schema_version": 1,
  "meta": {
    "game_version": "v0.6.5.6",
    "speedup": 1,
    "source": "manual"
  },
  "winner": "player",
  "duration_sec": 1.0167,
  "player": {
    "start_hp": 100,
    "end_hp": 100,
    "end_shield": 0,
    "slots": [
      {
        "slot_index": 0,
        "slot_kind": null,
        "item": {
          "slug": "novice_blade",
          "tier": 1,
          "cooldown": 1.0,
          "damage": 75.0,
          "crit_percent": 0.0
        }
      }
    ]
  },
  "opponent": {
    "start_hp": 50,
    "end_hp": -25,
    "end_shield": 0,
    "slots": []
  }
}"#;

fn run<const N: usize>(args: [&str; N]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn benchmark_example() {
    assert_eq!(run(["combat", "42"]), "hits=20 damage=270 dps=27.00\n");
}

#[test]
fn shop_example() {
    assert_eq!(
        run(["shop", "3"]),
        "common=54% rare=35% epic=10% legendary=1%\n"
    );
}

#[test]
fn replay_matches_exact_overkill_fixture() {
    let fixture = TempFixture::new("exact_overkill", EXACT_OVERKILL_FIXTURE_JSON);
    let out = run(["replay", fixture.as_str()]);
    assert!(out.starts_with("OK "), "{out}");
    assert!(out.contains("o_hp=Observed(-25.0)"), "{out}");
}

#[test]
fn replay_fails_loudly_on_invalid_oaken_data_dir() {
    let fixture = TempFixture::new("bad_env", EXACT_OVERKILL_FIXTURE_JSON);
    let output = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
        .env("OAKEN_DATA_DIR", "/nonexistent/catalog-data-dir")
        .args(["replay", fixture.as_str()])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("OAKEN_DATA_DIR"), "{stderr}");
}

#[test]
fn replay_averages_over_seeds_next_to_the_recorded_result() {
    let fixture = TempFixture::new("seeds", SEED_FIXTURE_JSON);
    let args = [
        "replay",
        fixture.as_str(),
        "--seeds",
        "5",
        "--start-seed",
        "3",
    ];
    let report = run(args);
    assert_eq!(report, run(args));
    assert!(report.starts_with("fights=5 start_seed=3\n"), "{report}");
    let recorded = |name: &str| {
        let line = report.lines().find(|line| line.starts_with(name)).unwrap();
        line.split_whitespace().last().unwrap().to_owned()
    };
    assert_eq!(recorded("opponent_win_%"), "100.00");
    assert_eq!(recorded("player_hp"), "0.00");
    assert_eq!(recorded("opponent_hp"), "173.00");
    assert_eq!(recorded("player_dps"), "-");
    assert_eq!(recorded("seconds"), "21.60");
}

#[test]
fn replay_rejects_invalid_seed_counts() {
    let fixture = TempFixture::new("invalid_seeds", SEED_FIXTURE_JSON);
    for value in ["0", "-1", "many"] {
        let output = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
            .args(["replay", fixture.as_str(), "--seeds", value])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{value}");
    }
}

#[test]
fn listed_quirks_can_be_turned_off() {
    let fixture = TempFixture::new("quirks", SEED_FIXTURE_JSON);
    let list = run(["--list-quirks"]);
    assert_eq!(list, run(["replay", "--list-quirks"]));
    let slugs: Vec<&str> = list
        .lines()
        .filter(|line| !line.starts_with(' '))
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    assert!(slugs.contains(&"projectile_speed_ignores_2x"));
    assert!(slugs.contains(&"timers_truncate_to_frames"));
    assert!(slugs.contains(&"first_burn_interval_uses_opponent_staff"));
    for slug in slugs {
        run([
            "replay",
            fixture.as_str(),
            "--seeds",
            "2",
            "--without-quirk",
            slug,
        ]);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
        .args(["replay", fixture.as_str(), "--without-quirk", "unknown"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
}

fn check_run(args: &[&str]) -> (Output, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
        .arg("check-run")
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let stderr = String::from_utf8(output.stderr.clone()).unwrap();
    (output, stdout, stderr)
}

#[test]
fn check_run_reports_completeness_and_fight_links() {
    let dir = std::env::temp_dir().join(format!("oakentower_cli_run_{}", std::process::id()));
    let fights = dir.join("fights");
    fs::create_dir_all(&fights).unwrap();
    let fixture = TempFixture::new("linked_fight", EXACT_OVERKILL_FIXTURE_JSON);
    let observation = FightObservation::from_path(&fixture.0).unwrap();
    let mut fight = observation_to_fight_record(&observation, None).unwrap();
    fight.header.match_id = "fight-1".to_owned();

    let steps = [
        RunAction::Fight {
            fight: FightReference::from_fight(&fight).unwrap(),
        },
        RunAction::Gap {
            reason: "lost_input".to_owned(),
            details: String::new(),
        },
    ];
    let record = RunRecord {
        header: BuildHeader {
            game_version: fight.header.game_version.clone(),
            build_digest: [0; 32],
            capture_source: CaptureSource::Synthetic,
            captured_at_unix_ms: 0,
            match_id: "run-1".to_owned(),
            notes: String::new(),
        },
        start: RunStart {
            cohort: Observed::Observed("standard".to_owned()),
            ..RunStart::default()
        },
        days: vec![RunDay {
            day: 1,
            steps: steps.into_iter().map(RunStep::new).collect(),
            ..RunDay::default()
        }],
        outcome: RunOutcome {
            result: Observed::Observed(RunResult::Defeat),
            final_day: Observed::Observed(1),
            ..RunOutcome::default()
        },
    };
    let run_path = dir.join("run.otrr");
    write_to_path(&record, &run_path).unwrap();
    let (run_arg, fights_arg) = (run_path.to_str().unwrap(), fights.to_str().unwrap());

    let (output, plain, _) = check_run(&[run_arg]);
    assert!(output.status.success());
    assert_eq!(plain.lines().count(), 1, "{plain}");
    assert!(
        plain.ends_with("days=1, steps=2, fights=1, result=Defeat)\n"),
        "{plain}"
    );

    let (output, stdout, _) = check_run(&["--report", run_arg]);
    assert!(output.status.success());
    assert!(stdout.starts_with(&plain), "{stdout}");
    assert!(
        stdout.contains("REPORT complete=false cohort=standard gaps=1 transitions=0\n"),
        "{stdout}"
    );
    assert!(stdout.contains("GAP lost_input: 1\n"), "{stdout}");

    let (output, stdout, stderr) = check_run(&[run_arg, "--fights-dir", fights_arg]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stdout.contains("FIGHTS matched=0 missing=1 mismatched=0 unavailable=0\n"),
        "{stdout}"
    );
    assert_eq!(stderr, "MISSING fight-1\n");

    let fight_path = fights.join("fight-1.otfr");
    write_to_path(&fight, &fight_path).unwrap();
    let (output, stdout, stderr) = check_run(&[run_arg, "--fights-dir", fights_arg]);
    assert!(output.status.success(), "{stderr}");
    assert!(stdout.contains("FIGHTS matched=1 missing=0"), "{stdout}");

    fight.header.notes = "changed".to_owned();
    write_to_path(&fight, &fight_path).unwrap();
    let (output, _, stderr) = check_run(&[run_arg, "--fights-dir", fights_arg]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr.starts_with("MISMATCH fight-1: otfr_crc32"),
        "{stderr}"
    );

    for args in [
        &[][..],
        &[run_arg, "--fights-dir"],
        &[run_arg, "--unknown"],
        &[run_arg, run_arg],
    ] {
        assert_eq!(check_run(args).0.status.code(), Some(2), "{args:?}");
    }
    let (output, _, stderr) = check_run(&[run_arg, "--fights-dir", run_arg]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("not a directory"), "{stderr}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn strict_replay_needs_a_recorded_random_state() {
    let fixture = TempFixture::new("strict", SEED_FIXTURE_JSON);
    let output = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
        .args(["replay", fixture.as_str(), "--strict"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--strict needs an .otfr record"));
}
