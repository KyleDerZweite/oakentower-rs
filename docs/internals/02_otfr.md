# OakenTower Fight Record

OTFR (`.otfr`) is the binary format for comparing a recorded fight with a
simulation. The [`oakentower-records` crate](../../crates/records) provides
the generic binary record envelope (`wire`), shared board and provenance types,
and the `fight` module (`FightRecord`, codec, validator, diffing, and fallible
`ReplaySimulator` verifier).

You can verify a capture with the `oaken-rs` CLI:

```sh
cargo run -p oakentower-cli --bin oaken-rs -- replay <fight.otfr|fight.json> [--data-dir <dir>] [--tol <f64>] [--strict] [--outcome-only] [--seeds <n>] [--start-seed <seed>] [--without-quirk <slug>]...
```

Raw binary `.otfr` captures are used for internal validation and are not
published in this repository. For public regression tests, see
[PvP Fixtures](./03_fixtures.md).

## File layout

| Section | Content |
| --- | --- |
| Header | `game_version`, `build_digest`, `capture_source`, `captured_at_unix_ms`, `match_id`, `notes` |
| Initial state | Everything that determines the fight. The simulator reads only this section |
| Events | Every combat event in order, or `Unavailable` |
| Final state | `winner`, `final_tick`, `tie_breaker_used`, HP and shield of both towers, `items` |
| Ticks | State of both towers, their items and the random generator at the end of each observed tick |

In the header, a `build_digest` of zeros, a `captured_at_unix_ms` of 0 and an
empty `match_id` mean unknown. `notes` is opaque free-form metadata. No tool in
this repository parses, compares or validates it. A recorder may store its own
`key=value` pairs there for its tooling, but those keys are not a stable
cross-implementation contract and must not carry data needed to replay or
validate a record. Promote such data to dedicated fields when other tools need
it.

## Starting state

The initial state is the board right before the first combat tick, before any
Start of Combat effect. The fields follow the build codes of the game, so a
board can be compared with a saved build.

Every tower numbers its slots the same way, for the player and the opponent:

| | Left | Right |
| --- | --- | --- |
| Top | 0 | 1 |
| Middle | 2 | 3 |
| Bottom | 4 | 5 |

No other numbering exists. The simulator, validator and fixture schema reject
any other index.

Copies of an item act from the lowest `instance_id` to the highest, so give the
oldest copy the lowest ID. The order of the lists has no other meaning for items
the simulator knows.

Every `position` is the center in room pixels. The room is 1366 wide and 768
high, with 0, 0 at the top left and y growing downward. Slot 0 of the player is
at 165, 237. A wrong position changes flight times, so leave it `Unavailable` if
in doubt.

| Part | Fields |
| --- | --- |
| Fight | `room_speed`, `speedup`, `day`, `encounter_kind`, `packs`, `prng`, `frame_times`, `particle_carry` |
| Tower | `hp`, `max_hp`, `shield`, `level`, `shock_damage`, `encounters` |
| Slot | `index`, `slot_kind`, `stat`, `position` |
| Item | `slug`, `slot_index`, `tier`, `cooldown`, `base_cooldown`, `damage`, `crit_percent`, `position`, `rotation`, `granted_tags`, `stats`, `extra_tags` |

- `encounter_kind` is `pvp` for a fight against another player.
- `prng` is the random state the first combat tick starts with.
- `frame_times` holds the frame rate (`fps`) and the time since the previous
  frame (`delta_time_us`) per tick, as the game used them. The time only turns
  spinning projectiles and creates background dust. No recorded flight depends
  on the measured frame rate, only on `room_speed`.
