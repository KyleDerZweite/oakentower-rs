# Find the best placement

`oakentower-search` simulates every way to place up to six items on a tower
and returns the layout with the best score. It is a Rust library without file
access or threads, so it also compiles to WASM.

```rust
let catalog = TypedItemCatalog::load_from_env_or_sibling()?;
let mut slots = std::array::from_fn(|_| SlotKind::Normal);
slots[3] = SlotKind::Night;
let board = Board {
    day: 7,
    slots,
    items: vec![
        PlacedItem::from_catalog(1, "time_pendant", 0, 0, &catalog).unwrap(),
        PlacedItem::from_catalog(2, "twilights_edge", 1, 1, &catalog).unwrap(),
    ],
    perks: vec!["perk8".to_owned()],
};
let report = optimize(&board, &catalog, &SearchConfig::default())?;
```

Slots are numbered left to right, then top to bottom: `0 1`, `2 3`, `4 5`. Set
`PlacedItem::stats` to the item's current stats, because upgrades from earlier
days change the result. Without file access, build the catalog from JSON
strings with `TypedItemCatalog::from_records`.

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

Shield and healing do not count toward the score.

## Rotation

Directional items such as Time Pendant target the slot they face. The search
rotates them only if the board has a perk listed in
`SearchConfig::rotation_perks`. That list is empty by default because the
pinned catalog contains no rotation perk. Add the perk's ID to enable it.

## Warnings

Read `report.warnings` before you trust a result. It names every item, slot
and perk whose effect is missing from the score. A few item abilities are still
missing: Frog Idol, Midas' Goblet, Wild Magic, Moon Knife (star 3), Poison
Dagger (stars 1 and 2) and the Type-specific buffs of Rainbow Rod (star 1 and
up). The search has no input for the level, the buy price or Shock damage gained
on earlier days.
