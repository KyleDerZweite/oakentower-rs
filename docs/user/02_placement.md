# Find the best placement

`oakentower-search` simulates every way to place up to six items on a tower
and returns the layout with the best score. It is a Rust library without file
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
[fight record](../internals/02_otfr.md#starting-state) belong into `further_stats`.

## Score

`report.current` scores your board. `report.best` scores the best layout found.
All values are damage per second at 1x speed against a target that never acts.
Sudden Death damage is excluded.

| Value | Meaning | Default weight |
| --- | --- | --- |
| `burst_dps` | Seconds 0 to 10 | 0.5 |
| `sustained_dps` | Seconds 10 to 30 | 0.5 |
| `carry_gain` | Extra DPS from permanent gains in a repeat of the same fight | 0.25 |

The first pass simulates every distinct layout for 20 seconds. The second pass
simulates the top 24 layouts for 30 seconds with 32 shared seeds. A tower with six
different items has 720 layouts and takes about a second in a release build.

`Search` runs the same steps one by one, for a progress bar, a stop button or several threads:
`screen` scores one layout, `finish` compares the best ones. The [API](../internals/12_api.md#placement)
offers them in blocks.

Shield and healing do not count toward the score.

## Rotation

Directional items such as Time Pendant target the slot they face. The search
rotates them only if the board has a perk listed in
`SearchConfig::rotation_perks`. That list is empty by default because no perk of
the catalog turns items. Packing Lesson, an option of Backpack Girl, does. Add its ID
`backpack_girl2` to both lists to enable rotation. The API does this by itself. See
[Turning items](../internals/10_run.md#turning-items) for the rules.

## Warnings

Read `report.warnings` before you trust a result. It names every item, slot
and perk whose effect is missing from the score. A few item abilities are still
missing, such as Wild Magic. Midas' Goblet needs a `price`, and Moon Knife
with 3 stars needs a level.
