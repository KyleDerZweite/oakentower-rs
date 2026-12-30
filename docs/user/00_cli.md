# Run the CLI

The CLI is one program, `oaken-rs`. It does not need a game installation.

- **Release binary:** download the archive for Linux or Windows (x86_64) from the
  [releases](https://github.com/KyleDerZweite/oakentower-rs/releases) and run `oaken-rs`.
  The catalog is embedded, so it needs no other files.
- **From source:** use stable Rust from the workspace root and replace `oaken-rs` in the
  examples with `cargo run -p oakentower-cli --bin oaken-rs --`. Add `--release` after
  `run` for `optimize` and many fights.

`oaken-rs --help` lists all commands, and `oaken-rs <command> --help` the options of one.

## Choose the catalog

Commands that need game data use the first catalog in this order:

1. `--data-dir <dir>`: a directory with `GAME_VERSION` and `data/`. Works with every command,
   but `combat`, `shop` and `check-run` need no catalog and ignore it.
2. The environment variable `OAKEN_DATA_DIR`, with the same contents.
3. The repository checkout the binary was built from, then the current directory.
4. The catalog embedded in the binary at build time.

An invalid directory in the first two is an error. The CLI does not fall back to the next one.

## Pass input and read output

`optimize`, `build-code`, `fight` and `api` share these conventions:

- `--json <data|file|->`: inline JSON, the path of a file, or `-` for stdin. Text that starts
  with `{` or `[` is read as JSON, anything else as a path. `build-code decode` takes a code instead.
- `--format <text|json>` (`-f`): output format, `text` by default. `api` always prints JSON
  and does not have this option.
- Results go to stdout. Errors, and warnings or notes that are not part of the result, go to stderr.
- Only one input of a command can be `-`.
- Exit code 0 means success. 1 is an error in the input or simulation, and 2 usually an error in
  the arguments, such as an unknown option.

Put build codes in quotes, because they can contain characters that the shell interprets.

JSON uses the types of [`oakentower-api`](../internals/12_api.md), such as `Tower`,
`DecodedTower`, `PlacementSetup` and `FightSetup`. The output of `build-code decode` is
therefore valid input for other commands:

```sh
oaken-rs build-code decode '<build-code>' --format json | oaken-rs optimize --json -
oaken-rs build-code decode '<build-code>' --format json | oaken-rs fight --json - --oak
```

## Find the best item order

```sh
oaken-rs optimize '<build-code>'
oaken-rs optimize '<build-code>' --day 7 --rival '<rival-code>'
oaken-rs optimize --json tower.json --oak --format json
```

Tries every order of the items on a tower and prints the current order, the best one and their
scores. By default, the goal is damage to a target that never acts. See
[Find the best placement](02_placement.md) for the goals and scores.

- `[build-code]`: a build code, a file with a code or tower JSON, or `-` for stdin. Cannot be
  combined with `--json`.
- `--json <data|file|->`: a `PlacementSetup`, a `DecodedTower` or a `Tower`.
- `--day <day>`: day of the run. Defaults to the day in the JSON, then the day estimated from
  the build code, then 1.
- `--rival <code|json|file|->`: find the order that wins most often against this tower.
  Replaces the rival in the JSON.
- `--oak`: find the most damage to the Oak, in the first 30 seconds and in total. Ignores a
  rival in the JSON and cannot be combined with `--rival`.
- `--packs <id,...>`: active packs, separated by commas. Replaces the packs in the JSON.
- `--speed <1|2>`: speed setting of the game. Defaults to the speed in the JSON, then 1.
- `--fps <60|90|120>`: frame rate setting of the game. Defaults to the one in the JSON, then 60.

With `--format json`, the result is `Placements`, or `OakPlacements` with `--oak`. Warnings
about a build code are then on stderr. Without any input, the command prints its help.

## Read and write build codes

```sh
oaken-rs build-code decode '<build-code>'
oaken-rs build-code decode - --format json < code.txt > tower.json
oaken-rs build-code encode --json tower.json --date 2026-07-09
```

`decode` shows the tower in a code that was copied from the game, the values of the run, an
estimated day and warnings about anything missing or unclear. It takes the code itself or `-`
for stdin, but not a file path. With `--format json`, it prints a `DecodedTower`.

`encode` writes a tower as a build code:

- `--json <data|file|->`: a `Tower`, a `DecodedTower` or an `EncodeRequest`. The `date` of the
  request can be left out. Without `--json`, the command prints its help.
- `--date <YYYY-MM-DD>`: date in the code. Defaults to the date in the JSON, then today in UTC.
- `--format json`: print `{"code": "..."}` instead of only the code.

Not every value of a tower fits in a code. See [Build codes](../internals/12_api.md#build-codes).

## Simulate a fight

```sh
oaken-rs fight '<player-code>' '<opponent-code>' --day 7
oaken-rs fight '<player-code>' --oak
oaken-rs fight --json tower.json --opponent '<opponent-code>' --seeds 1000
```

Prints the winner, duration, remaining HP and Shield, and the damage of each item.

- `[player] [opponent]`: each a build code, tower JSON, a file with either, or `-` for stdin.
- `--json <data|file|->`: a `FightRequest`, a `FightSetup`, a `DecodedTower` or a `Tower`. The
  last two only set the player, so add `--opponent` or `--oak` and leave out `[player]`.
  A `PlacementSetup` also only sets the player: its day, packs, rival and speed are ignored.
- `--opponent <code|json|file|->`: the opponent, instead of the second argument.
- `--oak`: fight against the Oak. Cannot be combined with another opponent argument.
- `--day <day>`: day of the run. Defaults to the day in the JSON, then the day estimated from
  the player's build, then 1.
- `--packs <id,...>`: active packs, separated by commas. Replaces the packs in the JSON.
- `--speed <1|2>`: speed setting of the game. Defaults to the speed in the JSON, then 1.
- `--fps <60|90|120>`: frame rate setting of the game. Defaults to the one in the JSON, then 60.
- `--seed <seed>`: seed of the random numbers. Defaults to the one in the JSON, then 0.
- `--seeds <n>`: number of fights to simulate (default 1). With more than one, the command
  prints win rates and averages. All fights use different random numbers derived from `--seed`.
  If the JSON contains a fixed random state, `--seed` is required.
- `--without-quirk <slug>`: simulate without one [game quirk](#game-quirks). Repeat the option
  to turn off several. Quirks disabled in the JSON stay disabled.

Builds and options on the command line replace those of a `FightRequest` or `FightSetup`.
With `--format json`, the result is a `FightTrace` for one fight and a `FightTally` for several.
Without a player or `--json`, the command prints its help.

## Call the JSON API

```sh
oaken-rs api --list
oaken-rs api fight.rules
oaken-rs api build_code.decode --json '{"code": "<build-code>"}'
oaken-rs api fight.run < request.json
```

Runs one endpoint of [`oakentower-api`](../internals/12_api.md), with the same names as in the
[WASM package](../internals/14_wasm.md).

- `<endpoint>`: name of the endpoint, such as `shop.start`. Without it, the command prints its help.
- `--json <data|file|->`: the request. Defaults to stdin. `static_rules` and the endpoints that
  end in `.rules` need no request and do not read stdin.
- `--list`: print the names of all endpoints, one per line.

On success, stdout has the result as one line of JSON and the exit code is 0. If the call fails,
stdout stays empty, stderr has the error as JSON and the exit code is 1:

```json
{"code":"invalid_input","message":"unknown endpoint 'shop.nothing'"}
```

Mistakes in the command line itself, such as an unknown option, give plain text and exit code 2.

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
  for loading item metadata. See [Choose the catalog](#choose-the-catalog).
- `--tol <f64>`: Floating-point comparison tolerance (default 1e-6).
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
