# Build codes

A build code is the text that a player copies from the game to share a tower.
[`oakentower-build`](../../crates/build) reads it into a `Build`, turns that
into the board of a fight and writes builds as codes. The crate has no
filesystem access and compiles to `wasm32-unknown-unknown`. Websites and bots use it
through the [`build_code` module](12_api.md#build-codes) of the API.

```rust
let Decoded { build, warnings } = decode(code)?;
let player = build.to_board(&items, run_day, 1);
let code = encode(&Build::from_board(&player, &items)?, date)?;
```

## Format

`reverse(base64(zlib(json + 0x00 + checksum)))`. A leading `=` is the reversed
padding.

- The JSON object holds other objects as text, and those hold only text:
  `1` to `6` for the items by slot, `stats`, `encounters` and `slotBuffs`.
- The checksum has 32 bits, lowest byte first. It starts at 0 and becomes
  `checksum * 167 + byte` for each byte of the JSON and then of
  `00 00 04 2B 07 6E 4F`. It matches all codes in
  [`data/build-codes`](../../data/build-codes/).
- Codes from 2025 have the checksum before the zero byte, with each byte as a
  Unicode character. `decode` reads both forms, `encode` writes the current one.
- Other game versions used other constants. A wrong checksum is therefore only
  a warning.

`decode` accepts up to 64 KiB of text and 1 MiB of content. Known codes have
fewer than 1,500 characters.

## What a code contains

| Field | In a `Build` |
| --- | --- |
| `item` | Catalog ID, through the [name table](../../data/build-code-names/) |
| `slot` 1 to 6 | Slot 0 to 5 |
| `triple` 0 to 3 | `star`. The `tier` of a board is one higher |
| `rotation` | Clockwise quarter turns from the default direction of the item |
| `cooldown`, `damage`, `crit` and the other stats | The stats outside of fights, with permanent gains |
| `type1` to `type11` | Types the item gained, not those it always has |
| `price` | Current price. It is not the `cost` of the catalog |
| `encounters` | Choice by day. Day 1 is the perk |
| `maxhp`, `level`, `shockdmg` | Max HP, level and total damage of each Shock trigger |
| `luck`, `lives`, `trophies`, `miriel` | Kept in `RunStats`. They do not act in fights |
| `day`, `month`, `year` | Dropped. This is the date of the copy, **not** the day of the run |
| `name`, `avatar`, `title`, `towerskin`, `rank`, `rating` | Dropped. An exported code gets neutral values |

## What a code lacks

- **The day of the run.** Slot bonuses grow with it, so `to_board` requires it
  from the caller. Choices, lives and trophies only narrow it down to a few days, from which the API gives an
  [estimated day](#estimated-day).
  The day a slot was gained is [not needed](10_run.md#slot-bonuses).
- **The age of items.** The oldest of several equal items can act first.
  `to_board` numbers items by slot. For this reason, 10 of the 141 comparisons
  [below](#how-well-this-is-confirmed) end differently.
- **Exact cooldowns.** Codes have two decimals. The game can count with
  2.8999999999999995 s where the code says 2.90, which can move an attack by a tick.
  This changes the end of 5 comparisons.
- **The early growth of the Poison Slot from Toxic.** It is
  [one day ahead](10_run.md#slot-bonuses) for the player. `to_board` uses the
  common value, which changes the end of 9 comparisons.
- **Counters**, e.g. the stone-stacks of a Whetstone. `decode` warns.
- **Midas' Goblet.** It has the name of the Goblet. It is recognized by the
  blessing among the choices. If the code only shows that the player took some
  blessing, `decode` warns.

## Estimated day

`decode` of the API returns `estimated_day`, an estimate that is never read from the
code. It goes through all possible wins and losses with the
[rules of a run](10_run.md) and keeps the days that fit:

- **Trophies and lives** match, including the lives from Lifesurge and Miriel.
- **Choices:** the last one sets the earliest day. The next scheduled encounter is
  missing, so its day has not come. After a revival it can come one day later.
- **End of the run:** a code copied after the last fight belongs to the day of that
  fight.

The estimate is the middle of these days, and the earlier one of two in the middle.
Compared on the 364 codes copied from the game:

| Choice | Exact | 1 day off | 2 days off |
| --- | ---: | ---: | ---: |
| First day | 190 | 143 | 31 |
| Last day | 74 | 162 | 128 |
| **Middle, earlier of two** | **251** | **111** | **2** |
| Middle, later of two | 150 | 214 | 0 |

At most 4 days fit each code. The real day is among them for 361 codes. The other 3
are equal to the code of the day before, so no rule can get both right.

The estimate is `null` if trophies, lives or the revival are missing, or if no day
fits. This happens with codes from other modes or versions, with endless runs past 10
trophies, and with generated codes that have placeholders. The caller then has to ask
for the day. A code from another mode can also fit a day by chance.

## Counting bonuses once

Fixed slot bonuses (Poison, Multicast, Crit and so on) are not in the item
stats. The simulator adds them. Slots with a daily effect (Time, Hex) change the
item for good, so their effect is already in the stats. The simulator adds
nothing for them, on any day and however often the fight is repeated.

Heavy Armor gives a tenth of max HP as Shield, rounded up. `to_board` sets it.

## Errors and warnings

`DecodeError::code` and `Warning::code` give identifiers that stay the same.

The API has [error codes of its own](12_api.md#build-codes) and keeps those of the
warnings.

| Error | Meaning |
| --- | --- |
| `not_a_code` | The text does not have the form of a code |
| `damaged` | The code is incomplete or changed |
| `too_large` | Over the limits above |
| `unknown_item` | Contains the name from the code |
| `missing_field` | No max HP, item name or stars |
| `unsupported_value` | A known field with an impossible value |

Everything else that is missing, unknown or unclear is a warning. Missing stats
stay `None` and come from the catalog in `to_board`. Names in the `unconfirmed`
list of the name table are carried over with a warning.

## How well this is confirmed

4,013 of the 4,377 stored codes were generated from recorded boards. The game
accepted 143 of them. The others are not confirmed. They do not show how the game
writes codes. The following comes from the 364 codes copied from the game.

Confirmed by copied codes and recorded fights:

- 178 [recorded fights](03_fixtures.md) (163 PvP and 15 Oak) have the tower of
  one of 151 copied codes, in 179 code/fight combinations. Slots, stars, stats, level, Shock
  damage and slot kinds are equal, and the fight ends the same with the board from the code once the item
  age, the exact cooldowns and the slot bonuses are known.
- Items in Poison, Multicast, Bleed and Shock slots have their plain catalog
  stats. 16 of 17 items in Time slots have a lower cooldown than in the
  catalog. The other one is unchanged, as for an item that was put there on the
  same day.
- `rotation` is 0 for items in their default direction.
- Heavy Armor: one fight started with 2824 Shield at 28234 max HP.

Not confirmed:

- Values of `rotation` other than 0. No copied code contains one.
- Fixed bonuses of the other slot kinds. Generated codes show plain stats too.
- What the blessings of King Midas look like in a code.
- Whether the game accepts codes from `encode`. They have the same format as the
  generated codes above but were not tried in the game. The text of copied codes
  comes out the same except for the profile, the date and values the game writes
  as `1.00`.
