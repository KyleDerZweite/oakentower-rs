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

## Accuracy totals

[accuracy.json](accuracy.json) counts how many of these fights the simulator reproduces.
It is built by hand and committed. Anyone can check it: the same commit gives the same
file on every run. Run this from the repository root:

```sh
OAKEN_DATA_DIR="$PWD" cargo run --locked --release -p oakentower-combat --example accuracy -- --totals > accuracy.new.json && mv accuracy.new.json data/fixtures/accuracy.json
git diff data/fixtures/accuracy.json
```

It uses every available core and needs about 35 minutes of CPU time for 3,654 fights,
so about four minutes on ten cores.

Rebuild the file after a change to fixtures, combat rules or catalog data and commit it with
that change. [How the score works](../../docs/internals/03_fixtures.md#accuracy-across-recordings)
