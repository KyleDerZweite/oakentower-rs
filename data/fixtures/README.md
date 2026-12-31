# Combat Fixtures

PvP fixtures live in [combat/](combat/) and Oak fixtures in [oak/](oak/).
Both use
[`fixture.schema.json`](../schema/fixture.schema.json).

Every `.json` fixture in these directories is pinned to [`GAME_VERSION`](../../GAME_VERSION)
(using the canonical leading-`v` spelling in `meta.game_version`). When
updating to a new game patch, remove outdated fixtures and replace them with
newly recorded, verified fixtures for the new version before merging.

See [`docs/internals/03_fixtures.md`](../../docs/internals/03_fixtures.md) for
field definitions and how fixtures are verified by
[`crates/combat/tests/fixtures.rs`](../../crates/combat/tests/fixtures.rs).

## Coverage set

`combat/` holds a part of the recorded fights, so that the tests stay fast:

- every fight without randomness, because its result must match exactly
- at least two fights, if there are two, for each item with each star level, each item in each
  slot kind, and each pair of game speed and frame rate
- every fight with a `known_difference` marker
- every fight that a test names or whose tower matches a copied build code

These are 1,951 of 4,494 PvP fights. `oak/` is complete. Files keep their numbers, so gaps are
normal. The full set is in the Git history at commit `d2f692f`.

## Accuracy totals

[accuracy.json](accuracy.json) counts how many recorded fights the simulator reproduces.
It covers the full set, not only the files in `combat/`. A smaller selection would change the
score without any change to the simulator.

It is built by hand and committed. Anyone can check it: the same commit gives the same
file on every run. Commit new and changed fixtures first, because these
commands discard uncommitted work in `combat/`. Then run this from the repository root:

```sh
git archive d2f692f data/fixtures/combat | tar -x
git checkout -- data/fixtures/combat
OAKEN_DATA_DIR="$PWD" cargo run --locked --release -p oakentower-combat --example accuracy -- --totals > accuracy.new.json && mv accuracy.new.json data/fixtures/accuracy.json
git clean -fdq data/fixtures/combat
git diff data/fixtures/accuracy.json
```

It uses every available core and needs about three hours of CPU time.

For faster repeat runs when only fixtures change, pass an optional local cache file:

```sh
OAKEN_DATA_DIR="$PWD" cargo run --locked --release -p oakentower-combat --example accuracy -- --totals --cache target/accuracy-cache.json > accuracy.new.json && mv accuracy.new.json data/fixtures/accuracy.json
```

The cache stores a fingerprint of the compiled `accuracy` binary and all files under
`data/` (excluding `data/fixtures/`), plus per-fixture hashes and outcome buckets. Any
simulator or catalog change automatically invalidates the cache and triggers a full run;
unchanged fixtures are reused.

Rebuild the file after a change to fixtures, combat rules or catalog data and commit it with
that change. [How the score works](../../docs/internals/03_fixtures.md#accuracy-across-recordings)
