---
name: c4
description: Maintain and validate this repository's LikeC4 model in docs/architecture.c4.
---

Use this skill when updating `docs/architecture.c4` or after changes that add, remove, rename, or rewire modules, interfaces, or data flows.

## Rules

- **Repo scope only:** Model only elements and edges owned by this repository. No undeclared external elements, cross-repo edges, local paths, or unverified claims.
- **Stable IDs:** Keep element identifiers stable; only rename or remove an ID when the component itself changes.
- **Concrete labels:** Name edges after the actual data, contract, or computation flowing across them.
- **Focused views:** Keep a top-level map plus targeted flow views rather than one cluttered diagram.
- **No generated exports:** Never commit LikeC4 HTML/JSON exports unless explicitly tracked.

## Workflow

1. Compare changed source files against `docs/architecture.c4`.
2. Update `specification`, `model`, and `views` to match the current code.
3. Validate from the repository root and fix all errors/warnings:
   ```sh
   likec4 validate docs
   ```

## Repository guide

- **Root and boundaries:** Keep the root element ID `rs` (`oakentower-rs`) and its top-level groups (`foundation`, `combat`, `search`, `run`, `evidence`, `ports`) aligned with `crates/`, `apps/cli`, `data/`, and `docs/internals/01_architecture.md`.
- **Edge direction:** Verify data and computation direction in source code before adding an arrow; do not mirror Cargo dependencies blindly.
- **Views:**
  - `rustMap`: top-level workspace overview of `rs`.
  - `combatLoop`: combat setup, timeline, mechanics, effects, trace, and accounting inside `rs.combat`.
  - `layoutSearch`: search board, layout candidates, evaluation, optimization, and API output.
  - `runCycle`: run loop, environment, shop, rewards, RNG, fight gains, and API.
  - `replayChecks`: observed fixtures, replay diffs, accuracy totals, records, and CLI checks.
  - `contracts`: shared inputs (`rs.foundation`) and public interfaces (`rs.ports`: API, static rules, WASM, CLI).
