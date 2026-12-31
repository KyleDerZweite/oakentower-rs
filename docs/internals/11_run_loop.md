# Playing a whole run

[`oakentower-run`](../../crates/run) steps a complete run: encounters, shop,
rewards, fight, next day, until the run ends. It joins the
[shop](08_shop.md), [rewards](09_rewards.md), [run rules](10_run.md) and the
combat simulator.

## Usage

```rust
let rules = GameRules::from_catalog(&catalog)?;
let mut rng = Well512::seeded(7);
let mut run = Run::new(setup, TypeReads::complete(), &rules, &mut rng)?;

while !matches!(run.state.phase, Phase::Over(_)) {
    let action = if run.state.phase == Phase::Fight {
        let report = run.simulate_fight(&opponent, &rules, SimConfig::default(), &mut rng)?;
        // report.unsupported names what the simulator leaves out.
        RunAction::SettleFight(report.result)
    } else {
        pick(run.legal_actions(&rules))
    };
    run.apply(&action, &rules, &mut rng)?;
}
```

- `Run` is plain data. `Run::state` is the `RunState`, `Run::shop` the open shop.
- `Run::apply` carries out one `RunAction`. After an error, neither the run
  (state, open and potion shop, frozen offers, type reads, Hoard flag) nor the
  random stream has changed. Shop creation, rerolls and fight settlement stage
  their work on clones and commit once. Purchases and potion takes commit the
  state first and remove the offer only after it succeeds. The transaction and
  item-ID rules are in [Atomic actions and item IDs](10_run.md#atomic-actions-and-item-ids),
  with `crates/run/tests/atomic.rs` as the regression test.
- `Run::legal_actions` lists every action that changes something. It leaves out
  turning items without a direction. `Run::is_legal` checks a single action.
  `RunState::allows` answers most of them with the checks that `RunState::apply` starts
  with, and tries the rest on a clone.
- Shops, rewards and fights draw from the same stream. The same seed and actions
  give the same run. To save a run in memory, clone it together with the stream. The
  [API](12_api.md#run) saves both as JSON and loads them again.

`RunSetup` takes the active packs. The item pools follow from them. All crates
share one type for them, `RunPools`, which also holds copies added during the run.

## Order of a day

1. The [new day](10_run.md#order-of-a-new-day) changes the run and draws the
   encounters.
2. The player chooses encounters and blessings, takes rewards and the potion of
   the fountain, finishes side events, and visits the potion shop.
3. `OpenShop` creates the first shop. Frozen offers of the day before come first.
   It needs `RunState::pending` to be empty.
4. The player buys, rerolls, freezes, buys XP and arranges the tower. Items and
   products can also be used, moved and sold before the shop opens.
5. `LeaveShop` keeps the frozen offers and starts the fight.
6. `SettleFight` applies the result and starts the next day.

XP, rerolls and leaving need an open shop.

## Purchases

- The player pays the price of the offer. The item keeps that price, also after a
  sale, and the extra stats of a Lucky Shop. Then it merges.
- With Reflection, the first item bought comes with a second copy of the same
  price and stats. Items from rewards do not count.
- A Value Potion takes an item offer for free, Royal Drops take three copies. The
  first two copies are plain. The last one is the offer with its price and stats.
  Until the player has picked an offer with `TakeOffer`, nothing else is legal.
  Without an item offer, the potion cannot be used.
- Flash Sale lasts until any reroll, also a free one. Without a reroll, the shop
  of the next day is on sale too.
- The Dragon's Hoard waits from the start of day 10 for a reroll that is not lucky.
- One Discount License counts. More of them do not lower the price further.

## Fights

`Run::simulate_fight` fights with the tower of the run against a `BoardSnapshot`
from the caller. The tower has its items with permanent stats, Types, price and
direction, its slots, max HP, level, packs, Shock damage and the rules of Chosen,
Turtle and Heavy Armor. `Run::fight_setup` returns the same starting state for
callers that want to run `CombatEngine` themselves.

The run does not change until `SettleFight`. It adds permanent stats, max HP,
Shock damage and gold, then counts the win or loss. The fight phase ends with it,
so gains cannot be applied twice. `FightResult::without_gains` settles a fight
without a simulation.

`FightReport::unsupported` lists everything the simulator leaves out:

- `Ability`: an item whose ability in fights is missing or incomplete, on either
  tower.
- `Slot`: a slot whose effect in fights is missing, currently Frog and Lifesteal.
- `Reward`: an item that gives products, income or progress for its casts, such
  as Piggy Bank or Brew Today. The entry has the number of casts. The caller can
  add the reward to the state before it settles the fight. Wild Magic is listed
  here too, because the run keeps the old item and does not learn the new one.

A fight without a winner within the tick limit is an error, not a loss.

`FightEnd` classifies the end for a caller that runs the combat engine itself:
`FightEnd::classify(completed, engine.state.winner)` returns `Won`, `Lost` or `Unfinished`, and
`FightEnd::of_result(&simulate_fight(...))` maps `FightError::NoWinner` to `Unfinished`. An
`Unfinished` fight and the entries of `FightReport::unsupported` are never a loss. The rounded reward
totals use `oakentower_environment::economy::FightRewards`, the same helper `Run::settle` calls. The
economy-only day, level, XP, HP, gold and training calculations are listed in
[Reusable economy calculations](10_run.md#reusable-economy-calculations) and exposed as the
[`progression` API](12_api.md#progression).

## What recordings confirm

A [test](../../crates/run/tests/recorded.rs) replays 49 days of 6 recorded runs
through `Run`. It checks the gold after every step, the XP and level of each
morning, and all first shops with their prices. The random state is set to the
recorded one before each first shop.

- All 26 purchases cost exactly the price of the offer.
- All 46 levels cost the missing XP.
- XP and level of all 49 mornings follow from the days before. So does the gold on
  41 of them, if Priest gave 10 gold, and Salesman and Celestia 15 on one day each.
  The other 8 days have gold from sources that the recording does not show.
- In three runs, the lives run out in the simulation on exactly the day with 45
  more gold, which fits Miriel.

Over all recordings, 386 single purchases cost exactly the price of the offer.

The recordings do not show encounters, lives, rewards, the inventory or fights of
these runs, so the test sets the owned items of each day.

**Not confirmed by a recording:** everything under [Purchases](#purchases) except
the price that is paid, the order of encounters, potion shop and first shop, and
which gains of a fight reach the run.

## Limits

- **Side events:** the caller decides what the player hits in the fruit game and
  where the prize wheel stops. `legal_actions` lists all 11 prizes and a fruit game
  with nothing hit, so replace the outcome before you apply the action. The chance
  of each prize is [not known](10_run.md#unknown).
- **Rating** is not part of a run. The Shady Dealer's trade only sets the flag
  `rating_trade`.
- **Animations** draw from the same stream in the game, also while the player
  waits. They are left out, so a seed does not reproduce a recorded run.
- **Shield of Heavy Armor:** 10% of max HP. How the game rounds it is not known,
  so it is not rounded.
- **XP before the first shop:** the recordings only show it with an open shop, so
  it is not legal earlier.
- **Rerolls with a reward on display** are not legal. Whether the game allows them
  is not known.
- **Opponents** come from the caller.
- **Duos:** [passing items](10_run.md#passing) and the partner are not part of a run
  yet.

A recording of one run with gold, items with stats and price, pending choices and
max HP after every action would settle the rules for purchases. For Heavy Armor,
one recorded fight with a max HP that is not a multiple of 10 is enough.
