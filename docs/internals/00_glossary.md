# Simulator glossary

## Game data

- **Patch** is the game version currently maintained by this repository in
  [GAME_VERSION](../../GAME_VERSION) (not necessarily the latest live release
  of Oaken Tower).
- **Catalog** is a local snapshot of static game records. Different revisions can share a patch.
- **ID** is a record's directory name within a collection, such as `bone_club` in `items`.
- **Star level** is the item's upgrade tier. Level 0 is plain and levels 1 through 3 are upgrades.
- **Slot index** numbers a tower's 6 slots (3 rows of 2) from `0` (top left) to `5` (bottom right), row by row:
  `0 1`, `2 3`, `4 5`. Both sides and all formats use it.
- **Rotation** is the direction an item faces. Directional abilities target the slot it faces.
- **Board** is the arrangement of items and their modifiers on one tower.

## Combat and replay

- **Cooldown** is the interval between activations. Catalog values use seconds. The benchmark API uses milliseconds.
- **Hit** is a damage event. A projectile can land later than the activation that launched it.
- **Hit distance** is how close a projectile must be to its target to hit, in pixels. It is
  measured from the box around the rotated sprite, or from the center with `--without-quirk
  spin_changes_hit_distance`.
- **Strict replay** also repeats the random draws of visual effects. See [Repeat the random draws](../user/00_cli.md#repeat-the-random-draws).
- **Launch tick** is the tick on which a projectile appears. If an item launches it during its turn, it
  only drifts straight ahead at launch speed. If a Multicast timer launches it, it moves normally.
  Curved projectiles start their curve on the next tick in both cases.
- **Start of Combat** effects run once on the first tick, or twice on a Night Slot.
  The effect of an item that Wild Magic creates runs one tick later.
- **Bonus** stats last for one fight. **Permanent** stats stay on the item afterwards.
- **Trigger** is one cast of an item. Every Multicast cast and every cast caused by another item counts.
- **Type** is an item's class, such as `Sword`, or a thematic Type, such as `Frosty`. The thematic
  Types are the item's packs except `Neutral`. Only these can be added during a fight.
- **Frame** is one tick at 60 FPS. Timers store whole frames and cut off the rest on every change, so
  a 4.1 s cooldown at 2x speed runs for 122 frames.
- **Turn** is the moment an item, projectile kind or step of the fight acts within a tick. Timers run
  first, in their own [fixed order](../../crates/combat/src/timeline/event.rs). The
  [turn order](../../crates/combat/src/timeline/turns.rs) is the same for both sides.
- **Result check** is the turn that ends the fight once a tower is below 1 HP. It fixes the final HP
  of both towers, including heals above the maximum. Items stop acting. All projectiles
  still in the air hit at the end of that tick, but only their effect on Shield is kept.
- **DPS** is damage per second. The benchmark divides total damage by the entire simulation duration.
- **Seed** initializes a random number generator (RNG). Each **draw** advances its state.
- **Benchmark** is a synthetic workload with known inputs and repeatable output.
- **Fixture** is a test case with starting conditions and independently expected observations.
- **OTFR** stands for [OakenTower Fight Record](02_otfr.md), the proposed format for replaying a recorded fight.
- **OTRR** stands for [OakenTower Run Record](07_otrr.md), the format for the decisions of a whole run.

## Run

- **Phase** is what a run waits for: an encounter, a blessing, the shop, a fight or nothing more.
- **Pending effect** is a reward, free offer or event that the player has to resolve before the shop opens or ends.
- **Settling** a fight applies its result and lasting gains to the run and starts the next day.

## Shop

- **Shop odds** are the probabilities of each rarity for one roll at a given level.
- **Luck** affects lucky rerolls separately from the rarity table. The API reports scheduled gains.
- **Lucky Shop** is a [special shop](08_shop.md#lucky-shops) that a reroll can open. `data/lucky-shops` lists all variants.
- **Guaranteed Lucky Reroll** opens a Lucky Shop regardless of Luck.
