# Presents, chests and merges

[`oakentower-rewards`](../../crates/rewards) opens presents and chests and merges items outside
of fights. The pools live in [`data/presents`](../../data/presents/README.md) and
[`data/chest`](../../data/chest/README.md). The rules describe the version in
[GAME_VERSION](../../GAME_VERSION). [Evidence](#evidence) lists what recorded games confirm.

## Opening

`open_present` and `open_chest` take the random stream, a catalog record and an `OpenContext`, and
return ordered `Offers`. `Offers::choose` takes one offer and rejects an index that does not exist.

1. Build the pool in catalog order, duplicates included.
2. Shuffle a copy: eight swaps per entry, each with two one-word draws.
3. Take the offers from the end of the shuffled pool. The first one is on the left.

An entry is offered at most once. A reward repeats only if the pool holds it more than once, as the
run's shop pools can. A pool of `n` entries costs `16 n` words. If the pool is too small, opening
fails before the first draw.

`present_chances` and `chest_chances` give the chance of every reward from the same pools, without
a draw.

The crate takes the shop pools per rarity as an input, because they depend on the active packs and
on everything the run added. It has no copy of these rules.

## Presents

Every present shows three offers. No perk changes that.

- **Conditional rewards** each roll a whole number from 0 to 100 (two words) and join the end of the
  pool if it is lower than `below`. Blue Present adds Phantom Brew below 70 and then Royal Drops
  below 40. Red Present adds Crownforge Brew below 20. As there are 101 outcomes, the chances are
  70/101, 40/101 and 20/101.
- **Leftover Package** rolls 1 to 4 (two words) for Common, Rare, Epic or Legendary, each equally
  likely at every player level. It then uses the shop pool of that rarity, so active packs matter
  and there is no fixed item list. This pool is shuffled twice, which costs `2 + 32 n` words.
- **Shiny Present** offers Midas' Goblet instead of Goblet once the run has upgraded its Goblets.

### Differences to the community index

| Present | Reward | Result |
| --- | --- | --- |
| Leftover | 69 listed items | No fixed list. Any item in the run's four shop pools can appear. |
| Blue | Dread, Healer's Oath, Novice Blade | Not in the pool. |
| Blue | Phantom Brew | Conditional, 70/101. |
| Red | Crownforge Brew | Conditional, 20/101. |
| Red | Blazing Bull, Wildfire | In the pool. |
| Purple | Arcane Essence | In the pool. |

## Chests

| Chest | Pool | Offers | Sells for |
| --- | --- | ---: | ---: |
| Rare | Rare shop pool | 3 | 15 |
| Epic | Epic shop pool | 3 | 20 |
| Legendary | Legendary shop pool | 3 | 25 |
| Cursed | Five Cursed items | 3 | 15 |
| Backpack | Five Backpack Battles items | 3 | 15 |
| Essence | Essences of the active packs | 2 | 15 |

- The Treasure perk adds one offer to every chest, the Essence Chest included.
- The `candidates` of the merge chests list every item of the rarity. A run only offers those in its
  shop pool.
- The Essence Chest holds one Essence per active themed pack, in the run's pack order.
- An item taken from the Backpack Chest also joins the run's Epic shop pool.
- An unopened present sells for 15, not for half of its price.
- Treasure Chest is an item. Selling it gives its sell value plus 2, 4, 8 or 8 Goblets at 0 to 3
  stars, and at 3 stars also 40 gold and 40 income. The Goblets arrive one by one and can merge.

A chosen item starts without stars at its full base price. Shop sales do not apply to offers, and
the Reflection perk does not copy them.

## Merges

`merge` combines three copies without stars, or two 1-star copies. With the unused Merge perk and
from day 7 on, two 2-star copies combine as well, once per run. Colored [Shards](10_run.md#shards)
never merge.

- **Stats and price:** the result has the plain value of its new star level, which is twice the
  previous one, plus what each copy had above or below its own plain value. Damage, Crit, Shield,
  Heal, Bleed, Burn, Poison, Shock, Multicast and price follow this rule. Three copies for 45 gold
  give a 1-star item with a price of 90, not 135.
- **Lowest or highest:** Cooldown takes the lowest value. Charges, Lifesteal and the progress of
  Anvil and Cauldron take the highest.
- **Sum:** stacks of Whetstone and Candle add up.
- **Types:** the result has the granted types of all copies.
- **Rotation:** the kept copy decides. If it has its default direction, the first turned copy does.
- **Slot:** the result stands on the tower if any copy did.
- **Identity:** the merged item keeps the ID of the anchor copy. For a purchase, reward or potion
  the anchor is the copy just gained, so the newest copy's ID survives. The other copies and their
  IDs are removed, and a chain keeps the same survivor. The reward chest is a product with its own
  ID from the shared `next_id` counter.

The reward chest is Rare up to level 2, Epic at levels 3 and 4, and Legendary from level 5. It lands
at a random spot, which costs two words. A merge can complete another one. Only the first merge of
such a chain grants a chest.

Potions and encounters can also add a star without a second copy. See
[Run state and rules](10_run.md#stars-without-a-merge). This crate does not model them.

The `cost` rows for stars in the item catalog (3, 6 and 12 times the base price) are not the price
of a merged item.

## Evidence

Confirmed by recorded fights:

- A 1-star item has twice the base price (Runic Shield, 90 instead of 45, in two fights). How the
  player got its star was not recorded.

Not yet confirmed by a recording:

- All pools, rolls, offer counts, sell values and the draw order above.
- Buffs, types, rotation and slot after a merge, and the single chest per chain.

Unknown:

- Draws for effects and cards that appear with the offers. They happen after the offers are fixed,
  but move the random stream for whatever comes next.
- Which slot wins if several copies stood on the tower. The crate takes the last copy in the given
  order.

A recording of the random state right before and after a chest opens, with its offers and the shop
pools of the run, would confirm the shuffle. One Leftover Package and one Red or Blue Present would
confirm the rolls. For merges, item values right before and after a merge of buffed copies suffice.
