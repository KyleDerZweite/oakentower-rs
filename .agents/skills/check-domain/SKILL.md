---
name: check-domain
description: Periodically verify domain assumptions in docs/internals/05_domain.md against current catalog records and trace the blast radius of any exception.
---

Read `docs/internals/05_domain.md` and `docs/internals/00_glossary.md`. Treat
`docs/internals/05_domain.md` as the single source of truth for all current
assumptions.

## Verify assumptions

Programmatically check every assumption listed in `docs/internals/05_domain.md`
against the relevant records under `data/` using Python 3. Note any records
that intentionally omit a checked field.

Report the number of applicable, missing and conflicting records per assumption.
Distinguish catalog consistency from independent in-game verification.
Report every exception with its exact directory ID, field, and observed values.
Do not silently overwrite records to force them to match an assumption.

## Blast radius

When a game patch or verified in-game observation breaks an assumption, check
and update every affected surface before committing:

1. Affected records under `data/`, including previously derived values.
   Check the item schema, aliases and references across this repository.
2. Derived collections via `python3 scripts/sync_collections.py`.
3. Generated catalog tables via `python3 scripts/gallery.py`.
4. `docs/internals/05_domain.md` (record the exception or narrow the rule).
5. `docs/internals/00_glossary.md` if a term or alias changed.
6. `.agents/skills/update-patch/SKILL.md` if patch-update steps changed.
7. Run `python3 scripts/validate.py` and `cargo test --workspace --locked`,
   and review `git diff` before opening a PR.
