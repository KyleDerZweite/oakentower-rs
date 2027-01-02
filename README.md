<p align="center">
  <img src="icon.png" width="144" alt="oakentower-rs logo" />
</p>

<h1 align="center">oakentower-rs</h1>

<p align="center">A Rust simulator for <a href="https://store.steampowered.com/app/3400960/Oaken_Tower/">Oaken Tower</a> combat, placement, shop, and run mechanics.</p>

<p align="center">
  <a href="https://store.steampowered.com/app/3400960/Oaken_Tower/"><strong>Oaken Tower on Steam</strong></a> ·
  <a href="https://github.com/KyleDerZweite/oakentower-rs/issues/1"><strong>Roadmap</strong></a> ·
  <a href="docs/user/00_cli.md">CLI</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="LICENSE">AGPL v3</a>
</p>

## Current status

**Active development.** The workspace covers frame-level combat simulation (`combat`),
placement optimization (`search`), shop and economy (`shop`), chest and present
rewards (`rewards`), daily encounters and blessings (`environment`), binary `.otfr`
and `.otrr` records (`records`), game build codes (`build`), a stable JSON contract
(`api`), and WebAssembly bindings (`wasm`).

The `oaken-rs` CLI provides `optimize`, `build-code`, `fight`, `api`, `replay`,
`check-run`, `shop`, `catalog`, `bundle`, and `rules`.

Public PvP and Oak fixtures live under [`data/fixtures/`](data/fixtures/) with their
JSON Schema at [`data/schema/fixture.schema.json`](data/schema/fixture.schema.json),
verified by [`crates/combat/tests/fixtures.rs`](crates/combat/tests/fixtures.rs).
The [fixture README](data/fixtures/README.md#coverage-set) describes which recorded
fights are included.
Raw binary `.otfr` captures are used for internal validation and are not
published in this repository.

## Try it

With stable Rust installed, run these commands from the workspace root (or use a
pre-built `oaken-rs` release binary, which embeds the catalog):

```sh
cargo run --release -p oakentower-cli --bin oaken-rs -- optimize '<build-code>'

cargo run -p oakentower-cli --bin oaken-rs -- fight '<player-code>' --oak

cargo run -p oakentower-cli --bin oaken-rs -- build-code decode '<build-code>'

cargo run -p oakentower-cli --bin oaken-rs -- api --list

cargo run -p oakentower-cli --bin oaken-rs -- shop 3
# common=54% rare=35% epic=10% legendary=1%

cargo run -p oakentower-cli --bin oaken-rs -- replay <fight.otfr|fight.json> [--data-dir <dir>] [--tol <f64>] [--strict] [--outcome-only] [--seeds <n>] [--start-seed <seed>] [--without-quirk <slug>]...

cargo run -p oakentower-cli --bin oaken-rs -- check-run <run.otrr> [--fights-dir <dir>] [--report]
```

Use `catalog`, `bundle`, and `rules` to inspect or export static catalog data and
simulator rules. See the [CLI guide](docs/user/00_cli.md) for all commands, flags,
and output formats.

## Game data

Static game records, fixtures, locales, and sprites live directly under
[`data/`](data/) matching [`GAME_VERSION`](GAME_VERSION), with patch history in
[`PATCH-NOTES.md`](PATCH-NOTES.md). `GAME_VERSION` records the game version
currently maintained by this repository (simulator, catalog, and fixtures), not
necessarily the latest live release of Oaken Tower. See
[Load item stats](docs/user/01_catalog.md).

## Licensing

- **Code:** Licensed under [AGPL-3.0-only](LICENSE).
- **Catalog and assets (`data/`):** Original catalog contributions are licensed
  under [CC BY-NC 4.0](data/LICENSE). Bocary assets and game data (including
  sprites and localized game text) are outside the CC BY-NC 4.0 grant and
  remain the property of Bocary.

## Acknowledgements

Huge thanks to **Bocary** for creating [Oaken Tower](https://store.steampowered.com/app/3400960/Oaken_Tower/).

`oakentower-rs` is an independent community project built around publicly
observable gameplay behavior and community-curated data. If the developers ever
prefer that this project be taken down or restricted, we will of course respect
that request promptly (and we would be equally excited to see official simulation tooling in the future).
