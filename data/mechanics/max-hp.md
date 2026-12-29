# Max HP

A run starts at level 1 with 500 max HP, or 400 with Gambit or Risky Business.
Levels, encounters, potions and some items raise it.

## Level-ups

The gain of a level-up depends on the new level `L` and the current max HP `H`:

```text
t       = min((L - 1) / 7, 1)
share   = 0.2 + 0.72 * t
falloff = 4 - 1.7 * t
gain    = round(20 + H * share * (20000 / (20000 + H)) ^ falloff)
```

`share` and `falloff` stay the same from level 8 on. Halves round to the even
number. Two rules lower the gain around 20000 max HP:

- **Crossing 20000:** the part of the gain that pushes max HP above 20000 is
  halved and rounded.
- **From 20000 on:** the first level-up adds at most 2000. This limit drops by 75
  with each further level-up, down to 1200.

For example, level 2 raises 500 to 658, and level 3 raises 658 to 916.

## Encounters and Holy Water

| Day | Source | Max HP |
| ---: | --- | ---: |
| 3 | Priest, Healing Touch | +85% of the current value |
| 3 | Priest, Blessing | +300 |
| 8 | Cleric, Lifesurge | +2000 |
| 8 | Cleric, Vitality | +2500 |
| 11 | Bishop, Exaltation | +7000 |
| 11 | Bishop, Benediction | +6500 |
| 14 | Fountain, Holy Water | +15000 when used |

HP potions, Mint Drop, a blessing of King Midas, the Vitality Slot and items such
as Lightblade raise max HP too.

## Order

A level-up uses the max HP at that moment, so the order of level-ups and rewards
matters. Starting from 658 max HP at level 2, Healing Touch before level 3 gives
1638. Level 3 before Healing Touch gives 1695.

## Evidence

23 recorded Casual runs show level and max HP after every action. 21 of them are
complete, 2 have a gap. All 203 level-ups, from level 2 to 13, and all 74 rewards
match the rules above: Healing Touch 23 times, Lifesurge 11, Vitality 12,
Exaltation 21 and Holy Water 7.

Single recorded towers also match the start with Gambit, Blessing, Benediction
and level 14.

The final max HP of one tower cannot verify the formula, because it does not show
which potions or items raised max HP, or when.
