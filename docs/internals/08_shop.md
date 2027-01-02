# Shops and rerolls

[`oakentower-shop`](../../crates/shop) builds the shop of a day, rerolls it, freezes and sells
offers. The rules describe the version in [GAME_VERSION](../../GAME_VERSION). `RULES` in the crate
lists which of them are confirmed. [Evidence](#evidence) explains how.

## Usage

`ShopCatalog::from_catalog` reads the catalog once. `RunPools::new` builds the item pools from the
active packs, and `fill_packs` fills an empty or partial pack selection with random packs up to
`MIN_RUN_PACKS` (8), matching [pack selection](../../data/mechanics/packs.md). A `ShopContext` holds
level, day, owned items and `ShopModifiers` for perks, contracts and encounters. The caller keeps
the random stream, a `TypeReads` and the `RerollCredits`.

- `Shop::open_day` creates the free shop at the start of a day.
- `Shop::reroll_price` and `Shop::reroll` price and replace the offers.
- `Shop::set_frozen` freezes an offer. Pass `Shop::frozen` to the next `Shop::open_day`.
- `Shop::buy` removes an offer. Its `price` is what the player pays for all its `copies`.
- `ShopSearch` counts the shops until enough copies of a product were offered. See
  [Batch search](#batch-search).
- `PotionShop::open` creates the [potion shop](#potion-shop) of Granny's encounter.

Gold, experience and inventory belong to the caller. `RunPools::items` also serves [presents and chests](09_rewards.md).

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
sale and what confirms it: `seen_in_recorded_shop` for a recording, `statically_verified_version` for a
static check of that game version. Prices are the base prices of the products unless the record has a
`sale`.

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
  15 a lesser potion or an essence of an active pack, and 5 a major potion. An empty essence pool gives a Gold Vial.
- `owned_items`: `Stock::prepare` returns `Stock::Empty` for an
  [empty inventory](../../data/mechanics/lucky-shop.md), so `create_offers` leaves free slots empty
  without drawing offers or changing the variant.
- `one_item`: one item with equal chances for all four rarities, repeated in every offer.

If `offers` is `first`, only the first offer is special and the others are ordinary.

A sale halves the price. Halves round to the even neighbor, so 5 becomes 2 and 15 becomes 8.

`roll26`, the shop with 1-Star items, has ordinary offers at their base price. Each purchase gives three
copies (`Offer::copies`), which merge into an item with 1 star. Nothing in this version opens it.

## Freezing

Without Deep Freeze, a reroll also replaces frozen offers. With it, they keep their place and draw
nothing. On the next day, frozen offers come first, the one frozen last in the first place. Each only
draws the three words of its animation.

If at least one offer is frozen, buying a potion or candy makes all remaining offers return on the next
day, in the order in which they were created. `Shop::frozen` contains them, although their `frozen` flag
stays off. Buying an item only takes that item off the list.

## Potion shop

Granny's encounter opens a separate shop before the ordinary shop of the day:

- It always has seven offers, also with the Stock perk. They are drawn like those of `random_potions`,
  each followed by the words of its animation.
- **Check her assortment:** potions cost their base price. The player can buy any number of them.
- **Steal:** all seven are free. The shop closes after the first one.
- It has no rerolls and no freezing. The player can leave without taking anything.
- Afterwards the ordinary shop of the day opens. Its frozen offers and rerolls are unchanged.

`PotionShop::take` returns the offer and closes the shop after a theft.

## Items that react

No owned item reacts to a reroll or to a purchase, so a reroll has no draws for them. The texts that
mention rerolls give them in a fight or when a shard is passed. A bought item can have an effect when it
is obtained, such as the XP of Moon Knife. [Run state](10_run.md) applies these.

## Between two shops

The game uses one random stream for the whole run, including animations. Dust in the air draws 7 words
per particle, about 30 particles a second, so the state at the next reroll depends on how long the player
waits. A purchase, a sale and moving an item add words for their animations.

These draws decide only one thing: `roll6` picks its three free offers a moment after the last offer.
The crate draws them right away. The chances are the same, but a restored state gives other free offers.

## Batch search

`ShopSearch::new` takes a `ShopContext` and a `SearchGoal`: product, copies, rerolls per day, Luck and a
limit of shops. `ShopSearch::run` returns the number of shops for each sample, or `None` if the limit
came first. Each day starts with a free shop without Luck, then the rerolls follow.

The caller passes one WELL512 stream per sample. Samples do not affect each other, so callers can split
them into blocks, for example over several workers, and get the same results. The streams must be
independent. `Well512::seeded` is not suited for large batches, because it has only 65,536 streams.

The context stays the same during a search: the day does not advance, found copies do not count as
owned, gold is ignored and there are no reroll credits.

The search is exact. With the same random state, it sees the same offers as `Shop::open_day` and
`Shop::reroll`. It is faster for two reasons:

- The four shuffles take 16 words per item, so their total is known in advance. `Jump` skips a fixed
  number of WELL512 words in one step, because each later state is a linear function of the earlier one.
- The rarity roll comes after the shuffles. Only if that rarity contains the product, a second jump goes
  back to the shuffle of its pool, and only this pool is shuffled.

There is no approximate mode, because the exact search is fast enough. These times are from one core of
a laptop with eight packs, three owned items and 5 percent Luck. "To the limit" means 1,000 samples of
100 shops each:

| Work | Native | WebAssembly | WebAssembly with SIMD |
| --- | ---: | ---: | ---: |
| One reroll with `Shop::reroll` | 56 to 78 µs | 69 to 89 µs | 72 to 92 µs |
| Search to the limit | 0.3 to 1.4 s | 1.1 to 2.4 s | 0.7 to 1.9 s |
| Search for one copy, 1,000 samples | not measured | 0.1 to 0.5 s | 0.1 to 0.3 s |

`ShopSearch::new` takes about 5 to 10 ms, so reuse it for all blocks. The
[benchmark](../../crates/shop/examples/shop_speed.rs) measures the native times:

```sh
cargo run --release -p oakentower-shop --example shop_speed
```

## Evidence

The check covered all 705 shops of 33 recorded runs, with shop levels from 1 to 15. The random state of
each recording was stepped back to the first draw.

| Shops | Exact as recorded | Exact with 1 to 3 more units | Exact with 4 to 11 more units |
| --- | ---: | ---: | ---: |
| Start of a day | 244 | 71 | 12 |
| Start of a day with frozen offers | 66 | 1 | 0 |
| Ordinary reroll | 135 | 138 | 22 |
| Lucky Shop | 10 | 4 | 0 |

The other two shops are Dragon's Hoard. Its list is fixed, so it does not confirm any draw.

A unit is one owned item without stars. The recordings lack the pouch and the stars, so the item preference
often misses units. The added units are a fit, not a proof. For the last column, the rolled rarities first
located the start without using owned items. Then every number of units per pack was tried. In each of
these shops, exactly one of 900 possible starts fits. An earlier check stopped at three units and left
23 shops open, 14 of them from one run. They need no perk, contract or other modifier.

The random states of all 1844 pairs of consecutive recordings within a run are connected by at most
300,000 words. This includes 361 day changes with their fights.

[Regression tests](../../crates/shop/tests/recorded_shops.rs) replay 62 day starts, 27 ordinary rerolls
on shop levels 4 to 12, 12 Lucky Shops, 9 day starts with frozen offers and one day with three guaranteed
Lucky Rerolls. Some use inferred owned items, marked as such.

**Confirmed by recorded shops:**

- The draw order for ordinary offers, the coin, the Luck roll, the effects of a Lucky Shop and the
  choice of its variant from day 8 on.
- Lucky Shops `roll1`, `roll4`, `roll8`, `roll9`, `roll11`, `roll13`, `roll19`, `roll22`, `roll24` and
  `roll35` with their offers and prices. `roll6` with its offers and three free ones, but not which three.
- Sale prices and their rounding: 25 becomes 12, 35 becomes 18 and 45 becomes 22.
- The first shop of a day is not lucky: none of 394 day starts was. With only the scheduled Luck, the
  chance for that would be 0.02 percent.
- A day start leaves a guaranteed Lucky Reroll unused, and a reroll uses it up even if Luck hits. On one
  day 11, an ordinary first shop is followed by exactly three lucky rerolls with Luck rolls of 3, 37 and
  95. This assumes the scheduled Luck of 5 and the three guaranteed rerolls of Bishop, because the
  recording shows neither.
- Pools with Arcane, Dark, Dragon, Elven, Flame, Goblin, Holy, Moon and Vampire.
- Two extra words per item in a new session, also for a day start with frozen offers.
- Frozen offers return in reverse order.
- A reroll costs 3 gold. In a separate set of recordings, seven runs included Discount License
  on day 6. All seven shops opened at 2 gold that day. All 138 rerolls with the license cost 2 gold.

**Confirmed by a static check, but not seen in a recording:**

- Lucky Shops `roll10`, `roll12`, `roll17`, `roll23` and `roll25` with their offers, base prices and chances.

**Not yet confirmed by a recording:**

- All other Lucky Shops. The choice before day 8 is only checked statically, for `roll10`, `roll12`,
  `roll17`, `roll23` and `roll25`.
- The potion shop, the copies of `roll26` and the effect of a bought potion on frozen offers.
- The packs Crystal, Frosty, Witch, Storm and Fairy, and Duos.
- Free and half-price rerolls and the price increase. No recorded day has 15 rerolls.
- Eight offers, Mass Production, Flash Sale, Salesman, Deep Freeze and encounters that change offers.
- That items with stars count three times and that extra copies join the end of a pool.
- The order of the essences in `roll16`.
- The RNG draw order used to fill fewer than eight chosen packs up to eight (`fill_packs`).

A recording with the pouch, stars, Luck, perks, contracts and reroll counters next to the random state
would settle most of this. For the potion shop, one recording of its seven offers with the random state
is enough. For the frozen offers, record a shop with one frozen offer and a bought potion, then the next
day.
