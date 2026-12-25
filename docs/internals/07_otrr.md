# OakenTower Run Record

OTRR (`.otrr`) is the binary format for a whole run: every decision of the
player, the offers behind it and its effect on gold, XP, lives and trophies.
It is implemented as `RunRecord` in the `run` module of the
[`oakentower-records` crate](../../crates/records) and shares its envelope,
`Observed<T>`, `BuildHeader` and board snapshots with [OTFR](02_otfr.md).

The simulator does not replay runs yet. Check a file with the
[CLI](../user/00_cli.md#check-a-run-record):

```sh
cargo run -p oakentower-cli --bin oaken-rs -- check-run <run.otrr>
```

## Layout

All numbers are little-endian. A file consists of the magic `OTRR`, the format
version (`u16`, currently 1), flags (`u16`, always 0), the payload length
(`u32`), the payload, and a CRC32 of everything before it. The payload holds
these sections in order, each with a `u8` tag and a `u32` length:

| Tag | Section | Content |
| --- | --- | --- |
| `0x01` | Header | `BuildHeader` with the game version, build digest and capture source. `match_id` is the ID of the run |
| `0x02` | Start | `mode`, `packs`, `choices`, `prng` and the first `RunState` |
| `0x03` | Days | One `RunDay` per recorded day |
| `0x04` | Outcome | `result`, `final_day` and the last `RunState` |
| `0xFF` | End | Empty |

The tags belong to OTRR. OTFR uses the same numbers for other sections.

The format version stays 1 while the format is in development. A change can
make older files unreadable.

## State

A `RunState` appears at the start of the run, at the start of each day and at
the end:

- `progress` holds `gold`, `xp`, `level`, `lives`, `trophies`, `luck`,
  `reroll_cost`, `free_rerolls`, `cheap_rerolls` and `lucky_rerolls`.
- `board` is the same `BoardSnapshot` as in OTFR, with
  [the same slot numbers](02_otfr.md#starting-state).
- `inventory` lists owned items that are not on the tower.

A value that was not observed is stored as `Unavailable`, never as a guess.

## Days and steps

A `RunDay` has a 1-based `day` and its `steps` in the order they happened. A
recording can start late or skip a day, but the day numbers must strictly
increase. Each step stores the random state before the action (`prng`), the action, and the
counters after it (`after`).

| Tag | Action | Meaning |
| --- | --- | --- |
| 0 | `ShowShop` | Offers seen without a reroll, e.g. at the start of a day |
| 1 | `Reroll` | Gold paid and the new offers |
| 2 | `Freeze` | Freezes or unfreezes the shop or one offer |
| 3 | `Buy` | Buys an offer |
| 4 | `Sell` | Sells an owned item |
| 5 | `Train` | Pays gold for XP |
| 6 | `Move` | Places an item on the tower or in the inventory |
| 7 | `Rotate` | Turns an item |
| 8 | `Merge` | Combines copies into a higher star level |
| 9 | `Use` | Uses a consumable, opens a chest or places a slot |
| 10 | `Choose` | Picks packs, perks, encounter options or rewards |
| 11 | `Gain` | Receives an item without buying it |
| 12 | `Remove` | Loses an item without selling it |
| 13 | `Fight` | Links to a fight |
| 14 | `Custom` | Anything without an action of its own |

- An offer keeps its `index` when other offers are bought. Record another
  `ShowShop` when the offers change for any other reason.
- A swap is one `Move` per item.
- `Choose` stores all options along with the picked ones. An empty `picked`
  means the player skipped the choice.
- Items name their catalog collection (`kind`) and `slug`. The `instance_id` is
  the same in steps, inventory and board snapshots.

## Fights

An `.otrr` file does not contain combat events. A `FightReference` links to the
`.otfr` file instead:

- `fight_id` equals the `match_id` in the header of the `.otfr` file and is
  unique within the run.
- `otfr_crc32` is the checksum stored in the last four bytes of the `.otfr`
  file. Do not compute a CRC32 over the whole file: it ends with its own
  checksum, so the result is the same for every valid file. The field is
  `Unavailable` if no `.otfr` file exists.
- `outcome` copies the final state of the fight, so a run can be evaluated
  without its `.otfr` files.

`FightReference::from_fight` creates the link and `check_fight` verifies it.
The CRC32 detects mix-ups and corruption, not tampering.

## Validation

Decoding checks the envelope, lengths and tags. `validate_run` then reports
all contradictions it finds, among them:

- days that do not strictly increase, or a `final_day` before the last recorded day
- a purchase that does not match an offer still in the current shop. After an
  unobserved reroll or at the start of a day, the shop counts as unknown until
  the next observed shop
- a picked option that was not offered
- slot indices above 5, two items in one slot, or duplicate instance IDs in one
  state
- duplicate fight IDs, negative prices and numbers that are not finite

It does not look up slugs, because the crate has no access to the catalog. It
also does not recompute gold or XP from the steps.

## Comparison

`diff_runs` compares the start, every day and the outcome, and returns the first
divergence with its day and 0-based step. Fields that are `Unavailable` in the
expected run are skipped, including inside boards and offers. Lists are compared in
order, floats within a tolerance. The headers are not compared.
