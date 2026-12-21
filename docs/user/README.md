# Replay a benchmark and read shop odds

Run from the workspace root with stable Rust.

```sh
cargo run -p oakentower-cli -- combat 42
# hits=20 damage=270 dps=27.00
cargo run -p oakentower-cli -- shop 3
# common=54% rare=35% epic=10% legendary=1%
```

The combat benchmark uses a synthetic attacker and SplitMix64. It exercises
deterministic replay. Shop odds and Luck gains come from the earlier model.
Neither example establishes parity with the game.

The combat command takes an unsigned 64-bit seed. With the same revision
and seed, the result should repeat. Each hit lands after a 500 ms interval,
including the hit at 10 seconds. The DPS denominator is the full 10 seconds.

The shop command takes an integer level. Levels below 1 use level 1 odds,
and levels above 7 use level 7 odds. Percentages describe one rarity roll.
