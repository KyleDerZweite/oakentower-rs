# Run the CLI

Use stable Rust from the workspace root. The CLI binary is `oaken-rs`
(`cargo run -p oakentower-cli --bin oaken-rs -- ...`). The `combat` and `shop`
subcommands do not need a game installation.

## Replay the benchmark

```sh
cargo run -p oakentower-cli --bin oaken-rs -- combat 42
# hits=20 damage=270 dps=27.00
```

The argument is an unsigned 64-bit seed. One synthetic attacker deals 10 damage
every 500 ms with a 25% chance of double damage. The first hit lands at 500 ms
and the last at 10 seconds. With seed 42, seven of the 20 hits are critical.
Dividing 270 damage by the full 10 seconds gives 27 DPS.

The same seed and simulator revision reproduce the same sequence. This
benchmark does not accept a board or an in-game replay.

## Check shop odds

```sh
cargo run -p oakentower-cli --bin oaken-rs -- shop 3
# common=54% rare=35% epic=10% legendary=1%
```

The argument is a signed 32-bit shop level. Values below 1 use level 1 odds
and values above 7 use level 7 odds. Each percentage describes one rarity
roll. The command does not select an item or apply lucky rerolls.

## Replay a fight record

```sh
cargo run -p oakentower-cli --bin oaken-rs -- replay <fight.otfr|fight.json> [--data-dir <dir>] [--tol <f64>] [--strict] [--outcome-only] [--seeds <n>] [--start-seed <seed>] [--without-quirk <slug>]...
```

Replays a binary [`.otfr` fight record](../internals/02_otfr.md) or a JSON
[PvP fixture](../internals/03_fixtures.md) in the combat simulator and reports
any differences. JSON fixtures contain no events or tick samples, so only their final outcome
is compared.

- `--data-dir <dir>`: Path to a local catalog root (`GAME_VERSION` + `data/`)
  for loading item metadata.
- `--tol <f64>`: Floating-point comparison tolerance.
- `--strict`: Also repeat the random draws of visual effects. Needs an `.otfr`
  record with a random state. See [Repeat the random draws](#repeat-the-random-draws).
- `--outcome-only`: Compare only the final outcome instead of events and tick samples.
- `--seeds <n>`: Simulate the fight with `n` different seeds and print averages
  (default 1). See [Average over several seeds](#average-over-several-seeds).
- `--start-seed <seed>`: First seed to use. Defaults to the recorded seed, or 0
  if none was recorded. Passing this flag prints the table even when `--seeds` is 1.
- `--without-quirk <slug>`: Simulate without one [game quirk](#game-quirks).
  Repeat the option to turn off several.

Raw binary `.otfr` captures are used for internal validation and are not
published in this repository.

### Repeat the random draws

Visual effects such as damage numbers, projectile trails and background dust
use the same random numbers as the fight. Each one shifts the later Crits and
random targets. A normal replay leaves most of them out, so it can only repeat
a fight until chance matters. With `--strict`, the simulator draws them too, in
the same order as the game:

```sh
cargo run --release -p oakentower-cli --bin oaken-rs -- replay <fight.otfr> --strict
```

- Projectiles are tested with their drawn outline instead of a fixed distance,
  because a hit one tick early or late shifts every later random draw.
- Dust depends on the real time of each frame. The replay needs `frame_times` and
  [`particle_carry`](../internals/02_otfr.md). If the carry is missing, it is
  estimated from the random states of the ticks, and a note says so.
- `--strict` cannot be combined with more than one seed, `--start-seed` or a JSON fixture.
- The replay is slower, because no tick can be skipped.

Not every effect is covered. After the first missing or extra draw, the rest of
the fight gets different random numbers, as in a normal replay. Known gaps are the Start of
Combat effects of Rainbow Rod, Frog Idol and Cursed Garnet, the size of the pools
Wild Magic draws from, potions, and some effects of individual items at higher stars.

In Rust, set `SimConfig::exact_visuals`. It is off by default. Leave it off for
simulations with other seeds, where the draws only cost time.

### Average over several seeds

Critical hits and other random effects depend on the seed. If the seed of a
fight is unknown, a single simulation can differ from the recording by chance.
Use `--seeds` to see the range of likely results:

```sh
cargo run --release -p oakentower-cli --bin oaken-rs -- replay <fight.json> --seeds 200
```

The command uses consecutive seeds beginning with the start seed, so the same
arguments always give the same table:

- Rows: win rates, remaining HP and damage per second (DPS) of both towers, and
  the length of the fight in seconds. Draws do not count as a win for either tower.
- `mean`: average over all simulated fights.
- `std_dev`: how much single fights vary around the mean.
- `std_error`: how uncertain the mean is. More seeds make it smaller.
- `recorded`: the observed result, or `-` if it was not recorded.

A recorded value several `std_dev` away from the mean is unlikely to be due
to chance and points to an inaccurate simulation. This mode exits successfully even if
the results differ. In Rust, call `oakentower_combat::simulate_seeds`.

### Game quirks

The simulator reproduces behavior of the current game that looks unintended,
such as projectiles that do not get faster at 2x speed. List these quirks with:

```sh
cargo run -p oakentower-cli --bin oaken-rs -- --list-quirks
```

Each entry shows the slug, the current behavior, the behavior that was probably
intended, and the last game version in which the quirk was confirmed. All quirks
are active by default. Use `--without-quirk <slug>` to see how a fight would go
without one. To add or remove a quirk, see [Game quirks](../internals/04_quirks.md).

## Check a run record

```sh
cargo run -p oakentower-cli --bin oaken-rs -- check-run <run.otrr> [--fights-dir <dir>] [--report]
# OK run.otrr (game_version=<version>, days=2, steps=24, fights=2, result=Abandoned)
```

Reads a binary [`.otrr` run record](../internals/07_otrr.md), checks it for
contradictions and prints a summary of its contents. An invalid file prints one line
per problem and exits with an error. The command does not simulate the run.

- `--fights-dir <dir>`: Compare the linked fights with the files `<fight_id>.otfr` in
  this folder. The fight after the run can also be in its subfolder `the_oak`. Prints
  the number of links per [status](../internals/07_otrr.md#fights) and one line for every
  link that does not match. Exits with an error if a fight is missing or mismatched,
  but not if a link is unavailable, e.g. because the file is damaged.
- `--report`: Print [how complete the recording is](../internals/07_otrr.md#completeness),
  what was observed on each day, the gaps by reason, and changes that the recorded
  actions do not explain. The report does not affect the exit code.

```sh
cargo run -p oakentower-cli --bin oaken-rs -- check-run <run.otrr> --fights-dir <dir> --report
# OK run.otrr (game_version=<version>, days=2, steps=25, fights=2, result=Abandoned)
# REPORT complete=false cohort=standard gaps=1 transitions=0
# ...
# FIGHTS matched=2 missing=0 mismatched=0 unavailable=0
```

## Write the catalog into one file

```sh
cargo run -p oakentower-cli --bin oaken-rs -- bundle catalog.json
```

Writes the game version and all catalog collections as one JSON file, for
programs without access to the data directory. `Catalog::from_bundle` reads it.
See [API for websites and bots](../internals/12_api.md#catalog-without-files).

## Write the rules into one file

```sh
cargo run -p oakentower-cli --bin oaken-rs -- rules rules.json
```

Writes shop odds, Luck per day, slot values, the support of every ability and slot, the game quirks and
the rules of all modules as one JSON file. The same version always writes the same bytes.
See [Static rules](../internals/12_api.md#static-rules).
