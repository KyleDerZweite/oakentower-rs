# Patch Notes

Formatted changelog of Oaken Tower patches, rebuilt retroactively from public
Steam announcements and SteamDB patch notes. Optional patch-note images and
assets live under [`data/patch-notes/<version>/`](data/patch-notes/README.md).

Check [`GAME_VERSION`](GAME_VERSION) for the snapshot currently stored in this
repository. That version may lag behind the newest game patch.

## v0.6.5.6 (November 2026)

Cross-promotional collaboration item released alongside Steam Auto Battler Fest,
plus balance adjustments.

### New Content

- **Mug of Bock (Legendary Artifact):** Inspired by *Dwarves: Glory, Death & Loot!*
  (by Hamma Studios). 7.0s cooldown, 0 damage, 2 charges. On Trigger: Inflict
  150 Poison to yourself and trigger adjacent items.

![Mug of Bock icon](data/patch-notes/v0.6.5.6/mug_of_bock.png)

![Mug of Bock item card](data/patch-notes/v0.6.5.6/mug_of_bock_card.png)

**The Oaken Log** was also added to *Dwarves: Glory, Death & Loot!* as part of
the collaboration.

![The Oaken Log in Dwarves: Glory, Death & Loot!](data/patch-notes/v0.6.5.6/the_oaken_log_collab.png)

### Balance Changes

- **Buffs:**
  - **Sharpsteel (Common):** Cost `30 -> 25`.
  - **Jade (Special):** Cooldown `2.9s -> 2.2s`.
  - **Kingslayer (Legendary):** Cooldown `3.6s -> 3.4s`.
  - **Vitality Slot (Slot Buff):** Healing to Max HP `3 -> 4` times.
- **Adjustments:**
  - **Trident (Rare):** Cooldown `2.2s -> 2.0s`, damage `15 -> 10`.
- **Nerfs:**
  - **Frog Idol (Epic):** Cost `45 -> 50`.
  - **Rainbow Rod (Legendary):** Cost `50 -> 55`.

## v0.6.5.5 (October 27, 2026)

Balance follow-up and bug fix. Includes a community call-out for GameMaker
Awards nominations.

### Balance Changes

- **Poison Dagger:** Adjusted permanent poison progression from `+1 / +2` to
  `+1 bonus / +1 permanent` at 1 and 2 stars.
- **Rainbow Rod:** Cooldown `3.1s -> 3.5s`.

### Bug Fixes

- **Cannon:** Fixed scaling to gain `30 / 50 / 70%` of bomb stats instead of
  the old `25 / 33 / 50%` values.

## v0.6.5.4 (October 26, 2026)

Balance pass and early framework work for upcoming Mythical rarity items.

![Mythical items preview](data/patch-notes/v0.6.5.4/mythical_items_preview.png)

### Balance Changes

- **Buffs:**
  - **Cannon:** Cooldown `3.3s -> 3.0s`.
  - **Wrench:** Cooldown `5.1s -> 4.5s`.
  - **Arson Bomb / Bio Bomb / Heavy Bomb:** Cooldown `6.0s -> 5.5s`.
  - **Venom Ring:** Poison `5 -> 25`.
- **Nerfs:**
  - **Fairytale:** Heal `8 -> 7`.
  - **Frog Idol:** Cooldown `12s -> 10s`, charges `2 -> 1`.
  - **Blood Pact:** Cost `30 -> 35`.
  - **Sanguine Blade:** Damage `20 -> 15`.
  - **Crimson Amulet:** Damage `60 -> 55`.
- **Adjustments & Reworks:**
  - **Lily Pad Charm:** Now triggers the Fairy item above it instead of to the right.
  - **Poison Dagger:** Cooldown `2.9s -> 3.3s`. Gains permanent Poison on trigger
    (`1 / 2 / 3` at 1, 2, 3 stars) while keeping 2x debuff application at 3 stars.

## v0.6.5.3 (September 30, 2026)

Small hotfix for Steam Deck dragging and potion animation.

### Bug Fixes

- **[Steam Deck]:** Fixed dragging individual items when stacked.
- **Lesser HP Potion:** Fixed incorrect use animation.

## v0.6.5.2 (September 29, 2026)

Hotfix for text, crashes, Steam Deck, and Duos lobby sync.

### Bug Fixes & Improvements

