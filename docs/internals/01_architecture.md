# Workspace architecture

The [CLI](../../apps/cli) calls the [Rust API](../../crates/oakentower).
Its Cargo package is `oakentower-rs` and its Rust import is `oakentower_rs`.

## Available today

- [Combat](../../crates/combat) simulates one periodic attacker. The benchmark
  passes a seeded SplitMix64 stream from [RNG](../../crates/rng). The
  `simulate_with_hits` callback exposes the time, draw, crit and damage of each hit.
- [Shop](../../crates/shop) provides rarity odds and scheduled Luck gains.
- [Catalog](../../crates/catalog) reads local records for [GAME_VERSION](../../GAME_VERSION).
  Neither CLI example loads them.

## Experimental combat mechanics

The Rust modules expose WELL512 state and draws, alarm timing, projectile
motion and damage calculations. The [projectile tests](../../crates/combat/tests/projectiles.rs)
use supplied positions and collision bounds. Their results describe the
current model. Exact game timing and collision behavior remain unverified.
The CLI benchmark still uses SplitMix64.

## Intended boundaries

A standalone fight takes two boards and an explicit random state. The order
of RNG draws matters even when probabilities stay the same. A replay needs
enough timing information to distinguish activation, projectile arrival and
damage. A final damage total alone cannot identify the first divergence.

The remaining crates are scaffolding. [Model](../../crates/model) will share
board types. [OTFR](02_otfr.md) and [search](../../crates/search) will use
the same resolver. [Environment](../../crates/environment) will handle
decisions and progression between fights. The [WASM adapter](../../crates/wasm)
has no browser API yet.
