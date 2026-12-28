---
name: c4
description: Maintain and validate this repository's native LikeC4 architecture model in docs/architecture.c4.
---

## Update checklist

- Check changed crate boundaries, interfaces and data flows against
  `crates/`, `apps/cli` and the crate map in `docs/internals/01_architecture.md`.
- Keep `docs/architecture.c4` self-contained. Include only this repository's
  elements and relationships. Omit local paths and private details.
- Preserve the root ID `rs` and stable element and view IDs.
- Label arrows with the data, contract or computation they carry. Verify
  direction in the source before drawing an arrow from a Cargo dependency.
- Run `likec4 validate docs` from the repository root and fix all errors.
- Leave generated HTML and JSON exports out of Git.

## Simulator views

Start with `rustMap` for the workspace overview. Check the affected views.

- `combatLoop` covers scheduling, effects and fight results.
- `layoutSearch` and `runCycle` show how callers use fight results.
- `replayChecks` traces fixture comparisons and accuracy totals.
- `contracts` covers catalog inputs, record formats, the API, WASM and CLI.