- **Bomb Wagon:** Corrected 0-star text to state "give bonus charges".
- Fixed crashes related to Steam connection issues.
- **[Steam Deck]:** Fixed touchscreen item dragging.
- **[Duos]:** Lobbies now sync Casual / Ranked selection every 0.3 seconds.

![Duos combat log 20-second timer](data/patch-notes/v0.6.5.2/duos_combat_log_timer.png)

## v0.6.5.1 (September 29, 2026)

Hotfix reverting an item change and optimizing infobox rendering.

### Changes & Fixes

- **Elvish Orb:** Reverted the charge/balance change from v0.6.5 back to its
  previous behavior.
- Keyword display updates and infobox optimizations to reduce stuttering on
  large item-stack triggers.

## v0.6.5 (September 28, 2026)

Balance pass, keyword highlighting, clearer tooltips, Duos updates, and bug fixes.

### Balance Changes

- **Poison Dagger:** Cost `35g -> 30g`.
- **Frog Idol:** Cost `40g -> 45g`; Fairy type-specific buff `+3 Heal -> +2 Heal`.
- **Sanguine Blade:** Damage `25 -> 20`.
- **Bomb Wagon:** Cooldown `9.0s -> 8.0s`.
- **Cannon:** Cooldown `3.4s -> 3.3s`, cost `55g -> 50g`.
- **Blazing Bull:** Shield `10 -> 20`.
- **Cutlass:** Damage `25 -> 40`.
- **Elvish Orb:** Charges `0 -> 2` (later reverted in v0.6.5.1).

### Quality of Life & Other Changes

- Added keyword highlighting to all items and potions.

![Keyword highlighting](data/patch-notes/v0.6.5/keyword_highlighting.png)
- Items can be rotated with **TAB** when using the *Packing Lesson* perk.
- Added new SFX and VFX for *Crownforge Brew*.
- Extended accidental-click delay from *Rare Find* to other perk pop-ups.
- Updated **Lifesteal** tooltip from "Heal equal to..." to "Restore HP equal to...".
- **[Duos]:** Auto-start fights after 0.5s for view sync; added Tuesday-night
  Steam maintenance warning; added Endless Mode / Ranked end-game pings.

### Bug Fixes

- Fixed *Frozen Jaw* causing decimal enemy HP display.
- Fixed *Gambit* / *Risky Business* achievement unlock rules.
- **[Duos]:** Fixed random pack sync, lobby emote placement, overlapping
  ADD/Endless buttons, *Wardbinder* ping crash, and loss protection when a
  teammate leaves.

## v0.6.4 (September 24, 2026)

Balance pass, Duos networking improvements, Turkish localization, and bug fixes.

### Balance Changes

- **Buffs:**
  - **Fiery War Axe:** Burn `10 -> 12`, damage `10 -> 20`.
  - **Paladin's Hammer:** Damage `8 -> 12`.
  - **Warrior Shield:** Shield `100 -> 120`.
  - **Bulwark:** Cost `35g -> 30g`, cooldown `3.6s -> 3.5s`.
  - **Brass Shield:** Cooldown `2.5s -> 2.4s`.
  - **Chronomancer ("Request Artifact", d6):** Granted Time Pendant now has
    `-0.2s` cooldown.
  - **Midas' Regards (Perk):** Starting gold `+5 -> +8`.
- **Nerfs:**
  - **Blood Pact:** Cooldown `3.6s -> 3.8s`.

### Duos Improvements

- Upgraded networking and lobby stability.
- Added **Add Friend** button inside Duos lobbies.
- Added post-fight ACK call to fix the "Waiting..." screen bug.
- Retries player-ready calls every second.
- **Seer:** Replaced Shards option with a day-based teammate potion
  (*Fury Potion*, *Liquid Knowledge*, or *Starlight Potion*).
- Added Endless Mode ping option in lobbies.

### Quality of Life & Other Improvements

- Added Turkish translation (labeled "Fan-made", alongside Danish).
- Updated **Merge** perk sprite to a more prominent red.
- Added 0.7s click delay on the *Rare Find* pop-up.
- Improved backend balance analysis tooling.

### Bug Fixes

- Fixed *Frozen Jaw* `x2.5` crit nerf applying only to melee weapons.
- Fixed *Crook* always displaying as *Fluffeh's Crook*.
- Fixed *Pyramid* sometimes granting more than one debuff.
- Fixed Hong Kong server leaderboard uploads.
- Fixed several translation errors.
