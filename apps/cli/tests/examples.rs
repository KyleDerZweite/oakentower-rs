use std::process::Command;

fn run(args: [&str; 2]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_oakentower-rs"))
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
