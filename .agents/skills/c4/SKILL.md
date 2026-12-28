---
name: c4
description: Maintain and validate this repository's native LikeC4 architecture model in docs/architecture.c4.
---

Use this skill when updating or checking `docs/architecture.c4`, or after
architectural changes that add, remove, rename, or rewire modules, interfaces,
or data flows in this repository.

## 1. Scope and boundaries

- `docs/architecture.c4` is the canonical, self-contained LikeC4 model for this
  repository.
- Model only elements and relationships owned by this repository. Do not
  introduce undeclared external elements or cross-repository edges.
- Keep all names, descriptions, and labels accurate to the current source tree
  and free of local filesystem paths, temporary plans, or unverified claims.

## 2. Modeling conventions

- Use native LikeC4 syntax with clear `specification`, `model`, and `views`
  blocks.
- Keep element identifiers stable so downstream references and views do not
  break unnecessarily. Rename or remove identifiers only when the underlying
  component is actually renamed or removed.
- Describe relationships by the concrete data, contract, or computation moving
  between elements rather than vague labels.
- Keep views focused on meaningful slices of the architecture (such as a
  top-level map and key internal flows) rather than duplicating every node in
  one unreadable diagram.

## 3. Update workflow

1. Inspect the relevant source files and compare them against
   `docs/architecture.c4`.
2. Update `specification`, `model`, and `views` to reflect the current
   structure and relationships.
3. Validate the model with native LikeC4 from the repository root:

   ```sh
   likec4 validate docs
   ```

4. Fix every validation error or broken reference before finishing.
5. Do not commit generated LikeC4 HTML or JSON exports unless this repository
   explicitly tracks them.

## 4. Simulator views

Keep the root identifier `rs`. Start with `rustMap` and check the affected
flow against the crate sources and `apps/cli`.

- Use `combatLoop` for scheduling, effects and fight results.
- Use `layoutSearch` and `runCycle` to trace how callers use fight results.
- Use `replayChecks` for fixture comparisons and accuracy totals.
- Use `contracts` for catalog inputs, record formats, the API, WASM and CLI.

Check the crate map in `docs/internals/01_architecture.md` for related
changes. Arrows show how data and computations flow, so a Cargo dependency
alone does not establish the direction of an arrow.
