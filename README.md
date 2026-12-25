<p align="center">
  <img src="icon.png" width="144" alt="oakentower-rs logo" />
</p>

<h1 align="center">oakentower-rs</h1>

<p align="center">A Rust simulator for <a href="https://store.steampowered.com/app/3400960/Oaken_Tower/">Oaken Tower</a> combat and shop mechanics.</p>

<p align="center">
  <a href="https://store.steampowered.com/app/3400960/Oaken_Tower/"><strong>Oaken Tower on Steam</strong></a> ·
  <a href="https://github.com/KyleDerZweite/oakentower-rs/issues/1"><strong>Roadmap</strong></a> ·
  <a href="docs/user/00_cli.md">CLI</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="LICENSE">AGPL v3</a>
</p>

## Current status

**Active development.** You can run a repeatable damage benchmark, inspect shop
rarity odds, load item stats from a local catalog, and replay recorded fights
from binary `.otfr` captures using the `oaken-rs` CLI.

Public PvP fixtures live under [`data/fixtures/`](data/fixtures/)
(`fight_01.json`..`fight_31.json`) with their JSON Schema at
[`data/schema/fixture.schema.json`](data/schema/fixture.schema.json),
verified by [`crates/combat/tests/fixtures.rs`](crates/combat/tests/fixtures.rs).
Raw binary `.otfr` captures are used for internal validation and are not
published in this repository.

## Try it

With stable Rust installed, run these commands from the workspace root.
The benchmark and shop examples work without game files or a catalog.

```sh
cargo run -p oakentower-cli --bin oaken-rs -- combat 42
# hits=20 damage=270 dps=27.00

cargo run -p oakentower-cli --bin oaken-rs -- shop 3
# common=54% rare=35% epic=10% legendary=1%

cargo run -p oakentower-cli --bin oaken-rs -- replay <fight.otfr|fight.json> [--data-dir <dir>] [--tol <f64>] [--outcome-only] [--seeds <n>] [--start-seed <seed>] [--without-quirk <slug>]...
```

See the [CLI guide](docs/user/00_cli.md) for what the numbers and flags mean.

## Game data

The Rust API reads static records from [oakentower-data](https://github.com/KyleDerZweite/oakentower-data)
pinned in [`data.lock`](data.lock) (fetched via `bash scripts/fetch-data.sh` into `data/.local/`)
matching [GAME_VERSION](GAME_VERSION). See [Load item stats](docs/user/01_catalog.md).

## Acknowledgements

Huge thanks to **Bocary** and for creating [Oaken Tower](https://store.steampowered.com/app/3400960/Oaken_Tower/).

`oakentower-rs` is an independent community project built around publicly
observable gameplay behavior and community-curated data, it does not contain
proprietary game assets or reverse-engineered game code. If the developers ever
prefer that this project be taken down or restricted, we will of course respect
that request promptly (and we would be equally excited to see official simulation tooling in the future).
