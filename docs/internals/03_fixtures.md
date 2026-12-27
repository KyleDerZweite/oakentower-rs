# Combat Fixtures (JSON)

Fixtures are lightweight JSON records of PvP and Oak fights collected manually or
via OCR. They complement binary [OTFR](./02_otfr.md) captures:

- **`.otfr` (binary):** Tick-accurate combat traces with PRNG state, exact
  coordinates, tick samples and ordered events for deterministic replay verification.
- **Fixtures (JSON):** Pre-fight starting boards and post-fight outcomes
  (primarily `start_hp`, `slots`, and exact `end_hp`) for broad spot-check
  testing against `oakentower-combat`.

Formal JSON Schema: [`data/schema/fixture.schema.json`](../../data/schema/fixture.schema.json).

PvP fixtures live in [`data/fixtures/combat/`](../../data/fixtures/combat/).
Oak fixtures live in [`data/fixtures/oak/`](../../data/fixtures/oak/).
Both sets are pinned to [`GAME_VERSION`](../../GAME_VERSION) alongside the rest of the game
data snapshot. [`scripts/validate.py`](../../scripts/validate.py) and
[`crates/combat/tests/fixtures.rs`](../../crates/combat/tests/fixtures.rs)
verify that every `.json` fixture matches `GAME_VERSION` and replays to its
recorded outcome. When bumping `GAME_VERSION` for a new game patch, remove
outdated fixtures and replace them with newly recorded, verified fixtures for
the new version before merging.

## Accuracy across recordings

The published counts measure how many recordings the simulator can reproduce
with seeds 0 through 99. A match on any one seed counts once, including a
match on the first seed. This measures whether an outcome is possible in the
sample, not how likely it is.

For duels, `accuracy::reproduce` compares all observed final fields on the
same seed, including both HP values, shields and the final tick when recorded.
It uses the same numeric tolerance as the fixture checks (0.000001).

- **Exact** means at least one seed matches all observed fields.
- **Different outcome** means at least one seed matches the winner, but none
  reproduces the full result. The simulator selects the seed with the smallest
  sum of absolute HP differences across both towers. Ties favor the first seed. The mean
  HP error covers only this group. It can be zero if only timing or shields differ.
- **Wrong winner** means no seed matches the recorded winner.

For the Oak, the simulator compares player final HP and damage dealt to the Oak.
It divides each absolute error by the magnitude of the recorded value and ranks
seeds by the larger relative error. Ties favor lower combined absolute error,
then the lower seed. If the recorded value is zero, any difference above
0.000001 exceeds the 25% threshold.

- **Exact** means both values match on the same seed within 0.000001.
- **Different outcome** means neither error exceeds 25% on the best seed,
  but the two values never match together. The mean HP error covers this
  group and sums absolute errors in player HP and damage per fight.
- **Outside tolerance** means at least one error exceeds 25% on every seed.

### Original 40-seed diagnostics

Use `oakentower_combat::Accuracy::new` to choose the number of seeds per fight.
Call `observe` once per recording with the catalog and simulation settings.
A duel counts as correct if at least half the seeded replays match the recorded winner.
Exact HP requires final HP for both sides to match on every seed, including negative HP.
Fights against the Oak have their own HP counts and do not count toward the winner total.

Run the example to print JSON totals for both fixture directories using seeds 0 through 39.

```sh
cargo run --locked -p oakentower-combat --example accuracy
```

For duels below the winner threshold, the example also checks seeds 0 through 99
and lists the results by filename. These extra seeds never change the totals.

### Refresh the published totals

After changing fixtures, combat rules or catalog data, run this from the repository root.

```sh
OAKEN_DATA_DIR="$PWD" cargo run --locked --release -p oakentower-combat --example accuracy -- --totals > accuracy.new.json && mv accuracy.new.json data/accuracy.json
```

Review and commit any change to [`data/accuracy.json`](../../data/accuracy.json) with the
inputs that produced it. The file contains the game version, first seed, run
count and aggregate totals. It omits per-fight diagnostics. Consumers can read
the file from the same commit they use for the simulator and catalog.

CI on Linux x86-64 regenerates the file and compares it byte for byte.
A decrease in accuracy alone does not fail this check. These counts describe
the recorded fixtures. They do not measure performance on unseen fights.

## The Oak

Set `meta.encounter` to `"the_oak"` and `opponent.start_hp` to `0`.
Only the Oak opponent can start at zero HP. The Oak keeps taking damage
until the player dies. Record total damage as a negative `opponent.end_hp`,
including Sudden Death damage. For example, 250 damage gives `-250`.
The recorded winner is `"player"` even when the player ends below zero HP.

## Required vs. Optional Fields

Only the starting state and final HP (including negative overkill values) are
required for a useful fixture. Every unobserved or unavailable field should be
omitted or set to `null` (never guessed):