- `particle_carry` is the fraction of the next dust particle that the background
  had collected before tick 1, from 0 to below 1. The background creates 80
  particles per second of real time, and each one uses random numbers. Only a
  [strict replay](../user/00_cli.md#repeat-the-random-draws) uses it. It is the last value of the
  initial state and is left out if unknown, so older files stay valid. Older versions of
  the simulator reject files that contain this field.
- `packs` lists the item packs of the run. Items that give random Types, such as
  Fairy Orb, choose from these packs first. Without the list, all Types are
  equally likely. A recorded choice has not confirmed this yet.
- `encounters` lists the chosen encounter options with their day. Perks are
  options too, e.g. `perk4`.
- `stat` is the size of the slot bonus.
- `granted_tags` lists only the Types an item gained during the run. The others
  come from the catalog.
- `base_cooldown` is the permanent cooldown and `cooldown` the one the item
  starts the fight with. Both are in seconds at 1x speed.
- `stats` holds `shield`, `heal`, `bleed`, `burn`, `poison`, `shock`, `haste`,
  `slow`, `multicast`, `lifesteal`, `charges`, `max_charges`, `price`, `stacks`
  and `ranged`. `max_charges` is the number of Charges an item refills to.
  `stacks` is the counter an item keeps between fights, such as the
  stone-stacks of Whetstone. The simulator uses it only for Whetstone, and it
  does not use `haste` and `slow` yet.
- `damage`, `crit_percent` and `stats` exclude the slot bonus and all other
  bonuses that last for one fight.
- `extra_tags` holds values without a field. The simulator reads
  `projectile_speed` (pixels per 1/120 s, or progress along the path for curved
  projectiles), `projectile_scale`, `activation_priority` and
  `has_start_of_combat` (`1` if true). Write them only if they differ from the
  usual values of the item. `ItemSnapshot::stat` and `set_stat` access both `stats` and
  `extra_tags`. A key that is a field of `stats` or appears twice is invalid.

## Missing values

A value that was not observed is stored as `Unavailable`, never as a guess. An
observed `0` stays `0`.

These fields have no `Unavailable`. A recorder that cannot read one of them must
not write a file: `room_speed`, `speedup`, `hp`, `max_hp`, `shield`, and
`instance_id`, `slug`, `slot_index`, `tier`, `cooldown`, `base_cooldown`,
`damage` and `crit_percent` of every item. An `instance_id` must be unique across
both towers and not 0. A cooldown of 0 means that the item has none in the
recording. The simulator then uses the catalog value.

For missing values the simulator uses:

| Field | Replacement |
| --- | --- |
| `slot_kind` | A normal slot |
| `stat` of a slot | The bonus for the day |
| `rotation` | The default direction of the item |
| `stats` | The catalog values for the star |
| `charges` | `max_charges`, then the catalog value |
| `max_charges` | The catalog value or `charges`, whichever is higher |
| `price` | None. Midas' Goblet gains no damage |
| `stacks` | 0 |
| `level` | None. Moon Knife gains no damage at star 3 |
| `shock_damage` | 20, or 25 with Electric from day 3 onward |
| `encounters`, `granted_tags` | None |
| `particle_carry` | None. A strict replay estimates it from the random states of all ticks |
| A tick in `frame_times` | The configured timing, by default a steady 60 FPS |

## Ticks and events

Tick 1 is the first tick on which combat timers run. Tick 0 is the state before
it. `final_tick` is the tick on which the
[result check](00_glossary.md#combat-and-replay) ended the fight, and no event
or tick sample is later than that. A recorder that cannot count game ticks
leaves `frame_times`, the events and the ticks out and `final_tick`
`Unavailable`.

Each tick sample holds the `tick`, the random state (`prng_words`,
`prng_cursor`) and per tower `hp`, `max_hp`, `shield`, `bleed`, `burn`, `poison`
and `shock`. The last four are stacks. `items` holds the state of each observed
item by `instance_id`:

- `cooldown_ticks`: Ticks until the next activation. `Unavailable` while no
  cooldown runs, as for passive items and after the fight.
- `freeze_ticks`: Ticks until Freeze ends, `0` if the item is not frozen.
- `charges`: Charges left. `Unavailable` for items without Charges.
- `damage`: Damage including all bonuses.

A tick that was not observed has no
sample, so gaps show how complete a recording is.

Events say what caused a change. A recorder either observes the whole event
stream or stores it as `Unavailable`. Changes between two ticks belong in the
tick samples, not in guessed events.

An observed stream must match the one of the simulator exactly, including the
`PrngCheckpoint` it begins with on tick 0. `order` counts from 0 within each
tick. [`EventKind`](../../crates/records/src/fight/record.rs) and
[`EventPhase`](../../crates/records/src/fight/record.rs) list the possible
values, and the [simulator](../../crates/combat/src/resolver.rs) defines when
each one occurs. A recorder that cannot reproduce this stores `Unavailable`.

## Final state

- HP keeps its negative value after overkill.
- A tower loses below 1 HP. If both do on the same tick, the player wins and
  `tie_breaker_used` is `true`.
- `items` holds the totals the game shows per item after the fight: `triggers`,
  `damage`, `shield` and `heal`. A recording can list only some of the items.
  The verifier skips the others.

The simulator fills `items` for both towers, also without recorded events:

| Total | Counts | Does not count |
| --- | --- | --- |
| `triggers` | Every cast, including each Multicast repeat | Start-of-Combat effects |
| `damage` | Damage of casts with the Crit of the cast, before Shield and with overkill. Separate damage of Decay, Dragonbone, Executioner, Log, Silver Lance and Warrior Shield. A ranged item counts when it fires. | Bleed bonus, Burn, Poison, Shock, extra bolts of an Artillery Slot |
| `shield` | Shield of casts and abilities, including Dusk Shield and Warrior Shield | Shield the tower starts with |
| `heal` | Heals and Lifesteal before the limit of max HP. Lifesteal of a projectile counts when it hits. | |

## Comparison

The simulator runs the initial state. The verifier then compares the events if
they were observed, every tick sample, and the final state. It skips values
that are `Unavailable` and reports the earliest difference with its tick and
the expected and actual values. If an event and a sample of the same tick
differ, it reports the event.

The header is not compared. Replay a file with the catalog of its
`game_version`.

## Versioning

The envelope format version is semantic `major.minor.patch`, currently `0.2.0`,
and uses the same envelope as [OTRR](07_otrr.md#layout). Patch bumps are
compatible additions, minor bumps are breaking changes while the format is
pre-1.0. The format covers the game version in
[`GAME_VERSION`](../../GAME_VERSION). Files with the legacy single-`u16` header
(version `1`) or from before the current layout was completed cannot be read.
Revision `5ef2175` is the last one that reads the legacy header.
