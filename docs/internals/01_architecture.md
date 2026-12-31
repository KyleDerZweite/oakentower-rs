# Workspace architecture

The workspace contains the `oaken-rs` [CLI](../../apps/cli) and the library
crates under `crates/`.

## Crate map

- [`oakentower-model`](../../crates/model): Shared domain types with no
  external dependencies, including `BoardSlot`, the 3x2 slot grid and arena
  coordinates, `Rotation`, `ItemDef`, `ItemStats`, `SpriteBBox`, `Team`,
  `StatusKind`, and `CLEANSE_ORDER`.
- [`oakentower-rng`](../../crates/rng): Deterministic PRNGs (`Well512` for full
  combat simulation and `Seeded` SplitMix64 for the standalone benchmark) plus
  game draw helpers.
- [`oakentower-catalog`](../../crates/catalog): Loads static game records from
  `GAME_VERSION` and `data/` via `Catalog::load` or `Catalog::load_default`,
  and parses typed views (`TypedItemCatalog`, `TypedSlotCatalog`,
  `TypedPackCatalog`, `TypedPerkCatalog`, `TypedEncounterCatalog`,
  `TypedPresentCatalog`, `TypedChestCatalog`, `TypedShopPools`,
  `TypedLuckyShops`) with `CatalogError`.
- [`oakentower-records`](../../crates/records): Format-agnostic binary record
  envelope, shared board/provenance snapshots, validation/diff primitives,
  binary `.otfr` [Fight Record](02_otfr.md) (`FightRecord`), binary `.otrr`
  [Run Record](07_otrr.md) (`RunRecord`), and JSON
  [Fight Observation](03_fixtures.md) (`FightObservation`) parsing. Depends
  only on `oakentower-model` (plus `serde`/`serde_json`), never on
  `oakentower-catalog` or `oakentower-combat`.
- [`oakentower-combat`](../../crates/combat): Full WELL512 frame-based combat
  simulator covering item activations, calibrated projectile flight, status
  effects, abilities, perks, slots, [game quirks](04_quirks.md), per-source
  damage accounting, multi-seed averaging (`simulate_seeds`), and `.otfr` /
  JSON [fixture](03_fixtures.md) replay. Also provides the independent
  SplitMix64 synthetic benchmark.
- [`oakentower-search`](../../crates/search): Two-stage exhaustive placement
  optimizer that scores layouts by [simulated damage or wins](../user/02_placement.md)
  using `CombatEngine` and `CombatSummary`. It has no filesystem or threading
  dependencies and compiles to `wasm32-unknown-unknown`.
- [`oakentower-shop`](../../crates/shop): Creates and rerolls
  [shops, Lucky Shops and the potion shop](08_shop.md) from a random state, with
  prices and freezing.
- [`oakentower-environment`](../../crates/environment): State and
  [rules of a run](10_run.md) outside of shop offers, reward rolls and fights:
  economy, day order, encounters, perks, potions and slots. Also exposes the
  standalone `Progress` economy calculator and the `economy` formulas for a loop
  that does not use `Run`. Takes the catalog as an argument and has no filesystem access.
- [`oakentower-rewards`](../../crates/rewards): Openings of
  [presents and chests](09_rewards.md) and item merges outside of fights. Takes
  the run's shop pools as an input.
- [`oakentower-run`](../../crates/run): Steps a [whole run](11_run_loop.md)
  through encounters, shops, rewards and fights with one action type and one
  random stream. Builds the fight from the run state and applies its gains.
- [`oakentower-build`](../../crates/build): Reads and writes the
  [build codes](13_build_codes.md) that players copy from the game and converts
  them to the board of a fight. Has no filesystem access and drops the player's
  profile.
- [`oakentower-api`](../../crates/api): Stable [JSON contract](12_api.md) for
  websites and bots with standalone shop, loot, health, progression, fight, placement,
  encounter and build code modules, a run on top of `oakentower-run`, saved states, exact
  chances, batches and all static rules.
- [`oakentower-wasm`](../../crates/wasm): [JavaScript bindings](14_wasm.md) of the API
  for `wasm32-unknown-unknown`, and of the record decoders and validators in
  `oakentower-records`. Has no logic of its own.
- [`oakentower-cli`](../../apps/cli): The `oaken-rs` binary. It calls the API for
  `oaken-rs optimize`, `oaken-rs build-code`, `oaken-rs fight` and
  `oaken-rs api <endpoint>`, and the crates for `oaken-rs combat <seed>`, `oaken-rs shop <level>`,
  `oaken-rs replay <fight.otfr|fight.json>`,
  `oaken-rs check-run <run.otrr> [--fights-dir <dir>] [--report]`, `oaken-rs bundle <out.json>`,
  `oaken-rs rules <out.json>`, and `oaken-rs --list-quirks`.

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
