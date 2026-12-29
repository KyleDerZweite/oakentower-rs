---
name: update-accuracy
description: Rebuild data/fixtures/accuracy.json. Use after changing fixtures, combat rules or catalog data, and before a release.
---

`data/fixtures/accuracy.json` is committed. CI only checks its game version and fight counts,
so outdated totals after a simulator change go unnoticed unless you rebuild them.

1. Finish the change first. Rebuild once per PR, from the final code and data.
2. Choose the machine. Any machine gives the same result. Maintainers can keep a private
   guide for theirs. If `git config --get oakentower.accuracyGuide` prints a path, read
   that file and follow it. Otherwise run the build locally.
3. Run the command in the [fixture README](../../../data/fixtures/README.md#accuracy-totals).
   On another machine, build from a copy of the exact working tree, including uncommitted
   changes, and copy only `accuracy.json` back.
4. Run `python3 scripts/validate.py`.
5. Compare the old and new totals. Explain fewer exact matches or new fights in
   `wrong_winner` before committing. Never remove a fixture to raise the score.
6. Commit the file with the change that caused it and give the old and new totals in the PR.

Keep host names and private paths out of commits and PRs.
