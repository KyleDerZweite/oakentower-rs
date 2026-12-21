# oakentower-rs

Start with the [docs index](docs/README.md) and [development checks](docs/operations/00_development.md).

Keep the core independent of the UI, game client and research tools. Pass randomness explicitly and test replay with a fixed seed. Use synthetic examples in tests.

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

Keep task instructions in `docs/user/`, cross-component decisions in
`docs/internals/` and maintainer procedures in `docs/operations/`.
Update affected guidance with behavior changes. Link new guides from
the index and keep temporary plans out of permanent docs.
