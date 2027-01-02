# Pack selection

A run always includes at least 8 active packs in addition to Neutral items.

- If the player selects fewer than 8 packs, including selecting none at all, the
  game fills the selection up to 8 with random packs.
- Selecting more than 8 packs is allowed; all selected packs stay active.
- Because the minimum is 8, a run with zero active packs can never occur in the
  game, and the essence pool always contains at least 8 pack essences.

## Evidence

Confirmed by in-game observation and the pack selection tips (`packs_tip1`,
`packs_tip2`, `packs_tip3`) in [`data/locales/en.json`](../locales/en.json) for
the version in [GAME_VERSION](../../GAME_VERSION). The exact RNG draw order used
to fill missing packs at run start is not yet confirmed by a recording.
