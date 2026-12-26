# Item records

Each `data/items/<id>/data.json` is a JSON object. The sprite is optional.

| Field | Format |
| --- | --- |
| `id` | Stable lowercase snake_case directory name. Use this ID in catalog references. |
| `aliases` | Optional list of unique alternative lookup keys. An absent list means no aliases. |
| `display_name` | English item name with original punctuation. |
| `streamer_renames` | Optional list of alternate display names shown when the streamer-rename setting is enabled (typically at star level `3`). |
| `locale_key` | Exact translation key. Preserve it even when the item name changes. |
| `rarity`, `availability` | Nonempty strings. |
| `tags`, `packs` | Separate, nonempty lists of distinct strings. An item can belong to multiple packs. |
| `star_stats` | Objects keyed by strings `0` through `3`. Each contains numeric stats including `cost`. Missing stats differ from zero. |
| `abilities` | Map of star keys to text. Keys may be absent. An empty object is valid. |
| `damage_type` | Optional string. |
| `intrinsic_lifesteal` | Optional boolean. |
| `pass_effect` | Only on [colored Shards](10_run.md#shards). `stat` is `cheap_rerolls`, `item_damage`, `max_hp`, `gold` or `xp`. The amount is `base` plus `per_potency` for each point of Shard potency. |

## Lookup

Index each ID and each alias against the same record. Keys must be unique
across all items. Include differing locale keys and common apostrophe variants
as aliases. Keep old lookup keys when names change. Aliases are lookup aids,
including generated spelling variants, and do not establish which spelling
the game uses internally.

For example, `twilight's_edge` and `twilight_s_edge` both resolve to
[twilights_edge](../../data/items/twilights_edge/data.json). Translation lookup
uses `twilight_s_edge`.

## Pack membership

Edit `packs` on the item, then run `python3 scripts/sync_collections.py`.
Lowercase each pack key and replace spaces with underscores to resolve its ID.
For example, `Frosty` resolves to `frosty`, displayed as Frost.
Pack records list sorted canonical item IDs. A tag alone does not establish
pack membership. Check the in-game pack list before changing assignments.
