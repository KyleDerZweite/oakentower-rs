use std::process::Command;

const FIGHT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/fixtures/fight_13.json"
);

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
fn replay_averages_over_seeds_next_to_the_recorded_result() {
    let args = ["replay", FIGHT, "--seeds", "5", "--start-seed", "3"];
    let report = run(args);
    assert_eq!(report, run(args));
    assert!(report.starts_with("fights=5 start_seed=3\n"), "{report}");
    let recorded = |name: &str| {
        let line = report.lines().find(|line| line.starts_with(name)).unwrap();
        line.split_whitespace().last().unwrap().to_owned()
    };
    // The opponent won the recorded fight after 21.6 s with 173 HP left.
    assert_eq!(recorded("opponent_win_%"), "100.00");
    assert_eq!(recorded("player_hp"), "0.00");
    assert_eq!(recorded("opponent_hp"), "173.00");
    assert_eq!(recorded("player_dps"), "-");
    assert_eq!(recorded("seconds"), "21.60");
}

#[test]
fn replay_rejects_invalid_seed_counts() {
    for value in ["0", "-1", "many"] {
        let output = Command::new(env!("CARGO_BIN_EXE_oaken-rs"))
            .args(["replay", FIGHT, "--seeds", value])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{value}");
    }
}
