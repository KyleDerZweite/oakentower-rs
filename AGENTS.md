# oakentower-rs

Start with the [docs index](docs/README.md) and [development checks](docs/operations/00_development.md).

`GAME_VERSION` records the game version currently maintained by this repository
(simulator, catalog, and fixtures), not necessarily the latest live game
release. Read item stats from the catalog.

## Roadmap

Combat is the priority. Remove this section once all tasks in the
[roadmap](https://github.com/KyleDerZweite/oakentower-rs/issues/1) are complete.

## Terminology

- **You** are the agent reading this file.
- **We**, **us** and **maintainers** mean Kyle and the people maintaining oakentower-rs.
- **User** means the person directing the agent. **Player** means someone playing OakenTower.
- **Agent** means a coding agent working on this repository.

For game and simulator terms, see the [glossary](docs/internals/00_glossary.md).

## Pull requests

- Read [Contributing](CONTRIBUTING.md). Open PRs and post comments only
  when authorized.
- Check for an existing PR and inspect the diff against the target branch.
  Default to a ready-for-review PR. Describe the problem, changed behavior
  and observed checks. Inspect text, quotes and attachments for private data.
- End agent-assisted PRs with `Created with <model> in <harness>.` Include
  all contributing models. Use the harness name alone if model names
  cannot be verified.
- Unless asked for verbatim text, start review replies and comments with
  the block below. Follow it with the conclusion and supporting evidence.
  Verify the posted URL before resolving a thread.

> [!NOTE]
> 🤖 **<model> responding on behalf of <GitHub login>**

## Documentation

Prefix guides in each docs section with a two-digit sequence and an underscore, e.g. `02_otfr.md`. Keep `README.md` for indexes.
Keep task instructions in `docs/user/`, cross-component decisions in
`docs/internals/` and maintainer procedures in `docs/operations/`.
Update affected guidance with behavior changes. Link new guides from
the index and keep temporary plans out of permanent docs.

## Catalog and data rules

- Static game data lives directly in `data/` matching `GAME_VERSION`.
- Resolve catalog data in order: `OAKEN_DATA_DIR`, the repository root
  (`GAME_VERSION` + `data/`), then current directory.
- Preserve original locale bytes and filenames. Bocary assets and game data
  are outside the CC BY-NC 4.0 grant in `data/LICENSE`.
- Validate catalog edits with `python3 scripts/validate.py`.
- Internal names of the game stay out of this repository. The only exception is
  names exactly as they appear inside build codes, and only for the mapping in
  `data/build-code-names/`.
- Do not use em-dashes (`—`). Use periods, commas, or colons instead.
