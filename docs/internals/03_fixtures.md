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
The PvP directory holds a part of the recorded fights. The
[fixture README](../../data/fixtures/README.md#coverage-set) lists the rules.
Both sets are pinned to [`GAME_VERSION`](../../GAME_VERSION) alongside the rest of the game
data snapshot. [`scripts/validate.py`](../../scripts/validate.py) and
[`crates/combat/tests/fixtures.rs`](../../crates/combat/tests/fixtures.rs)
verify that every `.json` fixture matches `GAME_VERSION` and replays to its
recorded outcome. When bumping `GAME_VERSION` for a new game patch, remove
outdated fixtures and replace them with newly recorded, verified fixtures for
the new version before merging.

## How fixtures are checked

A fight without randomness must match the recorded result. For a random fight,
the test simulates seeds 0, 1, 2 and so on until the recorded winner was seen
with final HP values on both sides of the recorded ones. It fails if 10,000 seeds
are not enough.

The limit is high on purpose. Any change to the order of random draws gives each
seed a different result, and a rare result can then need hundreds of seeds. If a
fixture fails, look for a wrong rule instead of raising the limit.

## Known differences

A recording the simulator does not reproduce yet can stay in the set with a
top-level `known_difference` object:

```json
"known_difference": {
  "reason": "The recorded final HP is outside the simulated range.",
  "issue": 7
}
```

`reason` is required and `issue` is an optional public issue number. The fixture
gate then expects the mismatch: a marked fixture that still differs passes, and a
marked fixture that now reproduces fails with a stale-marker message so the marker
gets removed. The test tries only 500 seeds for a marked fixture. The accuracy totals try
all 10,000 and also show a match that comes later. Unmarked fixtures must reproduce. Marked fixtures still take part in
the [accuracy totals](#accuracy-across-recordings).

## Accuracy across recordings

The simulator tries seeds 0 through 9,999 until one reproduces the recording.
Each recording counts once. An exact match shows the recorded outcome can
occur in this sample. It says nothing about how often it occurs.

Combat tracks the first draw that might affect gameplay, including during
setup. Forced choices and cosmetic effects still consume their random draws.
If no decision depends on a draw, one replay suffices (deterministic).
The stochastic group includes every other fight, even when all tested seeds
agree. Unclassified draws always prevent reuse. Only combat results and
summaries can be reused. A continuing run needs its own final random state.

A duel earns 100 points if one seed matches all observed final fields,
including the winner, HP, shields and final tick when recorded. Against the
Oak only player final HP and damage dealt must match. Numeric comparisons
allow a difference of 0.000001. A duel earns zero if no seed gets the winner.

For partial matches, compare both final HP values (Oak damage is negative HP).
Divide each absolute difference by the magnitude of the recorded value.
A difference above the numeric tolerance from zero has infinite relative error.
Choose the seed with the smallest maximum relative error among eligible seeds.
Ties favor lower combined absolute error, then the lower seed.

| Larger error | Points |
| --- | ---: |
| Below 5%, including identical HP with a different end tick or shield | 75 |
| At least 5% and below 50% | 50 |
| At least 50% | 25 |

The file publishes the points per band in `weights` and groups counts and
points by encounter and randomness. Sum points
and divide by the number of fights for the average score out of 100.
Report the exact count separately.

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

### Published totals

[`data/fixtures/accuracy.json`](../../data/fixtures/accuracy.json) holds the game version,
first seed, replay limit and aggregate totals. It omits per-fight diagnostics.
Consumers can read the file from the same commit they use for the simulator and catalog.
Rebuild it after changing fixtures, combat rules or catalog data. The
[fixture README](../../data/fixtures/README.md#accuracy-totals) has the command.

CI does not rebuild these totals, because replaying every fight with the seed search is a
long CPU run.
[`scripts/validate.py`](../../scripts/validate.py) only checks that the file has the current
game version and counts at least as many fights as there are fixtures. It cannot tell whether a simulator change made the
totals outdated.

A decrease in accuracy alone is no reason to reject a change. These counts describe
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
| Metadata | `schema_version` (`1`), `meta.game_version` (canonical `vX.Y.Z.W` or `vX.Y.Z` matching `GAME_VERSION`), `meta.source` (`"manual"` \| `"ocr"`) | `meta.encounter` (default `"pvp"`), `meta.speedup` (default `1`), `meta.fps` (default `60`), `meta.day`, `meta.packs` (slugs of the item packs in the run, needed for Wild Magic), `meta.notes` |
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
  Toxic (`perk3`, earlier Poison Slot growth for the player from day 7 onward),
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
