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
