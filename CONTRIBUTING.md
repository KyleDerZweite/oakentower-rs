# Contributing

Start with the [README](README.md) and follow the [Code of Conduct](CODE_OF_CONDUCT.md).
For a security concern, use the [private reporting instructions](SECURITY.md).

## One problem per pull request

Search existing issues and PRs first. Link the issue or provide the smallest
reproduction you can. Discuss new features and public API changes before
building them. Keep unrelated cleanup separate.

## Show the result

For a simulator change, include a synthetic input, seed where relevant,
expected result and observed result. Add a deterministic regression test.

For a catalog change under `data/`, confirm the discrepancy against current
`main` and [`GAME_VERSION`](GAME_VERSION) and state:

- Collection (`items`, `potions`, `chest`, `presents`, `slots`, `candy`,
  `packs`, `perks`, `encounters`, `status-effects`, `tags`, `rarities`, `shop-pools`,
  `lucky-shops`, `ui`, `locales`, or `build-codes`)
- Directory ID and affected field (for example `star_stats["2"].damage` or
  `base_pool`)
- Observed game version and any active buffs, packs, or perks
- Old and new values, plus how a reviewer can reproduce the observation

Keep catalog PRs focused on a single record or patch slice. Preserve reward
pool order and duplicates, leave original bytes and filenames under
`data/locales/` untouched, and keep raw extractions and private evidence out
of issues and PRs.

Run the relevant [development checks](docs/operations/00_development.md),
report what you observed and explain any skipped checks. Attach review-only
evidence to the PR. Remove secrets, private paths and identifying details from
logs and attachments. Keep the branch mergeable and respond to review
feedback.

## Agent-assisted changes

You are responsible for the complete diff. Review generated work and verify
it yourself. Follow the [agent instructions](AGENTS.md#pull-requests) for
attribution and review replies.

## Vouch

The owner can add `github:username` to
[the trust list](.github/VOUCHED.td) on main to switch open PRs from
`vouch:unvouched` to `vouch:trusted`. Remove the entry to revoke trust.
Review entries when usernames change. A merge never grants trust.

Labels are advisory. Owner PRs are skipped. Dependabot PRs get
`vouch:trusted` without an entry. Other bots need one. Run **PR Vouch**
manually to refresh all open PRs.

## License

- All contributions outside `data/`, including code and documentation, are
  submitted under the [project license](LICENSE) (AGPL-3.0-only).
- Original catalog contributions under `data/` are submitted under
  [CC BY-NC 4.0](data/LICENSE). Bocary assets and game data (including sprites
  and localized game text) are outside that grant and remain the property of
  Bocary.
