# Reading the catalog

Open [GAME_VERSION](../GAME_VERSION) to identify the current snapshot.
Each directory name is a stable ID. Read its data.json independently of the sprite.

| Collection | Example | Interpretation |
| --- | --- | --- |
| [Items](../data/items/README.md) | [Voidspike](../data/items/voidspike/data.json) | Use `star_stats["0"]` for base stats and cost. Match `abilities` by star key when present. |
| [Potions](../data/potions/README.md) | [Mirror Elixir](../data/potions/mirror_elixir/data.json) | Includes all consumables, including Essences. |
| [Chests](../data/chest/README.md) | [Epic Chest](../data/chest/epic/data.json) | Candidates model the tier before live modifiers. [Treasure Chest](../data/chest/treasure_chest/data.json) is sold. |
| [Presents](../data/presents/README.md) | [Blue Present](../data/presents/blue_present/data.json) | Preserve pool order. Roll thresholds alone do not establish probabilities. |
| [Slots](../data/slots/README.md) | [Vitality Slot](../data/slots/vitality/data.json) | Special tower slots and field effects. |
| [Candy](../data/candy/README.md) | [Blueberry Burst](../data/candy/candy_blueberry_burst/data.json) | Candy boosts and gold costs. |
| [Perks](../data/perks/README.md) | [TEMPO](../data/perks/perk1/data.json) | Starter and unlockable run perks. |
| [Encounters](../data/encounters/README.md) | [Master Alderos](../data/encounters/alderos/data.json) | Day encounters and choices. |
| [Packs](../data/packs/README.md) | [Fairy](../data/packs/fairy/data.json) | Item pack groupings. |
| [UI icons](../data/ui/README.md) | [Gold](../data/ui/gold.webp) | Shared status, stat, and star-tier icons. |
| [Status effects](../data/status-effects/README.md) | [Burn](../data/status-effects/burn/data.json) | Combat status effects and icons. |
| [Tags](../data/tags/README.md) | [Artifact](../data/tags/artifact/data.json) | Item tag groupings derived from `data/items/`. |
| [Rarities](../data/rarities/README.md) | [Legendary](../data/rarities/legendary/data.json) | Item rarity tiers derived from `data/items/`. |

Candy rewards are named inline. [Leftover Package](../data/presents/leftover_package/data.json)
uses live rarity pools.

Use `locale_key` to look up translated text in [locales](../data/locales/).
German uses the original filename `ge.json`. [Build codes](../data/build-codes/README.md)
are stored per day as `<day>.json`.

[Item schema and aliases](internals/02_item_schema.md) · [Glossary](internals/00_glossary.md) · [Domain](internals/01_domain.md) · [Working with records](operations/00_development.md) · [Reuse and licensing](../README.md#license)
