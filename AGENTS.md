# oakentower-rs

Start with the [docs index](docs/README.md) and [development checks](docs/operations/00_development.md).

Combat is the priority. Consume game data from [oakentower-data](https://github.com/KyleDerZweite/oakentower-data).

Keep the core independent of the UI, game client and research tools. Pass randomness explicitly and test replay with a fixed seed. Keep unit examples separate from captured fight baselines.

## Terminology

- **You** are the agent reading this file.
- **We**, **us** and **maintainers** mean Kyle and the people maintaining oakentower-rs.
- **User** means the person directing the agent. **Player** means someone playing Oaken Tower.
- **Agent** means a coding agent working on this repository.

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
