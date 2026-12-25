# OakenTower Fight Record

OTFR (`.otfr`) is the binary format for comparing a recorded fight with a
simulation. The [`oakentower-records` crate](../../crates/records) provides
the generic binary record envelope (`wire`), shared board and provenance types,
and the `fight` module (`FightRecord`, codec, validator, diffing, and fallible
`ReplaySimulator` verifier).

You can verify a capture with the `oaken-rs` CLI:

```sh
cargo run -p oakentower-cli --bin oaken-rs -- replay <fight.otfr|fight.json> [--data-dir <dir>] [--tol <f64>] [--outcome-only] [--seeds <n>] [--start-seed <seed>] [--without-quirk <slug>]...
```

Raw binary `.otfr` captures are used for internal validation and are not
published in this repository. For public regression tests, see
[PvP Fixtures](./03_fixtures.md).

## Starting state

A file holds everything that determines the fight. The fields follow the build
codes of the game, so a board can be compared with a saved build.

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

| Part | Fields |
| --- | --- |
| Fight | `room_speed`, `speedup`, `day`, `encounter_kind`, `packs`, `prng` |
| Tower | `hp`, `max_hp`, `shield`, `level`, `shock_damage`, `encounters` |
| Slot | `index`, `slot_kind`, `stat`, `position` |
| Item | `slug`, `slot_index`, `tier`, `cooldown`, `base_cooldown`, `damage`, `crit_percent`, `position`, `rotation`, `granted_tags`, `stats`, `extra_tags` |

- `packs` lists the item packs of the run. The simulator does not use it yet.
- `encounters` lists the chosen encounter options with their day. Perks are
  options too, e.g. `perk4`.
- `stat` is the size of the slot bonus.
- `granted_tags` lists only the Types an item gained during the run. The others
  come from the catalog.
- `stats` holds `shield`, `heal`, `bleed`, `burn`, `poison`, `shock`, `haste`,
  `slow`, `multicast`, `lifesteal`, `charges`, `price`, `stacks` and `ranged`.
  These values exclude the slot bonus. `stacks` is the stack count an item keeps
  between fights.
- `extra_tags` holds special values without a field, such as
  `projectile_speed`. `ItemSnapshot::stat` and `set_stat` access both `stats` and
  `extra_tags`.

## Missing values

A value that was not observed is stored as `Unavailable`, never as a guess. An
observed `0` stays `0`. For missing values the simulator uses:

| Field | Replacement |
| --- | --- |
| `slot_kind` | A normal slot |
| `stat` of a slot | The bonus for the day |
| `rotation` | The default direction of the item |
| `stats` | The catalog values for the star |
| `price` | None. Midas' Goblet gains no damage |
| `stacks` | 0 |
| `level` | None. Moon Knife gains no damage at star 3 |
| `shock_damage` | 20, or 25 with Electric from day 3 onward |
| `encounters`, `granted_tags` | None |

## Versioning

The current binary `.otfr` format version is `2` (`OTFR_FORMAT_VERSION = 2`).
Version `2` removed the duplicate `format_version` field from `BuildHeader` so
the wire version lives exclusively in the binary envelope header.

Every incompatible wire change must bump `OTFR_FORMAT_VERSION`. Decoders reject
older versions with `WireError::UnsupportedVersion`, so captures from an older
format version must be re-recorded.

## Comparison

The comparison covers the starting boards, game and data revisions, random
state, speed settings, ordered per-tick observations, and final result. When a
simulation diverges from a capture, the verifier reports the differing tick
along with expected and actual values.
