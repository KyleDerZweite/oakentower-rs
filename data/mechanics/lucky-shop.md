# Lucky Shop with no owned items

The [Lucky Shop that sells items you own](../lucky-shops/roll2/data.json)
draws from the items in your tower and pouch. If both are empty, the shop
creates no new offers and leaves every free slot empty. The shop keeps its
variant and uses the reroll and any reroll credits as usual. Deep Freeze
still protects frozen offers.

In-game observation in the [current game version](../../GAME_VERSION)
confirmed that the shop opens empty, superseding an earlier static check
that assumed ordinary offers as a fallback. Deep Freeze interaction, reroll
credit handling, and whether any offer RNG words are drawn remain unverified
because no recording of this case is available yet.
