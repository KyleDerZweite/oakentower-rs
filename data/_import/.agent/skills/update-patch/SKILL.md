---
name: update-patch
description: Update Oaken Tower records directly for a new game patch.
---

Read GAME_VERSION. Confirm the new version against the game and replace
that single line, preserving the leading v. Keep version literals out of all other files.
Apply reviewed findings from RE, community reports or agents directly to data/.
Flag uncertain findings in the review. Keep review status out of game records.

- Use stable snake_case IDs under items/, potions/, chest/ and presents/.
  Match the directory name to data.json's id. Use two spaces and a final newline.
- Keep one approved main sprite.webp and a short README.md per entry.
- Store base stats and item cost once in `star_stats["0"]`. Preserve star keys,
  ordered reward pools and conditional additions.
  Check references after renames or removals. Remove retired entries.
- Preserve shipped locale and build-code bytes and filenames exactly.

Run `python3 scripts/gallery.py` and include the updated galleries in the patch.
Review added, changed and deleted records against the patch. Check JSON,
references and sprite changes. Show the diff before committing. After approval,
make one commit and tag game/<version>. Keep older snapshots only in Git.
