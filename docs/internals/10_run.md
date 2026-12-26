# Run state and rules

[`oakentower-environment`](../../crates/environment) holds the state of a run
and its rules outside of shop offers, reward rolls and fights: economy, day
order, encounters, perks, potions, candy, slots and lives.

`RunState::new` starts a run and `RunState::apply` carries out one `Action`.
An action that is not allowed returns a `RunError` and changes neither the
state nor the random stream. A clone of the state and of the random stream
continues exactly like the original.

## What recordings confirm

The recordings are from the version in [GAME_VERSION](../../GAME_VERSION). Tests
cover all of these rules.

From recorded shops:

- A run starts with 55 gold at level 1 with 0 XP.
- A new day gives `40 + 5 * level` gold, and 8 XP after a loss or 12 after a win.
- Level `n` needs `48 + 4 * n` XP. 1 gold buys 1 XP, and a full level can be
  bought at once.
- An item sells for half of its price, rounded up: 13 for 25, 18 for 35.
- A Treasure Chest sells for 28 gold and leaves two Goblets for 10 each.
- 13 runs have a day that starts with 45 more gold than the income. In all of
  them it is exactly the day on which the lives run out, if every loss costs the
  lives below and Lifesurge gave 2 lives on day 8. That fits Miriel. The
  recordings do not show lives, results or choices themselves.

From recorded fights:

- Max HP per level. 127 of 160 recorded towers have a max HP that follows
  exactly from levels, Priest, Cleric, Bishop and Holy Water in some order. They
  cover levels 1 to 14, values above 20000, the start with 400 max HP from
  Gambit, and both options of Priest, Cleric and Bishop. The other towers may
  have used potions or slots, which the recordings do not show.

**Everything else below is not yet confirmed by a recording.**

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

Potions, candy and slots cannot be sold.

### Max HP per level

A new level adds `20 + hp * share * (20000 / (20000 + hp)) ^ falloff`, rounded.
`share` goes from 0.2 at level 1 to 0.92 at level 8, and `falloff` from 4 to 2.3.
Because the gain depends on the current max HP, the order of levels and rewards
matters: Healing Touch at level 2 and then level 3 gives 1638, the other way
round 1695.

What a level adds past 20000 counts half. From 20000 on, a level adds at most
2000, and 75 less for each further level, down to 1200. See `level_up_max_hp`.

### Stars without a merge

Starlight Potion, Crownforge Brew, the upgrades of Enchanter and Master Alderos,
and Celestia's wish add a star to a single item. The item gains its plain stats
once more for the first star, twice for the second and four times for the third.
Its price doubles, except for a Goblet, which gains 10, 20 or 40.

Copies merge as soon as there are enough, by the rules of
[merges](09_rewards.md#merges). Merges at the start of a day and after a
Starlight Potion give no chest.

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

An encounter appears once per run, except after a revival. When the lives run
out for the first time, Miriel appears instead and gives 2
lives. The encounters of the day follow. From then on the schedule runs one
day late, so the encounters of the same day can come twice in a row.

Mr. Spook and Nicholas have effects but are never drawn (`schedule` is null).

## Effects

Encounters and perks share one list of typed effects, `RunEffect`:

- `options[].effects`: applied when the player chooses the option. Some need an
  owned item as target.
- `blessings[].effects`: King Midas offers 2 of 10.
- `start`, `on_days`, `on_level`: when a perk gives its effects.

The text of an option is in the locale files under `<locale_key>Text`. Options
whose result is not known have a `side_event`.

`rule` effects are flags in `RunState::rules` that the shop, chests or fights
read. Potions and candy are matched in
[`potions.rs`](../../crates/environment/src/potions.rs).

Only these effects act during a fight. All others change the tower before it.

| Effect | Source |
| --- | --- |
| `heal_can_crit` | Chosen |
| `shield_can_crit` | Turtle |
| `fight_shield` | Heavy Armor |
| `deep_freeze` | Deep Freeze |
| `shock_damage` | Electric, Thunder Potion |

Chests, presents and discoveries put their offers into `RunState::pending`. The
player takes one of them. Rare Find, Foreshadowing and Refreshments offer three
entries of a pool, which takes 16 words per entry. Effects that need the shop
wait there too, and the player cannot leave the shop before they are resolved.

Two items are implemented differently from their text. A Wicked Staff with 2 stars gains 15 damage
per potion, not 20. A Candle gives 3, 6 or 12 damage per wax with 0 to 2 stars,
not 2, 4 or 8.

## Unknown

- How `perk0` is resolved next to other chosen perks. A second draw is assumed.
- When the Shady Dealer is enabled.
- One Trick: the order of the item lists per Type, and which Type wins a tie. It
  stays `Pending::DiscoverMostOwnedType`.
- Whether a locked item can merge. Here it does not.
- Which copies merge if there are more than needed. Here the oldest go first.
- Results of the side events: the fruit game, the prize wheel, the rating trade
  and the items of the Witch Bargain. They stay `Pending::SideEvent`.
- Whether the player can refuse the Holy Water.
- The order of the item pools at the start of a run. The caller passes them in
  `RunSetup::pools`.

The game also draws from the same random stream for effects on screen. These
draws are left out, so a seed does not reproduce a whole recorded run.
