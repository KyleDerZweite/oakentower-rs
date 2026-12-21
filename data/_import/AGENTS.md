# oakentower-data

The wiki and simulator share one current catalog. Numeric records must work
without sprites. `GAME_VERSION` is the authoritative source for which game
snapshot this repository currently holds (not necessarily the latest released
game version). Keep literal game versions out of records and general docs;
`PATCH-NOTES.md` and `data/patch-notes/<version>/` may reference specific
patch versions.

Preserve original locale bytes and filenames. Keep raw extractions private.
Bocary assets and game data are outside the CC BY-NC 4.0 grant.

If a downstream project hits a wrong or missing record, prefer contributing a
focused fix or reproducible issue upstream instead of patching a private copy.
See [CONTRIBUTING.md](CONTRIBUTING.md) for triage and PR requirements.

## Catalog scope

Focus on directly verifiable game data, including stats, abilities, rewards,
game constants, localized text, and sprites. Short descriptions are welcome.
For status effects, summarize the in-game tooltip in plain English and keep
any explicit values and units. Add fields when they capture a useful game
fact that can be checked against a source.

## Style

Do not use em-dashes (`—`). Use periods, commas, or colons instead. Use `N/A`
for empty table placeholders.

## Terminology

- **You** are the agent reading this file.
- **We**, **us** and **maintainers** mean Kyle and the people maintaining oakentower-data.
- **User** means the person directing the agent. **Player** means someone playing Oaken Tower.
- **Agent** means a coding agent working on this repository.

For game and catalog terms, see the [glossary](docs/internals/00_glossary.md).
