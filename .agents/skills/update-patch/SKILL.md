---
name: update-patch
description: Update Oaken Tower records directly for a new game patch.
---

Read GAME_VERSION. Confirm the new version against the game and replace
that single line, preserving the leading v. GAME_VERSION records the game
version currently maintained by this repository (simulator, catalog, and
fixtures), not necessarily the latest live game release. Keep literal game
versions out of records and general docs; record the patch summary in
`PATCH-NOTES.md` and place any patch-note assets under
`data/patch-notes/<version>/`.
Apply verified in-game observations, community reports, or reviewed agent
findings directly to `data/`.
Flag uncertain findings in the review. Keep review status out of game records.

- Use stable snake_case IDs under `data/items/`, `data/potions/`,
  `data/chest/`, `data/presents/`, `data/slots/`, `data/candy/`,
  `data/packs/`, `data/perks/`, `data/encounters/`, `data/status-effects/`,
  `data/tags/`, and `data/rarities/`. Match the directory name to
  `data.json`'s `id`. Use two spaces and a final newline.
- Keep one approved main `sprite.webp` (when available) and a short `README.md`
  per entry.
- Store base stats and item cost once in `star_stats["0"]`. Preserve star keys,
  ordered reward pools and conditional additions.
  Check references after renames or removals. Remove retired entries.
- Preserve shipped locale bytes and filenames under `data/locales/` exactly.
  Format `data/build-codes/*.json` with `python3 scripts/format_json.py`.

Source priority when values disagree:

1. Verified in-game data
2. Official Steam patch notes
3. Official wiki (`oakentower.wiki.gg`)
4. Community sites (`oaken.gg`, etc.)

For every patch, run the check-domain skill in
`.agents/skills/check-domain/SKILL.md` after editing records. Include coverage,
exceptions and unresolved findings in the PR. Follow the item schema in
`docs/internals/06_item_schema.md` and preserve existing aliases.

Run `python3 scripts/sync_collections.py`, `python3 scripts/gallery.py`,
`python3 scripts/validate.py`, and `cargo test --workspace --locked`, and
include the updated files in the patch. If snapshot assertions in
`crates/catalog/src/lib.rs` fail because of an intended catalog change, update
them in the same patch. `data/fixtures/combat/*.json` and `data/fixtures/oak/*.json` are pinned to `GAME_VERSION`:
remove outdated fixtures from the previous patch and replace them with newly
recorded, verified fixtures for the new version before merging. Investigate
any fixture or replay failures; never change verified records or recorded fight
outcomes just to make tests pass. Then follow the
[update-accuracy skill](../update-accuracy/SKILL.md).
Review added, changed and deleted records against the patch. Check JSON,
references and sprite changes. Show the diff before committing. After approval,
make one commit and tag `game/<version>`. Tags are immutable; if a post-tag
data correction is needed for the same game version, create a new revision tag
such as `game/<version>-r2` instead of moving the existing tag. Keep older
snapshots only in Git.

## Patch notes

Fetch public announcements from the Steam Web API
(`https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid=3400960&count=20&maxlength=0&format=json`)
and update `PATCH-NOTES.md` with the new version section (newest first, no
em-dashes).

When an announcement states an unambiguous numeric change (for example
`4s -> 5s` cooldown or `30 -> 25` gold cost), update the matching record in
`data/` directly. Consult `docs/internals/05_domain.md` before deriving any
other values. Flag derived values in the PR for in-game verification.
Leave ambiguous reworks or missing sprites flagged for review.

For any `{STEAM_CLAN_IMAGE}/...` references in the post, download them from
`https://clan.akamai.steamstatic.com/images/...` into
`data/patch-notes/<version>/` using descriptive snake_case filenames, then
embed them in `PATCH-NOTES.md` with relative paths. Verify each downloaded file
is a valid image before committing.

Open patch updates via a branch and pull request.
