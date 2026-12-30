# Ranked Rating

The Ranked rating change depends on **trophies won** (0-10), rating band at match end, and bonus modifiers.

The calculation first adds 100 to your stored rating. This adjusted rating selects the rank and is the baseline for the result. The base rating change then depends on that rank and trophy count. The entries in each row below correspond to 0 through 10 trophies.

| Rank | Rating band | Delta at trophies 0..10 |
| --- | --- | --- |
| Bronze | 0-999 | -100, -68, -46, -5, 4, 13, 30, 48, 66, 83, 100 |
| Silver | 1,000-1,999 | -100, -71, -47, -28, -13, 0, 18, 36, 53, 70, 88 |
| Gold | 2,000-2,999 | -100, -75, -54, -36, -22, -9, 7, 22, 38, 56, 75 |
| Emerald | 3,000-3,999 | -100, -76, -57, -40, -26, -14, 0, 13, 27, 43, 62 |
| Diamond | 4,000-4,999 | -100, -79, -61, -45, -31, -19, -7, 7, 20, 35, 53 |
| Master | 5,000-5,999 | -100, -81, -65, -50, -37, -25, -14, 0, 10, 27, 41 |
| Grandmaster | 6,000+ | -100, -83, -69, -58, -45, -34, -24, -12, 6, 14, 23 |

## Modifiers

- **Opponent rating:** The comparison uses `ceil(total opponent rating / run day)` minus your adjusted rating. If this difference exceeds 500, positive changes are multiplied by `1.2` and negative changes by `0.8`. If the difference is below -500, those multipliers reverse. The scaled change is rounded.
- **Random perk:** Selecting a fully random perk (with all required perks unlocked) adds a `+20%` bonus.
- **Random packs:** Selecting random packs adds another `+20%` bonus.
- **Bonus stacking:** Both random bonuses apply additively (`1.0 + 0.2` each) to increase positive changes and reduce negative changes, with rounding after the bonus calculation.
- **Loss prevention / Duos:** Duos shop or waiting-ready states and loss-prevention branches can set the modified change to zero.

The final rating is the adjusted rating plus the modified change, with a minimum of 100.

## Example

At a stored rating of 1,000, the adjusted rating is 1,100, which selects Silver. With 6 trophies, the table gives `+18`. With no modifiers or special branch, the final rating is 1,118 (a total increase of 118 from the stored rating).
