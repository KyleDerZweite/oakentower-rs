<p align="center"><img src="icon.png" width="144" alt="" /></p>
<h1 align="center">oakentower-rs</h1>
<p align="center">Shop and combat simulation in Rust</p>
<p align="center"><a href="LICENSE">AGPL v3</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="CLA.md">Contributor agreement</a></p>

A pure Rust simulator for Oakentower with a WebAssembly target. The DPS finder will compare builds using deterministic evaluation and search algorithms such as Monte Carlo tree search (MCTS), without trained models.

## Try it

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

## Workspace

The [CLI](crates/cli) consumes the [public Rust API](src/lib.rs).
[Combat](crates/combat) accepts an explicit [random stream](crates/rng).
[Shop rules](crates/shop) are independent of combat and I/O.
The library builds for WebAssembly. Browser bindings are still pending.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
rustup target add wasm32-unknown-unknown
cargo build --locked --lib --target wasm32-unknown-unknown
```

## License

[GNU AGPL v3](LICENSE) (AGPL-3.0-only).

## Contributions

The maintainer may relicense accepted contributions. See the [one-time CLA](CLA.md)
and [contributor labels](CONTRIBUTING.md#contributor-labels).
