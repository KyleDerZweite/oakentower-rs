# Contributing data

If your wiki, simulator, or tool hits a wrong or missing record, contribute the
correction upstream instead of maintaining a private fork. Humans and coding
agents can start with a reproducible discrepancy report or a focused patch.

For the step-by-step web workflow, see [fix a record](README.md#fix-a-record).
For changes across multiple records, see
[working with records](docs/operations/00_development.md). If you are working
with an agent, review [AGENTS.md](AGENTS.md) for repository rules.

## Triage & reproduction

Confirm the discrepancy against current `main` and the snapshot in
[GAME_VERSION](GAME_VERSION) before proposing a fix. State:

- Collection (`items`, `potions`, `chest`, `presents`, `slots`, `candy`,
  `packs`, `perks`, `encounters`, `status-effects`, `tags`, `rarities`, `ui`,
  `locales`, or `build-codes`)
- Directory ID and affected field (e.g. `star_stats["2"].damage` or `base_pool`)
- Observed game version and any active buffs, packs, or perks
- Old and new values, plus how a reviewer can reproduce the observation

## Pull requests

- Keep changes focused on a single record or patch slice.
- Preserve reward pool order and duplicates.
- Leave original locale bytes and filenames untouched.
- Keep raw extractions and private evidence out of issues and PRs.
- Document the exact commands and checks you ran (such as
  `python3 -m json.tool`, `python3 scripts/gallery.py` when galleries change,
  and `git diff`).

## Vouch

The owner can add `github:username` to
[the trust list](.github/VOUCHED.td) on main to switch open PRs from
`vouch:unvouched` to `vouch:trusted`. Remove the entry to revoke trust.
Review entries when usernames change. A merge never grants trust.

Labels are advisory. Owner and bot PRs are skipped. Run **PR Vouch**
manually to refresh all open PRs.

[Asset rights](README.md#license)
