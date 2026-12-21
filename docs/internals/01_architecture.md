# Architecture

The [CLI](../../apps/cli) calls the [Rust API](../../crates/oakentower).
Its package name remains `oakentower-rs`. The workspace also reserves a
[WASM adapter](../../crates/wasm). Empty modules mark boundaries only.

## One fight

[Combat](../../crates/combat) owns fight state, timing, mechanics, effects and
the result. Supply the [random stream](../../crates/rng) explicitly. Changing
draw order can change a replay even when probabilities stay equal. Tracing
must never consume draws. A single fight needs no shop or run session.

[Model](../../crates/model) holds shared board and inventory types.
[Catalog](../../crates/catalog) consumes [oakentower-data](https://github.com/KyleDerZweite/oakentower-data).
[GAME_VERSION](../../GAME_VERSION) names the target patch. Preserve the exact
input tag because data corrections such as `-r2` can share a patch.

## Callers

- [OTFR](02_otfr.md) checks recorded fights against the resolver.
- [Search](../../crates/search) evaluates builds without running a full game.
- [Environment](../../crates/environment) coordinates decisions, [shop](../../crates/shop)
  actions, fights and persistent rewards. Encounters and choices can interrupt
  the daily loop. Menu and end screens belong to clients. A fight log is output,
  independent of progression.
