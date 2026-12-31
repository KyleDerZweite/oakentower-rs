# Run state and rules

[`oakentower-environment`](../../crates/environment) holds the state of a run
and its rules outside of shop offers, reward rolls and fights: economy, day
order, encounters, perks, potions, candy, slots and lives.

`RunState::new` starts a run and `RunState::apply` carries out one `Action`.
An action that is not allowed returns a `RunError` and changes neither the
state nor the random stream. A clone of the state and of the random stream
continues exactly like the original.

## Atomic actions and item IDs

One player action is one transaction. `RunState::apply` first makes every check that
needs no change. It then clones the state and the random stream, and every later step
works on those clones. The clones are copied back only after the whole action succeeds.
`RunState::buy` and `RunState::take_offer` use the same staging through
`in_shop`, and encounter options validate costs and targets with
`Context::check` before any effect runs.

After an error the caller sees exactly the state and stream from before the
action: gold, `pending`, `next_id`, every item and product ID, and the random
position are unchanged. Draws, allocated IDs and removed products inside the
failed attempt are discarded with its clones, so the next action continues from
the same state. The failure-injection tests in
[`crates/environment/tests/atomic.rs`](../../crates/environment/tests/atomic.rs)
cover a draw that fails in a transformation, allocations and merges before a
late new-day failure, a chest that fails after its product was removed, and a
wheel price increase before an unaffordable spin.

Items and products share one `next_id` counter. IDs are never reused.

| Mechanic | ID result |
| --- | --- |
| Merge | The anchor copy keeps its ID. For a purchase, reward or potion the anchor is the copy just gained, so the result keeps the newest copy's ID. Consumed copies and their IDs disappear. A chained merge keeps the same survivor through every star. |
| In-place upgrade (`add_star`, Starlight Potion, wishes, paid upgrades) | The item keeps its ID. |
| Transformation (Morph Potion, Wild Slot) | The old ID is retired and the replacement gets the old `next_id`; `next_id` then advances by one. Star and slot stay. |
| Merge chest or other product | Takes the next shared ID, so a merge can advance `next_id` while the item count falls. |

`Run` in [`oakentower-run`](11_run_loop.md) adds the open shop, potion shop,
frozen offers, type reads and Hoard flag. Its `apply` stages shop creation,
rerolls and fight settlement on local clones and commits the run fields together
with the state. Purchases commit the state first and remove the shop offer only
afterwards. The same all-or-nothing guarantee therefore covers the whole run,
including the run-only fields. See
[`crates/run/tests/atomic.rs`](../../crates/run/tests/atomic.rs).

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

From recorded runs:

