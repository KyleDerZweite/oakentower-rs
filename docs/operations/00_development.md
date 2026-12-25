# Development and verification

Install stable Rust with rustfmt and Clippy. Run from the workspace root.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/validate.py
rustup target add wasm32-unknown-unknown
cargo build --workspace --locked --lib --target wasm32-unknown-unknown
```

For a replay regression, record the revision, seed and first differing hit.
Check RNG draws before changing expected damage. Re-run the
[CLI examples](../user/00_cli.md) and fixture tests in
[`crates/combat/tests/fixtures.rs`](../../crates/combat/tests/fixtures.rs)
(against [`data/fixtures/`](../../data/fixtures/)).