| Area | Required | Optional (nice-to-have) |
| --- | --- | --- |
| Metadata | `schema_version` (`1`), `meta.game_version` (canonical `vX.Y.Z.W` or `vX.Y.Z` matching `GAME_VERSION`), `meta.source` (`"manual"` \| `"ocr"`) | `meta.encounter` (default `"pvp"`), `meta.speedup` (default `1`), `meta.day`, `meta.notes` |
| Top-level outcome | N/A | `winner` (`"player"` \| `"opponent"` \| `"draw"`), `duration_sec` |
| Side (`player`, `opponent`) | `start_hp`, `end_hp`, `slots` | `start_shield`, `end_shield`, `perks`, `shock_damage` (total damage per Shock trigger), `level` |
| Slot | `slot_index` (`0..=5`, 0-based) | `slot_kind`, `stat`, `item`, `stats` |
| Item | `slug`, `tier` (`1..=4`, 1-based; corresponds to stars `0..=3`) | `instance_id`, `granted_tags`, `cooldown`, `damage`, `crit_percent`, `buy_price`, `rotation` (`"up"` \| `"right"` \| `"down"` \| `"left"`), `debuffs` |
| Post-fight item `stats` | N/A | `triggers`, `total_damage`, `total_shield`, `total_heal` |

## Example

```json
{
  "schema_version": 1,
  "meta": {
    "game_version": "vX.Y.Z.W",
    "speedup": 1,
    "day": 10,
    "source": "ocr",
    "notes": ""
  },
  "winner": "player",
  "duration_sec": null,
  "player": {
    "start_hp": 450,
    "end_hp": 120,
    "end_shield": 0,
    "perks": [],
    "slots": [
      {
        "slot_index": 0,
        "slot_kind": null,
        "item": {
          "slug": "iron_sword",
          "tier": 2,
          "debuffs": {}
        },
        "stats": {
          "triggers": 14,
          "total_damage": 310,
          "total_shield": null,
          "total_heal": null
        }
      }
    ]
  },
  "opponent": {
    "start_hp": 450,
    "end_hp": 0,
    "end_shield": 0,
    "perks": [],
    "slots": [
      {
        "slot_index": 0,
        "slot_kind": null,
        "item": {
          "slug": "fire_staff",
          "tier": 1,
          "debuffs": {
            "poison": 2
          }
        },
        "stats": {
          "triggers": 9,
          "total_damage": 240,
          "total_shield": null,
          "total_heal": null
        }
      }
    ]
  }
}
```

## Mapping to `oakentower-records` / `oakentower-combat`

`oakentower_records::fight::json::FightObservation` handles JSON parsing,
schema validation, canonical `v`-prefixed version normalization, and conversion
to `oakentower_records::FightRecord` (`to_fight_record()` and
`to_fight_record_with()`). `oakentower_combat::observation_to_fight_record()`
(via `verify_observation()` when a catalog is supplied) provides catalog star
stats when converting a parsed `FightObservation` into a `FightRecord`:

- `meta.game_version` uses the canonical leading-`v` format (`vX.Y.Z.W` or
  `vX.Y.Z`) matching `GAME_VERSION`. `FightObservation::from_json_str()` also
  accepts legacy unprefixed versions (without `v`) and normalizes them to
  canonical form.
- `header.capture_source` is `CaptureSource::ManualObservation` for both sources
  (OTFR currently has no OCR variant); `fixture:ocr` or
  `fixture:manual` is kept in `header.notes`.
- Omitted item `cooldown`, `damage` and `crit_percent` are resolved from
  `catalog` star stats (`star_stats[tier - 1]`). Without a catalog they become `0.0`.
- `initial.room_speed` defaults to `60`, `initial.speedup` defaults to `1`,
  and `initial.encounter_kind` uses `meta.encounter` or defaults to `"pvp"`. Fixtures never carry PRNG state;
  `prng` stays `Observed::Unavailable` (replayed with the simulator's default
  seed unless `strict_unavailable` rejects it). Exact PRNG state belongs in
  binary `.otfr` captures.
  To compare a fixture with many seeds, see
  [Average over several seeds](../user/00_cli.md#average-over-several-seeds).
- `player` and `opponent` map `start_hp` to `BoardSnapshot.hp` and `max_hp`,
  and `end_hp` / `end_shield` / `winner` to `FinalState`.
- `start_shield` is the starting shield amount and defaults to zero.
- Slot `stat` gives the bonus amount. For example, a Poison slot with
  `"stat": 7` grants +7 Poison. An omitted amount stays unknown.
- Item `granted_tags` lists extra item types as strings. An empty array records
  that the item gained no types. An omitted list stays unknown.
- Item `instance_id` is a positive 64-bit unsigned integer unique across both
  sides. Lower IDs mark older items and preserve creation order for tiebreaks.
  The loader assigns missing IDs in slot array order, player first, starting
  at 1 and skipping supplied IDs. Supply all IDs when relative order matters.
- Item `debuffs` set the item `stats` of the same name (e.g. `poison`, `burn`).
  Other names are stored as `extra_tags`.
- `perks` become `BoardSnapshot.encounters` without a day. The simulator applies
  Chosen (`perk4`), Turtle (`perk6`) and Electric (`perk12`, +5 Shock damage from
  day 3 onward).
- `shock_damage`, `level` and `buy_price` fill the
  [starting-state fields](./02_otfr.md#starting-state) `shock_damage`, `level` and `price`. A
  recorded `shock_damage` is the total and replaces both the default of 20 and the
  Electric bonus.
- `verify_observation_file()` / `verify_observation()` run the simulator with
  the supplied `SimConfig` (including its `strict_unavailable` setting) and
  diff the observed `FinalState` (`end_hp`, and optional `end_shield` /
  `winner` / item `stats`) against the simulated outcome. `duration_sec` is not verified.
- Post-fight item `stats` become `FinalState.items`. The [totals](02_otfr.md#final-state)
  are compared for every item that has them.
- `events` stays `Unavailable`, and there are no tick samples or frame times.
