<p align="center"><img src="icon.png" width="144" alt="" /></p>
<h1 align="center">oakentower-rs</h1>
<p align="center">Shop and combat simulation in Rust</p>
<p align="center"><a href="LICENSE">AGPL v3</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="docs/README.md">Docs</a></p>

A pure Rust simulator for Oakentower with a WebAssembly target. The DPS finder will compare builds using deterministic evaluation and search algorithms such as Monte Carlo tree search (MCTS), without trained models.

Static game records come from [oakentower-data](https://github.com/KyleDerZweite/oakentower-data). Pass its checkout root to `oakentower_rs::catalog::Catalog::load`.

## Try it

Run from the workspace root with stable Rust.

```sh
cargo run -p oakentower-cli -- combat 42
# hits=20 damage=270 dps=27.00
cargo run -p oakentower-cli -- shop 3
# common=54% rare=35% epic=10% legendary=1%
```

The combat benchmark uses a synthetic attacker and SplitMix64. It exercises
deterministic replay.
Neither example establishes parity with the game.

## License

[GNU AGPL v3](LICENSE) (AGPL-3.0-only).
