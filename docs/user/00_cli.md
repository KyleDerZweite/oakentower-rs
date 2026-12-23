# Run the CLI

Use stable Rust from the workspace root. The CLI binary is `oaken-rs`
(`cargo run -p oakentower-cli --bin oaken-rs -- ...`). The `combat` and `shop`
subcommands do not need a game installation.

## Replay the benchmark

```sh
cargo run -p oakentower-cli --bin oaken-rs -- combat 42
# hits=20 damage=270 dps=27.00
```

The argument is an unsigned 64-bit seed. One synthetic attacker deals 10 damage
every 500 ms with a 25% chance of double damage. The first hit lands at 500 ms
and the last at 10 seconds. With seed 42, seven of the 20 hits are critical.
Dividing 270 damage by the full 10 seconds gives 27 DPS.

The same seed and simulator revision reproduce the same sequence. This
benchmark does not accept a board or an in-game replay.

## Check shop odds

```sh
cargo run -p oakentower-cli --bin oaken-rs -- shop 3
# common=54% rare=35% epic=10% legendary=1%
```

The argument is a signed 32-bit shop level. Values below 1 use level 1 odds
and values above 7 use level 7 odds. Each percentage describes one rarity
roll. The command does not select an item or apply lucky rerolls.

## Replay a fight record

```sh
cargo run -p oakentower-cli --bin oaken-rs -- replay <file.otfr> [--data-dir <dir>] [--tol <f64>] [--outcome-only]
```

Replays a binary [`.otfr` fight record](../internals/02_otfr.md) against the
combat simulator and reports any differences:

- `--data-dir <dir>`: Path to a local `oakentower-data` checkout for loading
  item metadata.
- `--tol <f64>`: Floating-point comparison tolerance.
- `--outcome-only`: Compare only the final outcome instead of per-tick events.

Raw binary `.otfr` captures are used for internal validation and are not
published in this repository.
