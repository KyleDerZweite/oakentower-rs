# OakenTower Fight Record

OTFR (`.otfr`) is the binary format for comparing a recorded fight with a
simulation. The [`oakentower-otfr` crate](../../crates/otfr) provides the
binary `.otfr` format types, codec, and replay verifier.

You can verify a capture with the `oaken-rs` CLI:

```sh
cargo run -p oakentower-cli --bin oaken-rs -- replay <fight.otfr|fight.json> [--data-dir <dir>] [--tol <f64>] [--outcome-only] [--seeds <n>] [--start-seed <seed>] [--without-quirk <slug>]...
```

Raw binary `.otfr` captures are used for internal validation and are not
published in this repository. For public regression tests, see
[PvP Fixtures](./03_fixtures.md).

An item's facing is stored in its `extra_tags` under `rotation` as quarter
turns clockwise from up (`0` to `3`). Files without the tag stay valid and use
the item's default direction. Use `ItemSnapshot::rotation` and `set_rotation`.

The comparison covers the starting boards, game and data revisions, random
state, speed settings, ordered per-tick observations, and final result. When a
simulation diverges from a capture, the verifier reports the differing tick
along with expected and actual values.
