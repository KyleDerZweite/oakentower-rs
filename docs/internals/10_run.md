# Run state and rules

[`oakentower-environment`](../../crates/environment) holds the state of a run
and its rules outside of shop offers, reward rolls and fights: economy, day
order, encounters, perks, potions, candy, slots and lives.

`RunState::new` starts a run and `RunState::apply` carries out one `Action`.
An action that is not allowed returns a `RunError` and changes neither the
state nor the random stream. A clone of the state and of the random stream
continues exactly like the original.

## What recorded shops confirm

These rules match recorded shops and are covered by tests:

- A run starts with 55 gold at level 1 with 0 XP.
- A new day gives `40 + 5 * level` gold. 45 different recorded changes of day
  match exactly.
- A new day gives 8 or 12 XP. In one run it gave 28, which fits 16 more from
  the Elder.
- Level `n` needs `48 + 4 * n` XP. 1 gold buys 1 XP, and a full level can be
  bought at once.
- All seven recorded runs that reach day 3 have 10 gold more than the income
  there, which fits Healing Touch.
- A Treasure Chest sold for 28 gold and its Goblets for 10 each.

The recordings show neither the result of a fight nor the chosen encounter,
perk or potion.

**Everything below is not yet confirmed by a recording.**

## Economy

| Rule | Value |
| --- | --- |
| Start | 500 max HP, 10 lives, 45 income |
| Each new day | 4 XP |
| Win | 1 trophy, 8 XP |
| Loss | 4 XP. 1 life on days 1 and 2, 2 on days 3 and 4, then 3 |
| End | Won with 10 trophies. Lost when the lives run out a second time |
| Endless | Trophies do not end the run. It ends after day 100 |
| Luck | 1 on day 3, 2 on days 8 and 11, 5 on days 16 and 20, up to 25 in total |
| Sell an item | Half of its current price, rounded up |
| Sell a chest | 15 gold, Epic 20, Legendary 25 |

Potions, candy and slots cannot be sold. The price of an item grows with each
star, so a merged item sells for more.

Each level raises max HP by a share that grows up to level 8 and shrinks as
max HP rises. See `level_up_max_hp`.

## Order of a new day

1. Pandora's Slots copy their item, then Hex Slots add a debuff.
2. The day goes up and the encounters are drawn.
3. From day 7, a perk can merge two items with 2 stars.
4. The perk gives its effects of the day.
5. Income, 4 XP and scheduled Luck.
6. On day 11, wished items get their third star.
7. Goblet, Turnbound Ring, Elven Shield and Potion Belt change, on the tower
   and in the inventory.
8. Free rerolls and max HP from encounters.
9. Midas, Time and Wild Slots change their item.
10. XP for the result of the fight, then daily XP from encounters.

A slot gained on a morning does nothing on that day. Leaving the shop changes
no items.

## Encounters

Each encounter has a `schedule` and two `options` in
[`data/encounters`](../../data/encounters/README.md).

| Day | Encounters |
| ---: | --- |
| 3 | Priest |
| 4 | 2 of 8 |
| 6 | 2 of 8 |
| 8 | Cleric |
| 9 | 2 of 7 |
| 11 | Bishop |
| 14 | A fountain that offers Holy Water |
| 18 | Shady Dealer, if enabled for the run |

A drawn day mixes its list, which takes 16 words per encounter, and takes from
the end. The Gathering perk takes a third one from the same draw.

When the lives run out for the first time, Miriel appears instead and gives 2
lives. The encounters of the day follow. From then on the schedule runs one
day late, so the encounters of the same day can come twice in a row.

Mr. Spook and Nicholas have effects but are never drawn (`schedule` is null).

## Effects

Encounters and perks share one list of typed effects, `RunEffect`:

- `options[].effects`: applied when the player chooses the option. Some need an
  owned item as target.
- `blessings[].effects`: King Midas offers 2 of 10.
- `start`, `on_days`, `on_level`: when a perk gives its effects.

`rule` effects are flags in `RunState::rules` that the shop, chests or fights
read. Potions and candy are matched in
[`potions.rs`](../../crates/environment/src/potions.rs).

Effects that need the shop, a chest or a merge are not guessed. They wait in
`RunState::pending`, and the player cannot leave the shop before the caller
has resolved them.

Two items are implemented differently from their text. A Wicked Staff with 2 stars gains 15 damage
per potion, not 20. A Candle gives 3, 6 or 12 damage per wax with 0 to 2 stars,
not 2, 4 or 8.

## Unknown

- How `perk0` is resolved next to other chosen perks. A second draw is assumed.
- When the Shady Dealer is enabled.
- Results of the side events: the fruit game, the prize wheel, the rating trade
  and the items of the Witch Bargain. They stay `Pending::SideEvent`.
- Whether the player can refuse the Holy Water.
- The order of the item pools at the start of a run. The caller passes them in
  `RunSetup::pools`.

The game also draws from the same random stream for effects on screen. These
draws are left out, so a seed does not reproduce a whole recorded run.
