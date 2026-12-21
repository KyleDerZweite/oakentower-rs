# Working with records

Edit data.json directly. Run `python3 scripts/sync_collections.py`,
`python3 scripts/gallery.py`, and `python3 scripts/validate.py` from the
repository root after catalog changes. Review each updated gallery in
`data/<collection>/README.md`. All scripts need only Python 3.
Use the directory ID to find related records, even when the display name changes.

```sh
rg -n '"voidspike"' data -g data.json
python3 -m json.tool data/items/voidspike/data.json
git diff -- data/items/voidspike
git status --short --untracked-files=all data/
```

Check affected chest candidates and present rewards when an item's rarity,
class or ID changes. A duplicated pool entry can affect selection. Preserve
the order and multiplicity. Keep one reward per line for readable diffs.

Keep review notes in the PR. For example, present prices still need in-game
confirmation. If a reward has multiple possible IDs, keep them together in
`candidate_ids` until the identity is resolved.

Keep the local README and sprite consistent with the record. Check the rights
holder and permission for each asset privately. Exclude unreviewed artwork
and raw research files. Never run formatters over `data/locales/`.

For `data/build-codes/*.json`, run `python3 scripts/format_json.py` (2-space
indent, LF, trailing newline). Enable the pre-commit hook with
`git config core.hooksPath .githooks`.
