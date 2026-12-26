# Names in build codes

[`names.json`](names.json) links the names that the game writes into
[build codes](../build-codes/) to records of this catalog. Codes use old or
abbreviated names for some items, so a name cannot always be guessed from the
item.

| Key | From | To |
| --- | --- | --- |
| `items` | `item` of an item | ID in [items](../items/) |
| `items_after_choice` | The same, once the player made this choice | ID in [items](../items/) |
| `slots` | A value of `slotBuffs` | ID in [slots](../slots/) |
| `choices` | A value of `encounters` | ID in [perks](../perks/) or `locale_key` of an option in [encounters](../encounters/) |
| `types` | `type1`, `type2` and so on of an item | A Type from `tags` or `packs` of the items |

`unconfirmed` lists names whose record is likely but was not confirmed. Reading
one gives a warning. The names of all choices are confirmed for the
current game. In codes from 2025, `spr_chests` may have meant another option.

Goblet and Midas' Goblet share one name. The blessing `midasBlessing4` turns
every Goblet into a Midas' Goblet.

The slots `frog` and `lifesteal` have no name. They are unused and cannot be obtained.
[`scripts/validate.py`](../../scripts/validate.py) checks that every item, perk
and encounter option has a name, that all names lead to a record and that
every name in the stored codes is known. See
[Build codes](../../docs/internals/13_build_codes.md) for the format.
