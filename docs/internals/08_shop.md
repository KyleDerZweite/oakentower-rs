# Shops and rerolls

[`oakentower-shop`](../../crates/shop) builds the shop of a day, rerolls it, freezes and sells
offers. The rules describe the version in [GAME_VERSION](../../GAME_VERSION). `RULES` in the crate
lists which of them are confirmed. [Evidence](#evidence) explains how.

## Usage

`ShopCatalog::from_catalog` reads the catalog once. `RunPools::new` builds the item pools from the
active packs. A `ShopContext` holds level, day, owned items and `ShopModifiers` for perks, contracts
and encounters. The caller keeps the random stream, a `TypeReads` and the `RerollCredits`.

- `Shop::open_day` creates the free shop at the start of a day.
- `Shop::reroll_price` and `Shop::reroll` price and replace the offers.
- `Shop::set_frozen` freezes an offer. Pass `Shop::frozen` to the next `Shop::open_day`.
- `Shop::buy` removes an offer. Its `price` is what the player pays.

Gold, experience and inventory belong to the caller. `RunPools::items` also serves
[presents and chests](09_rewards.md).

## Pools

Each rarity has its own pool: the neutral items, then the active packs in a fixed order. An item of
several packs enters once, with the first of them. [`data/shop-pools`](../../data/shop-pools/README.md)
stores all lists in that order. The order matters, because it decides which item a roll hits.

## One ordinary offer

The offers are created one after another. Each one uses the random stream in this order:

| Step | Words |
| --- | --- |
| Shuffle fresh copies of the Common, Rare, Epic and Legendary pools: eight swaps per item | 16 per item |
| Rarity: whole number from 1 to 100 against the shop odds | 2 |
| Item at level 1: whole number below the pool size | 2 |
| Item from level 2 on: weighted pick | 1 |
| Trick or Treat: 1 in 11 for a Blueberry Burst, if the encounter is active | 2 |
| Presents: 1 in 14 for a present, then one of 14 entries, if the encounter is active | 2, then 1 |
| Phase of the hover animation | 1 |
| Salesman: 1 in 4 for a sale, if the contract is active | 1 |
| Speed of the hover animation | 2 |

From level 2 on, items are preferred if the player owns items of the same pack. Every owned item in
the tower or pouch counts once, or three times if it has stars, up to four in total. Neutral does not
count. Four units multiply the chance by about 1.5 to 1.7 before all weights are normalized.

The game client looks up the packs of an item once per session. The first lookup consumes two extra
words before the weighted pick. `TypeReads` tracks this.

The game places the first offer of a row of four in the second column and the last one in the first.
`Shop::screen_position` converts the index.

## Reroll

1. The payment shows a coin (2 words), also for a free reroll.
2. Mass Production draws its item, if it applies.
3. If at least 15 paid rerolls were made this day, the price rises by 2 gold, with another coin
   (2 words).
4. Luck roll: a whole number from 0 to 99 (2 words) is lucky if it is below Luck.
5. A Lucky Shop shows a flash (2 words, none if flashes are turned off) and 12 particles (5 words
   each), then picks its variant.
6. The offers follow in order.

A reroll costs 3 gold, or 2 with the Discount License. The price resets every day. A free reroll is
used before a half-price one, which rounds down, but uses up a half-price reroll as well. A guaranteed
Lucky Reroll is used up even if the Luck roll would have hit.

The first shop of a day does not roll Luck and does not use up a guaranteed Lucky Reroll.

## Lucky Shops

[`data/lucky-shops`](../../data/lucky-shops/README.md) has one record per variant with its offers, its
sale and whether a recorded shop shows it. Prices are the base prices of the products unless the
record has a `sale`.

- **Before day 8**, all 25 variants with `before_day_8` are equally likely.
- **From day 8 on**, a group is rolled first: 25, 35 or 40 percent. All variants of a group are equally
  likely, so a variant has a chance of 25/8, 35/11 or 40/14 percent.
- **From day 12 on**, the Crownforge Brew shop replaces the result with a chance of 3 percent.
- **On every day**, the Log shop then replaces the result with a chance of 1 in 1000.

Season and packs do not change the choice. Luck never picks `roll26` and `roll28`. Dragon's Hoard
opens through its encounter, on the next reroll that is not lucky.

`source` tells where the offers come from:

- `listed` with `draw: shuffled`: every offer shuffles the full list and takes the last product, so all
  entries are equally likely and can repeat. Products listed twice are twice as likely.
- `listed` with `draw: choose`: one uniform pick.
- `builds`: a fixed list, taken from the end. An entry with alternatives picks one of them uniformly.
  `roll10` picks one of twelve builds first. The `eighth_entry` needs the Stock perk.
- `random_potions`: 1 in 500 for a Crownforge Brew, else 50 percent a vial, 30 a regular potion,
  15 a lesser potion or an essence of an active pack, and 5 a major potion.
- `one_item`: one item with equal chances for all four rarities, repeated in every offer.

If `offers` is `first`, only the first offer is special and the others are ordinary.

A sale halves the price. Halves round to the even neighbor, so 5 becomes 2 and 15 becomes 8.

## Freezing

Without Deep Freeze, a reroll also replaces frozen offers. With it, they keep their place and draw
nothing. On the next day, frozen offers come first, the one frozen last in the first place. Each only
draws the three words of its animation.

## Evidence

The check covered 418 shops of 22 recorded runs, with shop levels from 1 to 16. The random state of
each recording was stepped back to the first draw.

| Shops | Exact as recorded | Exact with one to three more owned items | Not reproduced |
| --- | ---: | ---: | ---: |
| Start of a day | 164 | 45 | 9 |
| Start of a day with frozen offers | 34 | 0 | 0 |
| Ordinary reroll | 79 | 63 | 15 |
| Lucky Shop | 7 | 2 | 0 |

The recordings lack the pouch and the stars, so the item preference often misses owned items. The
second group needs up to three more units of the active packs. That is a plausible fit, not a proof.
In the last group, the early offers or most of the offers fit, but the missing items could not be
found. Eleven of these 24 shops are from one run.

One more recorded Lucky Shop, Dragon's Hoard, has the offers and prices of its record. Its list is
fixed, so it does not confirm any draw.

[Regression tests](../../crates/shop/tests/recorded_shops.rs) replay 57 day starts, 27 ordinary rerolls
on shop levels 4 to 12, 8 Lucky Shops and 9 day starts with frozen offers. Six of the day starts and
two of the Lucky Shops use inferred owned items, marked as such.

**Confirmed by recorded shops:**

- The draw order for ordinary offers, the coin, the Luck roll, the effects of a Lucky Shop and the
  choice of its variant from day 8 on.
- Lucky Shops `roll8`, `roll9`, `roll13`, `roll19`, `roll24` and `roll35` with their offers and prices.
- The first shop of a day is not lucky: none of 243 reproduced day starts was. With only the scheduled
  Luck, the chance for that would be 0.6 percent.
- Pools with Arcane, Dark, Dragon, Elven, Flame, Goblin, Holy, Moon and Vampire.
- Frozen offers return in reverse order.
- A reroll costs 3 gold.

**Not yet confirmed by a recording:**

- All other Lucky Shops and the choice before day 8.
- The packs Crystal, Frosty, Witch, Storm and Fairy, and Duos.
- That a day start leaves a guaranteed Lucky Reroll unused, and that a reroll uses it up if Luck hits.
- Free and half-price rerolls, the Discount License and the price increase. No recorded day has 15
  rerolls. Some recorded rerolls cost 2 gold, but the recording does not name the contract.
- Eight offers, Mass Production, sales, Deep Freeze and encounters that change offers.
- That items with stars count three times and that extra copies join the end of a pool.
- The order of the essences in `roll16`.

**Unknown:**

- Prices in the `roll26` shop. The crate returns an error for it.
- Draws of items that react to a reroll, and draws after the last offer.
- The potion shop of its encounter. The crate does not cover it.

A recording with the pouch, stars, Luck, perks, contracts and reroll counters next to the random state
would settle most of this. One day start with a guaranteed Lucky Reroll left, with the counter before
and after, settles its use.
