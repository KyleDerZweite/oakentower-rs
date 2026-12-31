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

### Game knowledge and project knowledge

- **Game knowledge** is what stays true without this repository: formulas, values,
  timing and the evidence for them. It belongs in `data/`: in the record of the item,
  encounter or potion, or in `data/mechanics/` if it belongs to none of them.
- **Project knowledge** is how this repository works: crates, functions, formats,
  tests and simulator assumptions. It belongs in `docs/`.
- State each rule once. A guide in `docs/` links to the page in `data/mechanics/`
  and adds only how the code implements it.
- Some older guides, such as `docs/internals/10_run.md`, still contain game rules.
  Move a rule to `data/mechanics/` when you change it.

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
- **Versioning and format evolution:** Crate and release versions share the
  workspace version. The OTFR/OTRR envelope has its own semantic
  `major.minor.patch` `FormatVersion` constants, and the fixture JSON has
  `schema_version`. While pre-1.0, a patch bump stays compatible: add only
  optional, appended data and never reorder, remove or retype existing fields. A
  minor bump marks a breaking change. The envelope header stores the three
  version components as little-endian `u16`; the legacy header with one `u16`
  version (`1`) is not decoded by current builds. The workspace version is `0.2.1`.
  Both envelopes remain at `0.2.0`. Bump the envelope constants only for format changes and
  the workspace version for every release.
  Tag the release commit `v<version>`; the release workflow checks the tag
  against `Cargo.toml`. External dependency bumps follow their own semver.
- Do not use em-dashes (`—`). Use periods, commas, or colons instead.

## Project directory

| Repository | Role | Owns |
| --- | --- | --- |
| `oakentower-rs` | Simulator | Game catalog, record formats, combat and run rules, CLI, WASM |
| `oakentower-re` | Private research | Gameplay research, OTFR recording, video analysis, fixture preparation |
| `oakhall` | Web application | Wiki, simulator UI, statistics, static site build |
| `oakentower-cloud` | Private operations | Hosting and deployment |

Use this directory to identify the owner of a change. Trace consumers in the
relevant checkout.
Keep private findings, paths and diagrams out of shared changes. The names
and roles of private repositories are cleared for this table only.

## Code structure

The code and its crate docs explain the structure. There is no separate
architecture model.

- `crates/` holds libraries. `apps/` parses arguments, connects libraries and
  prints results. Logic that a second caller needs moves into a library.
- Dependencies point one way. A library never depends on an app, and a data or
  format crate never depends on code that produces or consumes the data.
- State each rule once. Callers share a function instead of a copy.
- Split a file when it has several reasons to change, along those reasons.
  Create a crate only for a real boundary with a caller.
- A test pins behavior that a caller relies on. Remove tests that repeat
  another test or only pin the implementation.
