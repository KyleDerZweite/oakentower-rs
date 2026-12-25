# Game quirks

The simulator matches the current game, including behavior that looks
unintended. Each case is a `GameQuirk` in
[`quirks.rs`](../../crates/combat/src/quirks.rs). `SimConfig::quirks` holds the
active quirks and enables all of them by default.

## Add a quirk

1. Add an entry to `game_quirks!` with its slug, the current and likely
   intended behavior, and the game version in which it was last confirmed.
2. Check it where the behavior differs, with `quirks.has(GameQuirk::Name)`.
   Mechanics read the set from `Clock::quirks`.
3. Test the behavior with the quirk on and off in
   [`tests/quirks.rs`](../../crates/combat/tests/quirks.rs).

If a quirk still exists after a game update, raise its `confirmed_in` version.

## Remove a quirk

Once the game fixes a quirk, delete its entry. The compiler then reports every
check, as does `rg GameQuirk::Name`. Keep the branch without the quirk and delete
the other branch and its test.
