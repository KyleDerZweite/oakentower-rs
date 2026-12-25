# OakenTower Run Record

OTRR (`.otrr`) is the binary format for a whole run: every decision of the
player, the offers behind it and its effect on gold, XP, lives and trophies.
It is implemented as `RunRecord` in the `run` module of the
[`oakentower-records` crate](../../crates/records) and shares its envelope,
`Observed<T>`, `BuildHeader` and board snapshots with [OTFR](02_otfr.md).

## Status

The format is defined and tested with synthetic runs only. Testing it further
and implementing run capture or run replay are deferred until
[OTFR](02_otfr.md) is confirmed and verified against real captures. A run links
to its fights and shares its board snapshots with them, so problems in OTFR
would affect every recorded run.

Until then, no tool writes `.otrr` files. Check a file with the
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
| `0x02` | Start | `mode`, `teammate_run_id`, `packs`, `choices`, `prng` and the first `RunState` |
| `0x03` | Days | One `RunDay` per recorded day |
| `0x04` | Outcome | `result`, `final_day` and the last `RunState` |
| `0xFF` | End | Empty |

The tags belong to OTRR. OTFR uses the same numbers for other sections.

The format version stays 1 while the format is in development. A change can
make older files unreadable, because fields are stored without names or lengths.
Once recordings need to be kept, increase the version with every change to the
fields. New enum variants go at the end and get a new tag. Older
files then stay readable.

## State

A `RunState` appears at the start of the run, at the start of each day and at
the end:

- `progress` holds the counters: `gold`, `income`, `xp`, `level`, `max_hp`,
  `lives`, `trophies`, `luck`, the cost of the next reroll and pass, the
  remaining free and cheap rerolls and passes, and the remaining guaranteed
  lucky rerolls. `extra` holds counters without a dedicated field, such as the
  candy level.
- `board` is the same `BoardSnapshot` as in OTFR, with
  [the same slot numbers](02_otfr.md#starting-state).
- `inventory` lists owned items that are not on the tower, sorted by `index`.
- `effects` lists lasting buffs and pending effects, such as an upgrade that
  happens in two days. An effect that is used up is left out.

A value that was not observed is stored as `Unavailable`, never as a guess. A
`BoardSnapshot` [requires some values](02_otfr.md#missing-values), such as `hp` and the `damage` and
`cooldown` of each item. If they are unknown, store the whole `board` as
`Unavailable`.

## Days and steps

A `RunDay` has a 1-based `day` and its `steps` in the order they happened. A
recording can start late or skip a day, but the day numbers must strictly
increase. Each step stores:

- `prng`: the random state before the action
- `action`: what happened
- `changes`: items added, updated or removed and slots changed, unless already
  stated by the action
- `after`: the counters after the action

| Tag | Action | Meaning |
| --- | --- | --- |
| 0 | `ShowShop` | Offers seen without a reroll, e.g. at the start of a day |
| 1 | `Reroll` | How the reroll was paid and the new offers |
| 2 | `Freeze` | Freezes or unfreezes the shop or one offer |
| 3 | `Buy` | Buys an offer |
| 4 | `Sell` | Sells an owned item |
| 5 | `Train` | Pays gold for XP |
| 6 | `Move` | Places an item on the tower or in the inventory |
| 7 | `Rotate` | Turns an item |
| 8 | `Merge` | Combines copies into a higher star level |
| 9 | `Use` | Uses a consumable, opens a chest or present, places a slot or feeds an item to another one |
| 10 | `Choose` | Picks packs, perks, encounter options or rewards |
| 11 | `Effect` | Something happens without a decision |
| 12 | `Pass` | Passes an item to the teammate in Duos |
| 13 | `Remove` | Deletes an item without selling it |
| 14 | `Fight` | Links to a fight |
| 15 | `Custom` | Anything without an action of its own |

### Recording rules

These rules make sure that two recordings of the same run are equal:

- **Start of a day:** `start` is the state before any effect of the new day.
  Each effect follows as an `Effect` step, e.g. a vial from the Potion Belt.
- **Changed items:** A potion that transforms or upgrades an item is a `Use`
  with an `Updated` change. The item keeps its `instance_id`, even with a new
  `slug`. Encounter upgrades are a `Choose` with the item as `target`.
- **Rewards:** Opening a chest is a `Use`, followed by a `Choose` with the
  `source_instance_id` of the chest. The picked reward is an `Added` change.
- **Slots:** Placing a slot is a `Use` with the board slot as `target`. The
  result is a `Slot` change.
- **Shops:** An offer keeps its `index` when other offers are bought. Record
  another `ShowShop` with all offers when they change for any other reason. Set
  `complete` to `false` if some offers may have been missed.
- **Swaps:** A swap is one `Move` per item.
- **Skipped choices:** No option is `picked`.
- **Freezing:** `deep` marks the Deep Freeze ability of Lyra, which keeps single
  offers through rerolls.
- **Duos:** A record holds the run of one player. `teammate_run_id` links to the
  record of the other one, and `teammate` holds what was seen of their state. A
  received item is an `Effect` with the source `teammate`.

### Names

Items name their catalog collection (`kind`) and `slug`. The `instance_id` is the
same in steps, inventory and board snapshots. Essences are potions. A treasure
chest is a chest, although the catalog also lists it as an item.

Packs and perks use their catalog slug. Encounter options and lucky rolls use
their key in the locale files without `Text`, e.g. `priest1` or `roll19`. The
perk assigned at the start of a run belongs in `choices` of the start section.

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

`FightReference::from_fight` creates the link, which requires a `match_id`, and
`check_fight` verifies it. The CRC32 detects mix-ups and corruption, not tampering.

## Validation

Decoding checks the envelope, lengths and tags. `validate_run` then reports
all contradictions it finds, among them:

- days that do not strictly increase, or a `final_day` before the last recorded day
- a purchase that differs from its offer in item, star level or price, or that
  is missing from a complete shop. After an unobserved reroll or at the start of
  a day, the shop counts as unknown until the next observed shop
- a merge of fewer than two copies, or an item with more than 3 stars
- slot indices above 5, two items in one slot, or instance IDs that are 0 or used
  twice in one state
- duplicate fight IDs, negative prices and numbers that are not finite

It does not look up slugs, because the crate has no access to the catalog. It
also does not recompute gold or XP from the steps, or track which items the
player owns, because a recording can have gaps.

## Comparison

`diff_runs` compares the start, every day and the outcome, and returns the first
divergence with its day and 0-based step. Fields that are `Unavailable` in the
expected run are skipped, including inside boards and offers. Lists are compared in
order, the item totals of a fight by `instance_id`, and floats within a tolerance. The headers are not compared.
