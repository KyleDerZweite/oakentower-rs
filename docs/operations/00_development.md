# Development and verification

Install stable Rust with rustfmt and Clippy. Run from the workspace root.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
python3 scripts/validate.py
rustup target add wasm32-unknown-unknown
cargo build --workspace --locked --lib --target wasm32-unknown-unknown
```

[CI](../../.github/workflows/ci.yml) runs the same checks in two jobs, `lint` and
`test`. The `test` job uses [cargo-nextest](https://nexte.st), which runs all test
binaries in parallel, then runs the doc tests with `cargo test --doc`. Its job
summary lists the slowest tests. With nextest installed, run the same locally:

```sh
cargo nextest run --workspace --locked
cargo test --workspace --locked --doc
```

The `test` profile optimizes only `oakentower-combat` and keeps debug assertions
and overflow checks on. Test builds have line numbers in backtraces but no
variables for a debugger. Set `CARGO_PROFILE_TEST_DEBUG=full` to get them.

For a replay regression, record the revision, seed and first differing hit.
Check RNG draws before changing expected damage. Re-run the
[CLI examples](../user/00_cli.md) and fixture tests in
[`crates/combat/tests/fixtures.rs`](../../crates/combat/tests/fixtures.rs)
(against [`data/fixtures/`](../../data/fixtures/)).

## Fight speed

After a change to `oakentower-combat` that should only affect speed, compare this
[benchmark](../../crates/combat/examples/fight_speed.rs) before and after:

```sh
cargo run --release -p oakentower-combat --example fight_speed
```

Three more examples measure recorded fights
([`fixture_speed`](../../crates/combat/examples/fixture_speed.rs)), the placement search
([`search_speed`](../../crates/search/examples/search_speed.rs)) and whole runs
([`run_speed`](../../crates/run/examples/run_speed.rs)). `fixture_speed digest 5` prints a digest of
every fixture with five seeds.

`fight_speed` prints fights per second on one core and a digest of all events, tick samples and
totals. The digest must not change. The benchmarked fights record no events and skip
ticks on which nothing happens.
[`quiet_ticks.rs`](../../crates/combat/tests/quiet_ticks.rs) compares their state with
that of a fight that runs every tick. A new timer, or an ability that acts between casts,
must also be added to
[`timeline/quiet.rs`](../../crates/combat/src/timeline/quiet.rs) or `acts_every_turn`.

## Catalog records

Edit `data.json` directly under `data/`. After catalog changes, run the
catalog scripts (Python 3 only) from the repository root:

```sh
python3 scripts/sync_collections.py
python3 scripts/gallery.py
python3 scripts/validate.py
```

If Rust is installed, also run `cargo test --workspace --locked` to verify
catalog loader assertions and fixture replays; otherwise report it as skipped
in the PR and rely on CI.

Review each updated gallery in `data/<collection>/README.md`. For
`data/build-codes/*.json`, run `python3 scripts/format_json.py` (2-space
indent, LF, trailing newline). Never run formatters over `data/locales/`.

Check affected chest candidates and present rewards when an item's rarity,
class or ID changes. Preserve reward pool order and duplicates, keep one
reward per line for readable diffs, and keep unresolved reward identities
together in `candidate_ids`. Keep each entry's local `README.md` and
`sprite.webp` consistent with its record, and verify asset rights before
adding artwork.
