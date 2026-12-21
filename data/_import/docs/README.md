# Reading the catalog

Open [GAME_VERSION](../GAME_VERSION) to identify the current snapshot.
Each directory name is a stable ID. Read its data.json independently of the sprite.

| Collection | Example | Interpretation |
| --- | --- | --- |
| [Items](../data/items/README.md) | [Voidspike](../data/items/voidspike/data.json) | Use `star_stats["0"]` for base stats and cost. Match `abilities` by star key when present. |
| [Potions](../data/potions/README.md) | [Mirror Elixir](../data/potions/mirror_elixir/data.json) | Includes all consumables, including Essences. |
| [Chests](../data/chest/README.md) | [Epic Chest](../data/chest/epic/data.json) | Candidates model the tier before live modifiers. [Treasure Chest](../data/chest/treasure_chest/data.json) is sold. |
| [Presents](../data/presents/README.md) | [Blue Present](../data/presents/blue_present/data.json) | Preserve pool order. Roll thresholds alone do not establish probabilities. |

Candy rewards are named inline. [Leftover Package](../data/presents/leftover_package/data.json)
uses live rarity pools.

Use `locale_key` to look up translated text in [locales](../data/locales/).
German uses the original filename `ge.json`. [Build codes](../data/build-codes/)
are available only when shipped with the game.

[Glossary](internals/00_glossary.md) · [Working with records](operations/00_development.md) · [Reuse and licensing](../README.md#license)
