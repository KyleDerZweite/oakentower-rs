# Architecture

The [CLI](../../apps/cli) calls the [Rust API](../../crates/oakentower).
Its package name remains `oakentower-rs`. The workspace also reserves a
[WASM adapter](../../crates/wasm). Empty modules mark boundaries only.

## One fight

[Combat](../../crates/combat) owns fight state, timing, mechanics, effects and
the result. The order of [RNG](../../crates/rng) draws affects replay.

[Model](../../crates/model) holds shared board and inventory types.
[Catalog](../../crates/catalog) reads game records for the target patch in
[GAME_VERSION](../../GAME_VERSION).

## Callers

- [OTFR](02_otfr.md) checks recorded fights against the resolver.
- [Search](../../crates/search) evaluates builds without running a full game.
- [Environment](../../crates/environment) coordinates decisions, [shop](../../crates/shop)
  actions, fights and persistent rewards. Encounters and choices can interrupt
  the daily loop. Menu and end screens belong to clients. A fight log is output,
  independent of progression.
