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

Every tower numbers its slots the same way, for the player and the opponent:

| | Left | Right |
| --- | --- | --- |
| Top | 0 | 1 |
| Middle | 2 | 3 |
| Bottom | 4 | 5 |

No other numbering exists. The simulator, validator and fixture schema reject
any other index.

Copies of an item act from the lowest `instance_id` to the highest, so give the
oldest copy the lowest ID.

## Optional stats

Some abilities depend on stats without a field of their own. They are stored in
`extra_tags`, and files without them stay valid.

| Tag | Meaning | Without it |
| --- | --- | --- |
| `buy_price` | Purchase price of the item | Midas' Goblet gains no damage |
| `level` | Level of the tower | Moon Knife gains no damage at star 3 |
| `stone_stacks` | Whetstone stacks kept from earlier fights | 0 |
| `shock_damage` | Total damage of each Shock trigger the side causes | 20, or 25 with Electric from day 3 onward |

`level` and `shock_damage` belong to the tower and are stored on each of its
items. Use `BoardSnapshot::set_level` and `set_shock_damage`.

## Comparison

The comparison covers the starting boards, game and data revisions, random
state, speed settings, ordered per-tick observations, and final result. When a
simulation diverges from a capture, the verifier reports the differing tick
along with expected and actual values.
