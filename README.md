<p align="center">
  <img src="icon.png" width="144" alt="oakentower-rs logo" />
</p>

<h1 align="center">oakentower-rs</h1>

<p align="center">A Rust simulator for Oaken Tower combat and shop mechanics.</p>

<p align="center">
  <a href="https://github.com/KyleDerZweite/oakentower-rs/issues/1"><strong>Roadmap</strong></a> ·
  <a href="docs/user/00_cli.md">CLI</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="LICENSE">AGPL v3</a>
</p>

## Current status

**Early development.** You can run a repeatable damage benchmark, inspect shop
rarity odds and load item stats from a local catalog. The benchmark uses one
synthetic attacker. It cannot predict the outcome of an in-game fight.

The next milestone is to replay one recorded fight and identify the first
event where the simulation differs from the game. Full board simulation,
build search and browser bindings are still ahead.

## Try it

With stable Rust installed, run these commands from the workspace root.
Both examples work without game files or a catalog.

```sh
cargo run -p oakentower-cli -- combat 42
# hits=20 damage=270 dps=27.00

cargo run -p oakentower-cli -- shop 3
# common=54% rare=35% epic=10% legendary=1%
```

See the [CLI guide](docs/user/00_cli.md) for what the numbers mean.

## Game data

The Rust API reads static records from a local [oakentower-data](https://github.com/KyleDerZweite/oakentower-data)
checkout matching [GAME_VERSION](GAME_VERSION). See [Load item stats](docs/user/01_catalog.md).
