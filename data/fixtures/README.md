# PvP Fixtures

Public JSON PvP fixtures live in this directory and conform to
[`fixture.schema.json`](../schema/fixture.schema.json).

Every `.json` fixture in this directory is pinned to [`GAME_VERSION`](../../GAME_VERSION)
(using the canonical leading-`v` spelling in `meta.game_version`). When
updating to a new game patch, remove outdated fixtures and replace them with
newly recorded, verified fixtures for the new version before merging.

See [`docs/internals/03_fixtures.md`](../../docs/internals/03_fixtures.md) for
field definitions and how fixtures are verified by
[`crates/combat/tests/fixtures.rs`](../../crates/combat/tests/fixtures.rs).

This directory is currently empty while clean fixtures with exact end-HP
(including negative overkill) and catalog slot kinds are collected from game
captures.
