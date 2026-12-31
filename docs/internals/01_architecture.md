# Workspace architecture

Each crate describes its own purpose and entry points in `src/lib.rs`. Read them with
`cargo doc --workspace --no-deps --open`. This page covers only what spans several crates.

## Layers

A crate may depend on the layers above it, never on one below.

1. `oakentower-model` and `oakentower-rng`: shared types and random streams.
2. `oakentower-catalog` and `oakentower-records`: game data and record formats. Neither
   knows the simulators, and `oakentower-records` does not depend on the catalog.
3. `oakentower-combat`, `oakentower-shop` and `oakentower-rewards`: the rules of a fight,
   a shop and an opened chest or present.
4. `oakentower-environment`, `oakentower-search` and `oakentower-build`: the state of a
   run, the placement optimizer and the build codes.
5. `oakentower-api`: the stable [JSON contract](12_api.md) for websites and bots.
6. `oakentower-wasm` and the [`oaken-rs` CLI](../../apps/cli): bindings and commands.

No crate plays a whole run. The shop, fight, rewards and run state are separate, and a
caller joins them.

Library crates take the catalog as an argument. Only `oakentower-catalog` loads it from
`GAME_VERSION` and `data/`. `oakentower-search` uses neither files nor threads, so it
also compiles for WASM.

## Simulation boundaries

A standalone fight takes two boards and an explicit WELL512 random state. The
order of RNG draws matters even when probabilities stay the same. Replaying a
recorded fight requires enough timing information to distinguish activation,
projectile arrival, and damage, because a final damage total alone cannot
identify the first divergence.

Both `.otfr` replay and `oakentower-search` run the same `CombatEngine`
resolver. Search reads per-item damage and permanent stat gains from
`CombatSummary` and applies permanent gains with `PermanentGain::apply` when
estimating carry-over value.
