# OakenTower Run Record

OTRR (`.otrr`) is the binary format for a whole run: every decision of the
player, the offers behind it and its effect on gold, XP, lives and trophies.
It is implemented as `RunRecord` in the `run` module of the
[`oakentower-records` crate](../../crates/records) and shares its envelope,
`Observed<T>`, `BuildHeader` and board snapshots with [OTFR](02_otfr.md).

## Status

The format is pre-1.0 and carries a semantic `major.minor.patch` version in its
envelope, currently `0.2.0` (see [Layout](#layout)). The tests in this
repository still use synthetic runs, and no tool in it writes `.otrr` files or
replays a whole run.

Check a file with the [CLI](../user/00_cli.md#check-a-run-record):

```sh
cargo run -p oakentower-cli --bin oaken-rs -- check-run <run.otrr> --report
```

## Layout

All numbers are little-endian. A file consists of the magic `OTRR`, the format
version as three `u16` components `major.minor.patch` (currently `0.2.0`),
flags (`u16`, always 0), the payload length (`u32`), the payload, and a CRC32 of
everything before it. The envelope header is 16 bytes. The payload holds these
sections in order, each with a `u8` tag and a `u32` length:

| Tag | Section | Content |
| --- | --- | --- |
| `0x01` | Header | `BuildHeader` with the game version, build digest and capture source. `match_id` is the ID of the run |
| `0x02` | Start | `mode`, `teammate_run_id`, `packs`, `choices`, `prng`, the first `RunState` and the [metadata of the recording](#metadata) |
| `0x03` | Days | One `RunDay` per recorded day |
| `0x04` | Outcome | `result`, `final_day`, the last `RunState`, `ended_at_ms`, `incomplete_reason` and `post_run_fight` |
| `0xFF` | End | Empty |

The tags belong to OTRR. OTFR uses the same numbers for other sections.

The format carries a semantic `major.minor.patch` version in the envelope. While
pre-1.0, patch bumps are compatible additions and minor bumps are breaking
changes. Fields are stored without names or lengths, so an incompatible field
change, reordering or header change bumps the minor version. New enum variants go
at the end and get a new tag. The legacy header with one `u16` version (`1`)
cannot be decoded by current builds. Revision `5ef2175` is the last one that reads it.

## Metadata

The start section describes the recording:

- `started_at_ms`: Unix time in milliseconds. Steps have a `timestamp_ms` and the
  outcome an `ended_at_ms` in the same unit.
- `cohort`: group for statistics. The tags defined here are `standard`,
  `objective_capture`, `custom_opponents` and `custom_objective`. The field is an
  open string, so recorders may add cohort tags of their own and tools must
  preserve and skip unknown tags rather than reject them. Map equivalent tags to
  one canonical cohort before aggregating, and do not mix cohorts when computing
  win rates.
- `custom_opponents`: whether the opponents were picked by hand.
- `objectives`: goals of the run. Each has a `kind` such as `item_tier`, a `slug`, a
  1-based `target_tier`, and `exact_tier`, which tells whether the item must not go
  beyond that tier.
- `recorder_revision`: revision of the program that recorded the run.
- `attached_mid_run`: whether the recording started after the run did.

The outcome section describes how the recording ended:

- `incomplete_reason`: why the recording is incomplete, e.g.
  `interrupted_recovered` or `abandoned_before_end`. `Unavailable` when it ended
  normally.
- `post_run_fight`: link to a bonus fight after the run was decided, such as
  the one against The Oak. It belongs to no day, and `RunRecord::fights` leaves it out.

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
- `timestamp_ms`: when the step happened
- `decision`: [why the action was chosen](#decisions)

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
| 16 | `Gap` | Something was not recorded, with a `reason` and `details` |

### Recording rules

These rules make sure that two recordings of the same run are equal:

- **Start of a day:** `start` is the state before any effect of the new day.
  Each effect follows as an `Effect` step, e.g. a vial from the Potion Belt.
- **Changed items:** A potion that transforms or upgrades an item is a `Use`
  with an `Updated` change. The item keeps its `instance_id`, even with a new
  `slug`. Encounter upgrades are a `Choose` with the item as `target`.
- **Rewards:** Opening a chest is a `Use`, followed by a `Choose` with the
  `source_instance_id` of the chest. The picked reward is an `Added` change.
- **Fountain:** Record the offered Holy Water as a picked `Discover` reward
  from `fountain`. Record the granted potion in `Added` with its inventory ID.
  A later `Use` references the inventory ID.
- **Slots:** Placing a slot is a `Use` with the board slot as `target`. The
  result is a `Slot` change.
- **Shops:** An offer keeps its `index` when other offers are bought. Record
  another `ShowShop` with all offers when they change for any other reason. Set
  `complete` to `false` if some offers may have been missed.
- **Swaps:** A swap is one `Move` per item.
- **Skipped choices:** No option is `picked`.
- **Freezing:** `deep` marks the Deep Freeze ability of Lyra, which keeps single
  offers through rerolls.
- **Gaps:** Record a `Gap` for a lost observation, an unconfirmed input, or a
  missing or rejected fight. Use the same `reason` for the same kind of gap, because
  the [report](#completeness) counts them by reason.
- **Duos:** A record holds the run of one player. `teammate_run_id` links to the
  record of the other one, and `teammate` holds what was seen of their state. A
  received item is an `Effect` with the source `teammate`.

### Decisions

A `DecisionTrace` stores what a player or program considered before an action:

- `context`, e.g. `shop`, `encounter`, `encounter_option`, `chest_reward` or `loadout`
- `chosen` and `reason`: the chosen action and the tag of the main reason
- `budget_gold`: gold that could be spent
- `constraints`: rules that limited the decision, e.g. `objective_max_tier:iron_sword:2`
- `candidates`: every action considered, with its `kind`, `slug`, `tier`,
  `offer_index`, `price`, `score`, the copies owned on the tower and in the
  inventory, whether it was `selected`, and otherwise the `rejection_reason`
- `retries`: attempts before the action was confirmed, `0` when the first one worked

A `score` is only comparable within one trace.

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
`check_fight` encodes the fight again to get the checksum, so it reports a mismatch if the
file had another envelope version, even if the content is equal. For such a file, compare
its last four bytes with `otfr_crc32`
([#105](https://github.com/KyleDerZweite/oakentower-rs/issues/105)).

`verify_fight_links` compares all links of a run, including `post_run_fight`, with
the files `<fight_id>.otfr` in a folder. The file of the post-run fight can also be in
the subfolder `the_oak`. In addition to `check_fight`, it compares the game version,
the build digest and the day. All zeros count as an unknown digest. The post-run
fight only must not be earlier than `final_day`. Each link gets one status:

| Status | Meaning |
| --- | --- |
| `Matched` | The file is the linked fight |
| `Missing` | The reference has a CRC32, but there is no file |
| `Mismatched` | The file differs from the reference or the run |
| `Unavailable` | The link cannot be verified: the file is damaged or has the legacy header, the reference has no CRC32, or the fight ID is not a valid file name |

## Validation

Decoding checks the envelope, lengths and tags. `validate_run` then reports
all contradictions it finds, among them:

- days that do not strictly increase, or a `final_day` before the last recorded day
- a purchase that differs from its offer in item, star level or price, or that
  is missing from a complete shop. After an unobserved reroll, after a `Gap` or at
  the start of a day, the shop counts as unknown until the next observed shop
- a second purchase of the same offer, or a `Freeze`, `Use` or `Choose` that targets
  a purchased offer, even if the shop is unknown or not complete. A new shop,
  a reroll or a `Gap` resets the purchases
- a merge of fewer than two copies or with the instance ID 0, or an item with more
  than 3 stars. The result of a merge can have a new instance ID
- a `Gap` without `reason`, a decision without `context`, a candidate without `kind`,
  or an objective without `kind` or `slug`
- slot indices above 5, two items in one slot, or instance IDs that are 0 or used
  twice in one state
- duplicate fight IDs, negative prices and numbers that are not finite

It does not look up slugs, because the crate has no access to the catalog. It
also does not reject a run because its counters or owned items do not add up. The
report below lists those cases as notes.

## Completeness

`analyze_run_completeness` reports how much of a run was recorded. `is_complete` is
true only if:

- `final_day` is known and every day from 1 to `final_day` was recorded
- there is no `Gap`
- the result was observed, without an `incomplete_reason`
- the recording was not attached mid-run

It does not require every shop, board or timestamp. The report counts those for each
day and for the whole run, along with the gaps by reason.

`transitions` lists changes that the recorded action does not explain. They are hints,
not errors, because an item can have an effect that was recorded with another action:

- gold, XP, trophies or lives that change differently than the action states, e.g. a
  purchase for 4 gold after which 3 gold are gone. XP is only compared while the
  level stays the same. A Moon Knife purchase can grant 16, 24 or 32 XP.
  If its star level is unknown, 0 XP is accepted too.
  If a merge hides the purchased copy, the report checks the next automatic
  merge of the same item when both steps show the same level and XP.
  On later days, the first automatic merge can include the daily payout.
  A new day grants 8 XP after a loss or 12 after a win, and 16 more with the daily
  XP of an encounter. A `day_start` effect must match one of these amounts and the
  recorded income. A merge that hides the payout can also show no XP gain.
- an action on an item that the player did not own. This needs a day that starts with
  a known board and inventory.

Both checks stay within one day. They skip values that were not observed and start
over after a `Gap`. Ownership also becomes unknown after a step that can add items
without stating its `changes`.

## Comparison

`diff_runs` compares the start, every day and the outcome, and returns the first
divergence with its day and 0-based step. Fields that are `Unavailable` in the
expected run are skipped, including inside boards, item stats and offers. The other
way round, a value that is only `Unavailable` in the actual run is a divergence, so
swapping the two runs can change the result. Lists are compared in
order, the item totals of a fight by `instance_id`, and floats within a tolerance. The headers and capture-session metadata (`started_at_ms`, `recorder_revision`,
`timestamp_ms`, `ended_at_ms`) are not compared.