- Max HP. All 203 level-ups and 74 rewards in 23 runs match, see
  [Max HP](../../data/mechanics/max-hp.md#evidence).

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

`level_up_max_hp` implements the [max HP rules](../../data/mechanics/max-hp.md).
`RunState::levels_past_cap` counts the level-ups from 20000 max HP on, because
each of them lowers the limit of the next one.

### Reusable economy calculations

The fixed economy is callable without a `Run`. The free functions in
[`economy.rs`](../../crates/environment/src/economy.rs) take only their arguments:

| Calculation | Entry point |
| --- | --- |
| XP needed for the next level | `economy::xp_for_next_level(level)` |
| Gold to buy the missing XP | `economy::level_price(level, xp)` |
| One level transition (threshold, XP, level, income) | `economy::level_up_once(&mut level, &mut xp, &mut income)` |
| Max HP after a level-up | `economy::level_up_max_hp(max_hp, level, levels_past_cap)` |
| Max HP after a percent change | `economy::change_max_hp_by_percent(max_hp, percent)` |
| Sell value of an item | `economy::sell_value(price)` |
| Lives lost on a fight day | `economy::lives_lost(day)` |
| Luck scheduled on a day | `economy::scheduled_luck_gain(day, luck)` |
| Cost of XP training | `economy::Training::cost(level, xp)` |
| Atomic training payment | `economy::purchase_training(&mut gold, level, xp, training)` |
| Rounded fight reward totals | `economy::FightRewards::round(hp, shock, gold)` and `apply(...)` |

The fixed numbers are public constants in the same module: `START_GOLD`, `START_INCOME`,
`INCOME_PER_LEVEL`, `START_MAX_HP`, `START_LIVES`, `MAX_LIVES`, `MAX_LUCK`, `DAILY_XP`, `LOSS_XP`,
`WIN_XP`, `XP_PACK`, `WIN_TROPHIES` and `ENDLESS_LAST_DAY`.

[`Progress`](../../crates/environment/src/progression.rs) bundles the moving fields (`day`, `level`,
`xp`, `gold`, `income`, `max_hp`, `levels_past_cap`, `shock_damage`) for a program that owns its own
multi-day loop:

- `Progress::new` starts at day 1, level 1, 0 XP, 55 gold, 45 income and 500 max HP.
- `gain_xp(amount)` runs every reached level with the same transition as `RunState`.
- `buy_training(Training::XpPack | Training::Level)` pays and grants the XP atomically. A rejected
  purchase leaves gold and XP unchanged.
- `next_day(won)` advances the day, pays the current income and grants the daily 4 XP plus 8 for a win
  or 4 for a loss. This is the economy-only subset of the new-day order below.
- `apply_fight_rewards(FightRewards)` adds the rounded gold, max HP and Shock damage of a finished
  fight. It changes no win, loss, life, trophy or day.

The XP action, the two training actions and `Run::settle` call these same `economy` functions, so the run
and a custom loop share one copy of each rule. The full new-day order (encounters, perks, items, slots
and the encounter XP) and the shop, potion shop, frozen offers, rereads and Hoard flag stay in
[`oakentower-run`](11_run_loop.md). The JSON form is the
[`progression` endpoint](12_api.md#progression) of the API.

### Stars without a merge

Starlight Potion, Crownforge Brew, the upgrades of Enchanter and Master Alderos,
and Celestia's wish add a star to a single item. The item gains its plain stats
once more for the first star, twice for the second and four times for the third.
Its price doubles, except for a Goblet, which gains 10, 20 or 40.

Copies merge as soon as there are enough, by the rules of
[merges](09_rewards.md#merges). Locked copies merge too, and the item that stays
keeps its own lock. If there are more copies than needed, the first ones in the
game's list of items are used up. Here that list runs from the oldest to the
newest, which is an assumption. Merges at the start of a day and after a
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

A slot with a daily effect does nothing on the morning it is gained. Leaving the
shop changes no items.

## Slot bonuses

A fixed bonus depends only on the current day of the run, not on when or how
often the player got the slot. A new slot starts at the value of the day, and all
slots of a kind grow on the same days. This is verified for the version in
[GAME_VERSION](../../GAME_VERSION), with one exception below.

| Slot | Bonus | Day 9 |
| --- | --- | ---: |
| Damage | `8 + 3 * floor(day / 3)` | 17 |
| Shield, Heal | `10 + 5 * floor(day / 3)` | 25 |
| Burn, Poison | `1 + 2 * floor(day / 4)` | 5 |
| Bleed, Shock | 2 | 2 |
| Crit | 25 | 25 |

The Poison Slot that the Toxic perk gives on day 4 grows one day earlier. Recorded
players with this perk have 5 Poison from day 7, 7 from day 11 and 9 from day 15.
Their other slots, the Poison Slots of players with other perks and all recorded
opponents follow the table. The simulator uses a recorded amount as it is, but its
own calculation follows the table here too, so it is 2 Poison too low on days 7,
11 and 15 for such a player.

The Frog Slot and the Lifesteal Slot are unused artwork. They have no effect and
no encounter, perk or reward gives them, so their records have
`availability: "unobtainable"` and the catalog rejects effects that name them.
Frog Idol and Lifesteal on items are separate mechanics.

## Turning items

Packing Lesson, the second option of Backpack Girl, allows the player to turn
items for the rest of the run. Before that, `Action::Turn` returns
`RunError::Locked`.

- While holding an item, the right mouse button or Tab turns that item a
  quarter clockwise. The game allows this outside of fights, The Oak, the inventory, the
  history and the favorites, while the game is not paused and no discovery is open.
- Every item can be turned. It only matters for items with a directional ability.
- `Action::Turn` sets the final direction, so one action stands for up to three
  turns in the game.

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
| 14 | A fountain that gives Holy Water |
| 18 | Shady Dealer, in a ranked run that goes on as an endless run |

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
  owned item as target. The list is empty if the option gives nothing.
- `blessings[].effects`: King Midas offers 2 of 10.
- `start`, `on_days`, `on_level`: when a perk gives its effects.

The text of an option is in the locale files under `<locale_key>Text`. A
`side_event` depends on what the player hits, see [side events](#side-events).

`rule` effects are flags in `RunState::rules` that the shop, chests or fights
read. Potions and candy are matched in
[`potions.rs`](../../crates/environment/src/potions.rs).

Only these effects act during a fight. All others change the tower before it.

| Effect | Source |
| --- | --- |
| `heal_can_crit` | Chosen |
| `shield_can_crit` | Turtle |
| `fight_shield` | Heavy Armor |
| `shock_damage` | Electric, Thunder Potion |

Chests, presents and discoveries put their offers into `RunState::pending`. The
player takes one of them. Rare Find, Foreshadowing and Refreshments offer three
entries of a pool, which takes 16 words per entry. Effects that need the shop
wait there too, and the player cannot leave the shop before they are resolved.
[`oakentower-run`](11_run_loop.md) resolves them together with the shop.

The Holy Water of the fountain cannot be refused. The shop opens only after the
player took it.

Two items are implemented differently from their text. A Wicked Staff with 2 stars gains 15 damage
per potion, not 20. A Candle gives 3, 6 or 12 damage per wax with 0 to 2 stars,
not 2, 4 or 8.

### One Trick

Each owned item counts once for each of its thematic Types, including added
ones. Weapon Types do not count. A Type that a merged item got from several
copies counts once per copy. The Type with the highest count wins. One draw of 2
words decides between tied Types, and is also made for a single winner.

The offers come from the item list of that Type in
[`data/shop-pools`](../../data/shop-pools), from Common to Legendary, which takes
16 words per item. Without any thematic Type, the neutral items are used and the
draw between Types is left out.

### Random perk

A run draws one of the four chosen places with 2 words. If all four are empty or
`perk0`, it draws one of the unlocked perks instead. Next to other choices, an
empty place stays in the draw and gives a run without a perk.

## Side events

The outcome of two events depends on the player, so the caller passes it in.
`Run::legal_actions` lists the possible prizes and an empty fruit game. These are
not choices of the player.

| Event | Rule | Actions |
| --- | --- | --- |
| Fruit game of Katya | 10 seconds. A lemon gives 1 gold, a lime 2. A bomb takes 3 gold, or nothing if the player has less. The chosen weapon stays | `FinishFruitGame` |
| Prize wheel of Nicholas | The first spin costs 8 gold, each further one 3 more. The player can leave at any time | `SpinWheel`, `LeaveWheel` |

A quarter of what flies in the fruit game are bombs. `FinishFruitGame` pays the
fruit before the bombs, which only matters if the gold runs out during the game.

`WheelPrize` lists the prizes. The avatar is only for the profile. Once the
profile has it, 3 multicast for a random owned item take its place, which takes 2
words.

Two other options change nothing in the run:

- The Shady Dealer trades rating. The player loses a third of the rating that a
  run with 10 trophies would change, and gains twice the loss on day 23. The flag
  `rating_trade` tells the caller that the player took it.
- The Witch Bargain of Mr. Spook promises two Witch items but gives none in this
  version.

## Passing

Only Duos has a pass, and every item that reacts to it only appears in Duos. A
solo run never needs these rules. There is no action for them, so a run with
`RunSetup::duos` leaves them out.

A pass costs 3 gold. After the third paid pass of a day, each one costs 2 more
than the one before. A pass changes items on the tower and in the inventory, in
this order:

| Item | 0 stars | 1 star | 2 stars | 3 stars |
| --- | --- | --- | --- | --- |
| King's Shield | 4 Shield | 8 Shield | 16 Shield | 16 Shield, 16 Heal |
| King's Blade | 2 damage and crit | 4 damage and crit | 8 damage and crit | Damage equal to half its crit |
| King's Bow | 0.1 s faster | 0.2 s faster | 0.5 s faster, 1 damage | 1 damage for every owned Bow |
| Whetstone | One stack for 5 damage | One stack for 5 damage | One stack for 5 damage | 10 damage, no stack needed |

The damage of all Whetstones is added up and goes to every owned item. A Glass
Knife triggers passes when it is gained. No other effect at the end of the shop
was found.

### Shards

A passed colored Shard is used up and helps the teammate. The amount depends on
the Shard potency `B` of the teammate who receives it, which starts at 0. These
rules are verified for the version in [GAME_VERSION](../../GAME_VERSION).

| Shard | Gives |
| --- | --- |
| Blue | `1 + B` cheap rerolls |
| Dark | `2 + B` damage for each owned item |
| Green | `200 + 25 * B` max HP up to the HP cap, then a full heal |
| Orange | `15 + B` gold |
| Purple | `8 + 4 * B` XP |

The item text of the Green Shard counts only 20 max HP per potency. The effect and the
text in the shop use 25.

- Each activation of a Prismatic Shard gives the teammate 1, 2, 3 or 4 potency
  at 0, 1, 2 or 3 stars. A Flask of Shards gives 1.
- Passing a colored Shard does not raise potency.
- Copies of a colored Shard do not merge. Prismatic Shards do.

The amounts are in `pass_effect` of the [item records](06_item_schema.md), and the
potency is in [`shards.rs`](../../crates/environment/src/shards.rs).

## Unknown

- The chance of each prize of the wheel. It depends on how the wheel comes to a
  stop.
- How much fruit appears in one fruit game.
- Whether the first copies in the list of items are the oldest. A recorded merge
  with more copies than needed, all with different stats, would show it.
- Whether a Glass Knife triggers its passes again after a merge.

The game also draws from the same random stream for effects on screen. These
draws are left out, so a seed does not reproduce a whole recorded run.
