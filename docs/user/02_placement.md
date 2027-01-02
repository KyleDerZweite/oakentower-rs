# Find the best placement

`oakentower-search` simulates every way to place up to six items on a tower
and returns the layout with the best score: the most damage, or the most wins
[against a rival](#against-a-rival). The API can also look for the most damage
[against the Oak](#against-the-oak). It is a Rust library without file
access or threads, so it also compiles to WASM.

```rust
let catalog = TypedItemCatalog::load_default()?;
let mut slots: [SlotKind; 6] = Default::default();
slots[3] = SlotKind::Night;
let board = Board {
    day: 7,
    slots,
    items: vec![
        PlacedItem::from_catalog(1, "time_pendant", 0, 0, &catalog).unwrap(),
        PlacedItem::from_catalog(2, "twilights_edge", 1, 1, &catalog).unwrap(),
    ],
    perks: vec!["perk8".to_owned()],
    ..Board::default()
};
let report = optimize(&board, &catalog, &SearchConfig::default())?;
```

Slots are numbered left to right, then top to bottom: `0 1`, `2 3`, `4 5`. Set
`PlacedItem::stats` to the item's current stats, because upgrades from earlier
days change the result. Without file access, build the catalog from JSON
strings with `TypedItemCatalog::from_records`.

`Board` also takes the level, the Shock damage, the packs and the size of each slot bonus. An item takes
gained Types in `granted_types`. Its price, the stone-stacks of Whetstone and other values of a
[fight record](../internals/02_otfr.md#starting-state) belong into `further_stats`. `Board::from_initial` takes all of this over from the start of a fight.

`SearchConfig::speed` is the speed setting of the game, 1 (default) or 2, and
`SearchConfig::fps` the frame rate setting, 60 (default), 90 or 120.

## Score

`report.current` scores your board. `report.best` scores the best layout found. Without a rival,
all values are damage per second at 1x speed against a target that never acts.
Sudden Death damage is excluded.

| Value | Meaning | Default weight |
| --- | --- | --- |
| `burst_dps` | Seconds 0 to 10 | 0.5 |
| `sustained_dps` | Seconds 10 to 30 | 0.5 |
| `carry_gain` | Extra DPS from permanent gains in a repeat of the same fight | 0.25 |

The first pass simulates every distinct layout for 20 seconds (in `optimize`,
large crit-heavy passive boards with more than 256 layouts first run a quick
1-seed, 15-second pass to narrow down to the top `max(4 * finalists, 96)`
layouts). The second pass simulates the top 24 layouts for 30 seconds with 32
shared seeds. Set `SearchConfig::approximate_finish` to allow statistical
Common Random Numbers early stopping in `Search::finish` for passive targets.

`Search` runs the screening and final steps one by one, for a progress bar, a
stop button or several threads: `screen` scores one layout, `finish` compares
the best ones. To split `finish` as well, call `evaluate` for layout 0 and for
each of the `finalists`, then `report`. After a stop, `report` takes those you
have. The [API](../internals/12_api.md#placement) offers them in blocks.

Shield and healing do not count toward the score without a rival.

## Against a rival

The order with the most damage can win fewer fights than one that protects the tower. Set
`SearchConfig::rival` to the tower you want to beat and `Board::max_hp` to your own HP:

```rust
// `initial` is the input of `simulate_seeds`.
let board = Board::from_initial(&initial, &catalog);
let config = SearchConfig {
    rival: Some(initial.opponent.clone()),
    speed: initial.speedup,
    fps: initial.room_speed,
    ..SearchConfig::default()
};
let report = optimize(&board, &catalog, &config)?;
let result = report.best.score.rival.unwrap();
println!("{} {}", result.win_rate, result.hp_lead);
```

The best order is the one with the highest `win_rate`. If two orders win equally often, the larger
`hp_lead` decides: your HP left minus that of the rival, on average, with a fallen tower as 0. The
weights and the DPS values are not used. Every fight runs to its end, with 4 seeds per layout in the
first pass and 32 in the second. This takes two to four times as long as a search without a rival.

`simulate_seeds` with the seeds 0 to 31 gives the same win rate for the same order. Item IDs must be
unique across both towers. Recorded item positions of your own tower are ignored, because the search
moves the items.

## Against the Oak

`Placer::oak_score`, `oak_compare` and `oak_finish` of the [API](../internals/12_api.md#against-the-oak) search
for the order that takes the most HP from the Oak. One search answers two questions:

| Goal | Counts |
| --- | --- |
| `best_opening` | HP the Oak lost in the first 30 seconds of game time |
| `best_total` | HP the Oak lost until your tower fell |

- **30 seconds of game time** is 1,800 ticks at 60 FPS and 1x speed. At 2x, it is 900 ticks, or 15 seconds on your
  clock.
- **Sudden Death counts** for both goals, so the values match a fight against the Oak. If your tower falls
  within the 30 seconds, both values are equal.
- **HP, Shield and healing matter**, because a tower that stands longer deals more damage.
- **Ties** keep your current order. After that, the higher value for the other goal decides.
- **Time limit:** the simulator stops a fight after 7,200 ticks. `unfinished` says how many of the 32 fights
  of a result that affects.

The first pass fights once with every order, or four times if the tower has a lot of crit. The second pass
repeats the best 24 orders for each goal and your current one in 32 fights. An order that is nearly as good
as the best ones can drop out in the first pass, so the search can miss a winner with a very small lead.

Six different items have 720 orders and take a few seconds in a release build. With [rotation](#rotation),
several directional items can make this tens of thousands of orders and more than a minute on one thread.

## Rotation

Directional items such as Time Pendant target the slot they face. The search
rotates them only if the board has a perk listed in
`SearchConfig::rotation_perks`. That list is empty by default because no perk of
the catalog turns items. Packing Lesson, an option of Backpack Girl, does. Add its ID
`backpack_girl2` to both lists to enable rotation. The API does this by itself. See
[Turning items](../internals/10_run.md#turning-items) for the rules.

## Warnings

Read `report.warnings` before you trust a result. It names every item, slot
and perk whose effect is missing from the score. Wild Magic is modelled in
combat and in Oak search when packs are provided, but the standalone placement
search has no shop pools for it and warns when it is present. Midas' Goblet
needs a `price`, and Moon Knife with 3 stars needs a level. Warnings about the
rival start with `rival:`.
