# API for websites and bots

[`oakentower-api`](../../crates/api) is the stable face of the simulators. It has no filesystem
access and no system randomness, and it builds for `wasm32-unknown-unknown`. The JavaScript bindings are
in a crate of their own, [`oakentower-wasm`](14_wasm.md).

Every module stands alone. It takes all it needs as input and returns a result. None of them needs a
run. Only `run` plays one, on top of [`oakentower-run`](11_run_loop.md).

| Module | Entry points |
| --- | --- |
| [`shop`](#shop) | `Shop::start`, `Shop::apply`, `Shop::prices`, `Shop::chances`, `Shop::search`, `Shop::plan`, `Shop::rules` |
| [`loot`](#loot) | `Loot::open`, `Loot::open_next`, `Loot::chances`, `Loot::batch`, `Loot::rules` |
| [`health`](#health) | `health::table`, `health::rules` |
| [`progression`](#progression) | `progression::start`, `progression::apply` |
| [`encounters`](#encounters) | `Encounters::options`, `Encounters::draw`, `Encounters::choose`, `Encounters::choose_blessing`, `Encounters::rules` |
| [`run`](#run) | `Run::start`, `Run::legal_actions`, `Run::apply`, `Run::tower`, `Run::to_shop`, `Run::from_shop`, `Run::return_shop`, `Run::rules` |
| [`fight`](#fight) | `Fight::run`, `Fight::batch`, `Fight::support`, `Fight::rules` |
| [`placement`](#placement) | `Placer::score`, `Placer::compare`, `Placer::finish`, `Placer::oak_score`, `Placer::oak_compare`, `Placer::oak_finish`, `Placer::rules` |
| [`build_code`](#build-codes) | `BuildCode::decode`, `BuildCode::encode`, `BuildCode::rules` |
| [`static_rules`](#static-rules) | `static_rules::static_rules` |

## Boundary

- **Here:** rules, chances, prices, counts and typed errors.
- **In the consumer:** texts, translations, images, layout, rounding for display, storage and the number
  of workers. Products are named by `kind` and `id`, which point to a record of the catalog.

## Requests and results

Each entry point except `rules` takes one request and returns one result. `call` runs it on JSON text,
so a binding only passes strings on. `rules` needs no input, and its list serializes to JSON as well.

- **Input:** an unknown field is an error. Fields with a default can be left out.
- **Output:** new fields can appear without a new schema. A consumer should ignore those it does not know.
- **Numbers:** every number is exact in JavaScript. Chances go from 0 to 1.

An error is `{"code": "...", "message": "..."}`. The codes in `ErrorCode` are stable. The message is
English text for developers and can change. After an error, the caller still has its old state.

## Catalog without files

`oaken-rs bundle <out.json>` writes all collections and the game version into one file. In Rust,
`Catalog::to_bundle` gives the same text. `Catalog::from_bundle` reads it, and the result equals the
catalog from the data directory. A bundle of another game version is an error.

```rust
use oakentower_api::{Catalog, call, loot::Loot, shop::Shop};

let bundle = Catalog::load_default()?.to_bundle();

// From here on without a filesystem.
let catalog = Catalog::from_bundle(&bundle)?;
let shop = Shop::new(&catalog)?;
let loot = Loot::new(&catalog)?;
let error = call("{}", |request| shop.start(request)).unwrap_err();
assert!(error.contains(r#""code":"invalid_input""#));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Saved states

`start`, `apply`, `open` and `open_next` return the state as `saved`. Store it, and send it back
unchanged to go on. A state read from JSON goes on exactly like one that was never stored.

| Field | Content |
| --- | --- |
| `module` | `shop`, `loot` or `run` |
| `schema` | Layout of `state`, counted per module |
| `game_version` | Version the state belongs to |
| `random` | 16 WELL512 `words` and a `cursor` from 0 to 15 |
| `state` | The state of the module |

The `state` of [`progression`](#progression) is plain input without this header. Store the game version with it.

A wrong header gives `wrong_module`, `unsupported_schema` or `unsupported_game_version`. The header is
checked first, so an old state never fails with a confusing field error.

Raise `SCHEMA` of a module whenever its state changes its layout or meaning. The types of `state` are
separate from those of the simulator crates, so a change inside a simulator needs no new schema. An
optional field that is left out when unused needs none either.

`state.setup` has the same fields as the input and can be changed between two actions, for example after
the player gained a level. It is checked again with every request.

## Randomness

`random` in a request is one of these:

- `{"from": "seed", "seed": 7, "index": 0}`: sample `index` of a seed. `index` is 0 if left out.
- `{"from": "state", "words": [...], "cursor": 0}`: a known state, such as one from a recorded game.

The seeding of the game has only 65,536 different streams. That is too few for a large batch, so samples
fill all 512 bits from `seed` and `index` instead. A `seed` here is not a seed of the game.

## Batches

A batch runs samples `offset` to `offset + count - 1` of a `seed`. One block has at most 1,000,000.

- Every sample has its own stream. Blocks can run in any order, in any size and on any number of workers.
- A result only holds counts and sums, never averages. Add the numbers of all blocks, then divide once. A
  shop search returns one value per sample instead. Put the lists of the blocks one after the other.
- There are no callbacks. For progress or a stop button, use small blocks.
- Sample 77 of a batch is the opening with `"index": 77` and the same seed.

`Loot::batch`, `Fight::batch` and `Shop::search` work this way.

## Shop

The setup is a free choice of `level`, `day`, `packs`, `luck`, `credits`, `modifiers` and `owned` items.
There is a gold limit only if the setup has `gold`. The actions are `reroll`, `buy`, `set_frozen` and
`next_day`.

```rust
use oakentower_api::{Catalog, call, shop::Shop};
use serde_json::{Value, json};

let shop = Shop::new(&Catalog::load_default()?)?;
let start = json!({
    "setup": {"level": 4, "day": 8, "packs": ["dark", "moon"], "luck": 3},
    "random": {"from": "seed", "seed": 7},
});
let step: Value = serde_json::from_str(&call(&start.to_string(), |r| shop.start(r))?)?;
assert_eq!(step["prices"]["reroll"]["price"], 3.0);

let reroll = json!({"saved": step["saved"], "action": {"type": "reroll"}});
let step: Value = serde_json::from_str(&call(&reroll.to_string(), |r| shop.apply(r))?)?;
assert_eq!(step["event"]["type"], "rerolled");
assert_eq!(step["saved"]["state"]["shop"]["offers"].as_array().unwrap().len(), 7);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **`buy`** adds an item to `owned` without merging copies. Change `owned` after a merge or a sale.
- **`next_day`** raises the day and opens its shop with the frozen offers. It adds no gold, XP or Luck.
- **`flash_sale`** makes the first shop of a day cheaper until a reroll. Turn it on for days 3, 8 and 11.
- With no owned items, the Lucky Shop that sells owned items draws ordinary offers.
  It keeps its Lucky Shop ID and uses the same credits as any other Lucky Shop.

`chances` returns, without a draw:

- `offers`: every product of an ordinary offer, with its chance per offer and per shop. Frozen offers are
  not included.
- `repeated_item`: the item of Mass Production on day 3.
- `lucky_shops`: each Lucky Shop the next reroll can open. Their products are not part of `offers`.
- `needs_owned_item`: always `false`. This field remains available for older clients.

`search` counts the shops until enough copies of a product were offered, once per sample. `null` means
that the limit came first. `plan` tells what a number of shops costs.

```rust
use oakentower_api::{Catalog, call, shop::Shop};
use serde_json::{Value, json};

let shop = Shop::new(&Catalog::load_default()?)?;
let search = json!({
    "setup": {
        "level": 5, "day": 9, "packs": ["dark", "moon"], "luck": 5,
        "owned": [{"item": "hook"}],
    },
    "product": {"kind": "item", "id": "hook"},
    "copies": 3,
    "rerolls_per_day": 10,
    "limit": 200,
    "block": {"seed": 1, "offset": 0, "count": 20},
});
let found: Value = serde_json::from_str(&call(&search.to_string(), |r| shop.search(r))?)?;
assert_eq!(found["shops"].as_array().unwrap().len(), 20);

let plan = json!({"shops": 36, "rerolls_per_day": 17});
let plan: Value = serde_json::from_str(&call(&plan.to_string(), Shop::plan)?)?;
assert_eq!(plan, json!({"days": 2, "rerolls": 34, "gold": 114.0}));
# Ok::<(), Box<dyn std::error::Error>>(())
```

- The setup stays the same for the whole search. The day does not advance, found copies do not count as
  owned, and `gold` and `credits` do not matter.
- Searches accept an empty `owned` list at any Luck. An owned item raises the chance of its pack.
- `plan` counts only rerolls, with `credits` and `cheaper_rerolls` if given, and no purchases.

The rules are in [Shops and rerolls](08_shop.md). The potion shop is not part of this module.

## Loot

`open` opens a chest or a present, `open_next` another one with the same stream. The rewards are in
`saved.state.offers`, from left to right. `chances` gives each reward the chance to be among the offers
and the average number of offers. `batch` counts many openings.

```rust
use oakentower_api::{Catalog, call, loot::Loot};
use serde_json::{Value, json};

let loot = Loot::new(&Catalog::load_default()?)?;
let request = json!({
    "container": {"kind": "chest", "id": "essence"},
    "setup": {"packs": ["dark", "moon", "elven"]},
});
let chances: Value = serde_json::from_str(&call(&request.to_string(), |r| loot.chances(r))?)?;
let chance = chances["rewards"][0]["chance"].as_f64().unwrap();
assert!((chance - 2.0 / 3.0).abs() < 1e-12);

let mut request = request;
request["block"] = json!({"seed": 1, "offset": 0, "count": 1000});
let tally: Value = serde_json::from_str(&call(&request.to_string(), |r| loot.batch(r))?)?;
assert_eq!(tally["openings"], 1000);
# Ok::<(), Box<dyn std::error::Error>>(())
```

The module only opens. What a taken reward changes, such as the Backpack Chest adding its item to the
Epic pool, belongs to the caller. `extra_copies` in the setup covers it. The rules are in
[Presents, chests and merges](09_rewards.md).

## Health

One row per level with XP, income and max HP. `rewards` apply after the level they name, in their order.
The module needs no catalog.

```rust
use oakentower_api::{call, health};
use serde_json::{Value, json};

let request = json!({
    "start_max_hp": 500,
    "to_level": 3,
    "rewards": [{"type": "percent", "level": 2, "percent": 85}],
});
let table: Value = serde_json::from_str(&call(&request.to_string(), health::table)?)?;
assert_eq!(table["levels"][2]["max_hp"], 1638);
# Ok::<(), Box<dyn std::error::Error>>(())
```

A flat reward is `{"type": "add", "level": 5, "amount": 2500}`. The rules are in
[Run state and rules](10_run.md#max-hp-per-level).

## Progression

`progression` is the economy of a run without the run loop: day, level, XP, max HP, gold, income,
training spend and the totals a finished fight grants. A program that owns its own multi-day loop keeps
the `state` of each response and sends it back with the next action. It needs no catalog and no
randomness, and it schedules no shop, encounter, perk or item effect. The full run stays in
[`run`](#run).

- `start` returns the day 1 state: level 1, 0 XP, 55 gold, 45 income and 500 max HP.
- `apply` takes that `state` and one `action`:
  - `{"type": "gain_xp", "amount": 12}` adds XP and runs every level it reaches.
  - `{"type": "buy_xp"}` buys one pack of 4 XP for 4 gold.
  - `{"type": "buy_level"}` buys the XP missing for the next level, rounded to packs of 4.
  - `{"type": "next_day", "won": true}` advances the day, pays the current income and adds the daily
    4 XP plus 8 for a win or 4 for a loss.
  - `{"type": "fight_rewards", "max_hp": 30.4, "shock_damage": 5.6, "gold": 6.5}` adds the rounded
    totals of a **finished** fight.

The response has the new `state` and a `report` with the gold spent, XP gained, levels reached or the
rounded rewards. An unaffordable purchase is `not_enough_gold` and changes nothing.

```rust
use oakentower_api::{call, progression};
use serde_json::{Value, json};

let start: Value = serde_json::from_str(&call("{}", progression::start)?)?;
assert_eq!(start["state"]["gold"], 55);

let morning = json!({
    "state": start["state"],
    "action": {"type": "next_day", "won": true},
});
let morning: Value =
    serde_json::from_str(&call(&morning.to_string(), progression::apply)?)?;
assert_eq!(morning["state"]["day"], 2);
assert_eq!(morning["state"]["xp"], 12);
assert_eq!(morning["state"]["gold"], 100);

let buy = json!({"state": morning["state"], "action": {"type": "buy_level"}});
let leveled: Value = serde_json::from_str(&call(&buy.to_string(), progression::apply)?)?;
assert_eq!(leveled["state"]["level"], 2);
assert_eq!(leveled["state"]["max_hp"], 658);
assert_eq!(leveled["report"]["gold_spent"], 40);

let rewards = json!({
    "state": leveled["state"],
    "action": {"type": "fight_rewards", "max_hp": 10.0, "shock_damage": 0.0, "gold": 3.0},
});
let settled: Value =
    serde_json::from_str(&call(&rewards.to_string(), progression::apply)?)?;
assert_eq!(settled["state"]["gold"], 63);
# Ok::<(), Box<dyn std::error::Error>>(())
```

The same stateful calculator is [`Progress`](../../crates/environment/src/progression.rs) in
`oakentower-environment`; its formulas are the `economy` functions documented in
[Run state and rules](10_run.md#reusable-economy-calculations). Fight rewards only apply to a fight that
finished with a winner. The run crate classifies the end as `FightEnd::Won`, `FightEnd::Lost` or
`FightEnd::Unfinished`, and keeps unsupported effects in `FightReport::unsupported`; an unfinished fight
or an unsupported effect is never a loss.

## Encounters

`player` holds all numbers and belongings of a player. Every field can be left out and then has the
value of a new run, so a request only names what matters.

- `options` lists what `player.day` can offer, each with its chance. An option has its `cost`, whether it
  is `possible`, and the IDs of the items it can be used on as `targets`.
- `draw` picks the encounters of the day.
- `choose` applies one option of any encounter. `changes` holds the difference, `player` all values after.
- `choose_blessing` follows if the resulting `phase` is `blessing`.

```rust
use oakentower_api::{Catalog, call, encounters::Encounters};
use serde_json::{Value, json};

let encounters = Encounters::new(&Catalog::load_default()?)?;
let day = json!({"player": {"day": 3}});
let day: Value = serde_json::from_str(&call(&day.to_string(), |r| encounters.options(r))?)?;
assert_eq!(day["encounters"][0]["id"], "priest");

let choice = json!({
    "player": {"day": 3, "gold": 5, "max_hp": 1000},
    "encounter": "priest",
    "option": 0,
    "random": {"from": "seed", "seed": 7},
});
let chosen: Value = serde_json::from_str(&call(&choice.to_string(), |r| encounters.choose(r))?)?;
assert_eq!(chosen["changes"]["values"]["gold"], json!({"before": 5, "after": 15}));
assert_eq!(chosen["changes"]["values"]["max_hp"], json!({"before": 1000, "after": 1850}));
# Ok::<(), Box<dyn std::error::Error>>(())
```

An item in `player.items` needs an `id` and `item`. Without `stats`, it has the plain ones of its `star`.

- **`pending`**: rewards, the potion shop and side events wait there. This module does not resolve them.
- **`unsupported`** marks what no module simulates: `rating` for the Shady Dealer's trade, and
  `side_event` for the fruit game and the wheel, whose outcome the player decides by hand.

The rules are in [Run state and rules](10_run.md#encounters).

## Run

`start` begins a run, `legal_actions` lists what the player can do, and `apply` carries out one action.
The saved state is complete. A run that is written to a file and loaded again goes on exactly like one
that was never stored, with the same offers, draws and fractions.

```rust
use oakentower_api::{Catalog, call, run::Run, shop::Shop};
use serde_json::{Value, json};

let catalog = Catalog::load_default()?;
let (run, shop) = (Run::new(&catalog)?, Shop::new(&catalog)?);
let start = json!({"packs": ["dark", "moon"], "random": {"from": "seed", "seed": 7}});
let step: Value = serde_json::from_str(&call(&start.to_string(), |r| run.start(r))?)?;

let open = json!({"saved": step["saved"], "action": {"type": "open_shop"}});
let step: Value = serde_json::from_str(&call(&open.to_string(), |r| run.apply(r))?)?;
let legal = json!({"saved": step["saved"]}).to_string();
let actions: Value = serde_json::from_str(&call(&legal, |r| run.legal_actions(r))?)?;
assert!(actions["actions"].as_array().unwrap().contains(&json!({"type": "reroll"})));

// The same shop in the shop module, and back.
let open_shop: Value = serde_json::from_str(&call(&legal, |r| run.to_shop(r))?)?;
let reroll = json!({"saved": open_shop["saved"], "action": {"type": "reroll"}});
let rerolled: Value = serde_json::from_str(&call(&reroll.to_string(), |r| shop.apply(r))?)?;
let back = json!({"saved": step["saved"], "shop": rerolled["saved"]});
let back: Value = serde_json::from_str(&call(&back.to_string(), |r| run.return_shop(r))?)?;
assert_eq!(back["saved"]["state"]["shop"], rerolled["saved"]["state"]["shop"]);
assert_eq!(back["saved"]["random"], rerolled["saved"]["random"]);

let leave = json!({"saved": back["saved"], "action": {"type": "leave_shop"}});
let step: Value = serde_json::from_str(&call(&leave.to_string(), |r| run.apply(r))?)?;
let settle = json!({
    "saved": step["saved"],
    "action": {"type": "settle_fight", "result": {"won": true, "gains": {"max_hp": 10}}},
});
let step: Value = serde_json::from_str(&call(&settle.to_string(), |r| run.apply(r))?)?;
assert_eq!(step["saved"]["state"]["player"]["day"], 2);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **State:** `phase`, `player` with the same fields as for [encounters](#encounters), `shop`,
  `potion_shop`, `frozen` and a few flags. `player` can be changed between two actions.
- **Fight:** `legal_actions` is empty during a fight. `settle_fight` takes `won`, the lasting `gains` of
  the player's items by their ID, and the `random` state after the fight. Pass on `random` of the fight
  result. Without it, for example for a made-up result, the run goes on with the state from before the
  fight and draws the same words again.
- **Tower:** `tower` returns `day`, `packs`, `random` and the player's [tower](#tower) as a
  [fight](#fight) takes them. The items keep their IDs, so `gains` of a fight result name the same items. To
  start the fight with `random`, add `"from": "state"`.
- **Side events:** the list has every prize of the wheel and a fruit game with nothing hit. Put in the real
  outcome.

### Shop of a run

`state.shop` of a run and `state.shop` of the shop module are the same type.

| Entry point | Use |
| --- | --- |
| `to_shop` | The open shop of a run as a saved state of the shop module, with the same offers, prices and random words |
| `from_shop` | A new run at a saved shop. `xp`, `income`, `max_hp`, `lives` and `trophies` come from the request, because a shop does not know them. The setup needs `gold` |
| `return_shop` | The run goes on after rerolls and freezing in the shop module |

Buy in the run, not in the shop module. Only the run knows merges, potions and what an item cost, so
`return_shop` answers a shop with purchases or changed values with `shop_mismatch`. One case is not found:
a potion that was free and taken before another reroll.

The rules are in [Playing a whole run](11_run_loop.md).

## Tower

`fight` and `placement` take the same tower. Only `max_hp` is required.

| Part | Fields |
| --- | --- |
| Tower | `max_hp`, `hp`, `start_shield`, `level`, `shock_damage`, `perks`, `encounters`, `slots` |
| Slot | `kind`, `value`, `item` |
| Item | `id`, `item`, `star`, `rotation`, `types`, `stats`, `position` |
| `stats` | `cooldown`, `base_cooldown`, `damage`, `crit`, `shield`, `heal`, `bleed`, `burn`, `poison`, `shock`, `multicast`, `lifesteal`, `charges`, `max_charges`, `price`, `stacks`, `projectile_speed`, `projectile_scale`, `ranged`, `start_of_combat`, `activation_priority` |

- **Slot bonus:** the simulator adds the fixed bonus of a slot, such as Poison or Multicast. It is not part
  of `stats`, just as in a [fight record](02_otfr.md#starting-state). Take it off before you pass stats
  read from a screen that includes it.
- **Daily slots:** Time and Hex change the item for good between fights. That gain is part of `stats`,
  and the simulator adds nothing for it.
- **Slot `value`:** without it, the bonus is the one for the `day` of the fight. When the player got the
  slot does not matter.
- **Left out stats** have the value of the catalog for the star. An explicit `0` stays `0`, except for
  cooldowns, where it counts as left out.
- **Item `id`** only has to be unique within one tower. Copies of an item act from the lowest ID to the
  highest, also across both towers. For equal IDs, the player acts first.
- **`start_shield`** and max HP are never derived from `perks` or `encounters`. Of the perks, only Chosen,
  Turtle and Electric act in the fight itself.
- **`day`** is a field of the fight, because neither a tower nor a [build code](#build-codes) contains it.

In Rust, `Tower::from_board` reads a tower from the board of a fight record. It keeps everything the
simulator reads.

## Fight

The setup has the `day`, the `player`, the `opponent` and the options `speed` (1 or 2), `fps` (60, 90 or 120, default 60), `packs`, `duos`,
`extra_copies` and `disabled_quirks`. The opponent is `{"type": "tower", "tower": {...}}` or `{"type": "oak"}`.

- **`run`** simulates one fight and returns the winner, `ticks` (`fps` per second), `vitals`, `events`, per
  tower and item the damage and lasting gains, and the `random` state after the last tick for
  `settle_fight` of a [run](#run).
- **`batch`** repeats it for a [block](#batches) of at most 10,000 fights.
- **`support`** simulates nothing. It lists what the result leaves out.

```rust
use oakentower_api::{Catalog, call, fight::Fight};
use serde_json::{Value, json};

let fight = Fight::new(&Catalog::load_default()?)?;
let setup = json!({
    "day": 7,
    "player": {
        "max_hp": 900,
        "perks": ["perk4"],
        "slots": [
            {"kind": "poison", "item": {"id": 1, "item": "bone_club", "star": 1}},
            {"item": {"id": 2, "item": "amethyst_bow", "stats": {"crit": 40}}},
        ],
    },
    "opponent": {"type": "tower", "tower": {
        "max_hp": 700,
        "slots": [{"item": {"id": 1, "item": "hunters_tome"}}],
    }},
});

let request = json!({"setup": setup, "random": {"from": "seed", "seed": 7}});
let trace: Value = serde_json::from_str(&call(&request.to_string(), |r| fight.run(r))?)?;
assert_eq!(trace["winner"], "player");
assert_eq!(trace["vitals"][0]["player"]["hp"], 900.0);
assert_eq!(trace["events"][0]["type"], "triggered");
assert!(trace["player"]["items"][0]["damage"]["poison"].as_f64().unwrap() > 0.0);

let request = json!({"setup": setup, "block": {"seed": 7, "offset": 0, "count": 20}});
let tally: Value = serde_json::from_str(&call(&request.to_string(), |r| fight.batch(r))?)?;
assert_eq!(tally["fights"], 20);
assert_eq!(tally["samples"][0]["player"]["hp"], trace["player"]["hp"]);

let request = json!({"setup": setup});
let support: Value = serde_json::from_str(&call(&request.to_string(), |r| fight.support(r))?)?;
assert_eq!(support["complete"], true);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **`vitals`** has the state before the first tick and one entry for each tick that changed it. Between two
  entries, nothing changed.
- **Damage** counts before Shield and includes overkill. Sudden Death belongs to no item.
- **The Oak** always loses. Its damage is the negative `hp` in a trace and `overkill` in a batch.
- **Draw:** nobody won within 120 seconds, where the simulator stops.
- **Sums of a batch:** each value is rounded to 1/1024 before it is added, and cooldowns to about a
  millionth. This makes sums exact, so blocks give the same numbers in any order and size. That holds up to
  8 trillion per sum. `samples` holds the values of every fight without rounding.
- **Wild Magic** picks its new items from the pools of the run. They follow from `packs`, `duos` and
  `extra_copies`, as in [Loot](#loot). Without `packs`, it does nothing. The result lists the new item under
  the `id` and name of the old one, without `gains`.
- **Frame times** of a recorded fight are no input. The simulator uses a steady `fps`, so the flight of
  spinning projectiles can differ from a record that has them.

Each note of `support` names a `part` and its `coverage`:

| `coverage` | Meaning |
| --- | --- |
| `unsupported` | It acts in the fight and is left out |
| `missing_input` | It is left out until the request has the value in `missing` |
| `out_of_combat` | It pays off outside of the fight, which the result does not show |
| `unconfirmed` | It is simulated, but no recorded fight in `data/fixtures` contains it, or `detail` names what is open |

`complete` is `true` without notes of the first two kinds. A recorded fight with an item is evidence for the
item, not proof of every detail of its ability.

## Placement

The search scores every distinct order of the items by its damage to a target that never acts. HP and
Shield do not count then. With a `rival` in `setup`, the order that wins most often is the best one, and the
HP lead breaks ties. The scores are explained in
[Find the best placement](../user/02_placement.md#score).

1. Call `score` with blocks of layouts until they cover `layouts`. Blocks can run in any order and on any
   number of workers.
2. Join the `candidates` of all blocks and pass them to `finish`. After a stop, pass those you have.

```rust
use oakentower_api::{Catalog, call, placement::Placer};
use serde_json::{Value, json};

let placer = Placer::new(&Catalog::load_default()?)?;
let setup = json!({
    "day": 5,
    "tower": {
        "max_hp": 1000,
        "slots": [{"item": {"id": 1, "item": "bone_club"}}, {"kind": "damage"}],
    },
});

let mut candidates = Vec::new();
let (mut offset, mut layouts) = (0, 1);
while offset < layouts {
    let request = json!({"setup": setup, "block": {"offset": offset, "count": 4}});
    let block: Value = serde_json::from_str(&call(&request.to_string(), |r| placer.score(r))?)?;
    candidates.extend(block["candidates"].as_array().unwrap().clone());
    layouts = block["layouts"].as_u64().unwrap();
    offset += 4;
}
assert_eq!(layouts, 6);

let request = json!({"setup": setup, "candidates": candidates});
let result: Value = serde_json::from_str(&call(&request.to_string(), |r| placer.finish(r))?)?;
assert_eq!(result["current"]["items"][0]["slot"], 0);
assert_eq!(result["best"]["items"][0]["slot"], 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **`rival`** is a [tower](#tower) like `tower`. The score then has `win_rate` and `hp_lead` instead of
  `burst_dps`, `sustained_dps` and `carry_gain`.
- **`speed`** is the speed setting of the game, 1 (default) or 2, as in a fight. **`fps`** works the same way.
- **`finish`** simulates up to 25 orders with 32 seeds each. For six items without a rival, that is more
  simulated time than all blocks together.
- **`compare`** splits that work for a progress bar or a stop button. It takes the joined `candidates` and a
  `block` of `finalists`. Join the `compared` lists in order, take the first entry with the highest `score`
  and pass it to `finish` as the only candidate. The result is the same as with all candidates.
- **Rotation:** items turn only if `encounters` has the option that allows it (`backpack_girl2`). There are
  then more layouts.
- **`notes`** are those of `Fight::support` for this tower and the rival.

### Against the Oak

`oak_score`, `oak_compare` and `oak_finish` are the same three steps for the HP that the Oak loses. `setup`
is the same as for a [fight](#fight) with `{"type": "oak"}` as `opponent`, with all its options. Another opponent gives
`invalid_input`. The goals are explained in [Find the best placement](../user/02_placement.md#against-the-oak).

| Entry point | Request | Result |
| --- | --- | --- |
| `oak_score` | `setup`, `block` of layouts | `layouts`, `scored`, `candidates` |
| `oak_compare` | `setup`, `candidates`, `block` of finalists | `finalists`, `compared` |
| `oak_finish` | `setup`, `candidates` | `current`, `best_opening`, `best_total`, `notes` |

```rust
use oakentower_api::{Catalog, call, placement::Placer};
use serde_json::{Value, json};

let placer = Placer::new(&Catalog::load_default()?)?;
let setup = json!({
    "day": 5,
    "player": {
        "max_hp": 200,
        "slots": [{"item": {"id": 1, "item": "bone_club"}}, {"kind": "damage"}],
    },
    "opponent": {"type": "oak"},
});

let request = json!({"setup": setup, "block": {"offset": 0, "count": 1000}});
let block: Value = serde_json::from_str(&call(&request.to_string(), |r| placer.oak_score(r))?)?;
assert_eq!(block["layouts"], block["scored"]);

let request = json!({"setup": setup, "candidates": block["candidates"]});
let result: Value = serde_json::from_str(&call(&request.to_string(), |r| placer.oak_finish(r))?)?;
assert_eq!(result["best_total"]["items"][0]["slot"], 1);
assert_eq!(result["best_opening"]["layout"], result["best_total"]["layout"]);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **`opening_damage`** is the HP the Oak lost up to and including tick 1,800 at 1x speed and tick 900 at 2x, at 60 FPS.
  **`total_damage`** is the HP it lost until the tower fell. Both are means and include Sudden Death. They are
  equal if the tower fell before that tick.
- **Same fights as a batch:** the final pass uses samples 0 to 31 of seed 0. `total_damage` is the mean of
  the negative `opponent.hp` in the `samples` of `Fight::batch` with the items at their new places. Slots keep
  their `kind` and `value`. A moved item loses its recorded `position`.
- **`candidates`** of a block are its top 24 for each goal, up to 48. The final pass takes the top 24 of all
  blocks for each goal and the current order.
- **Ties** go to the current order, then to the higher value for the other goal, then to the lower `layout`.
- **`oak_compare`** leaves out layout 0, which `oak_finish` always simulates. Pick the winner of each goal from
  the joined `compared` lists by the rule for ties, and pass only these two to `oak_finish`. The result is the
  same as with all candidates.
- **`unfinished`** counts the fights of the final pass that reached the limit of 7,200 ticks. Their damage is
  cut off there.
- **Block size:** every request lists all layouts first. With rotation there can be tens of thousands, so use
  blocks of a few hundred.

## Build codes

`decode` turns the text that a player copies from the game into a [tower](#tower). `encode` writes one.

```rust
use oakentower_api::{Catalog, build_code::BuildCode, call};
use serde_json::{Value, json};

let codes = BuildCode::new(&Catalog::load_default()?)?;
let tower = json!({
    "max_hp": 900,
    "perks": ["perk4"],
    "slots": [{"kind": "poison", "item": {"id": 1, "item": "bone_club", "star": 1}}],
});
let request = json!({"tower": tower, "date": {"year": 2026, "month": 12, "day": 27}});
let written: Value = serde_json::from_str(&call(&request.to_string(), |r| codes.encode(r))?)?;

let request = json!({"code": written["code"]});
let read: Value = serde_json::from_str(&call(&request.to_string(), |r| codes.decode(r))?)?;
assert_eq!(read["tower"]["slots"][0]["item"]["item"], "bone_club");
assert_eq!(read["tower"]["perks"], json!(["perk4"]));
assert_eq!(read["estimated_day"], 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **`tower`** of `decode` is valid input for `fight` and `placement`. Slots have no `value`, so their bonus
  follows from the `day` of the fight, which no code contains.
- **`estimated_day`** is the most likely day of the run, or `null` if no day fits. Set it for the user, mark
  it as estimated and allow changes. See [how it is chosen](13_build_codes.md#estimated-day).
- **`run`** has `luck`, `lives`, `trophies` and `revived`. They do not act in fights. If left out in
  `encode`, they are those of a new run.
- **`warnings`** name what is missing, unknown or unclear by `code`. `slot` counts from 0. `field` is the
  path inside the code, where slots count from 1. The codes are in
  [Build codes](13_build_codes.md#errors-and-warnings).
- **`encode`** needs the `date` and a `day` for each entry of `encounters`. A perk is the choice of day 1, so
  a tower with two perks has no code.
- **Not in a code:** `hp`, `start_shield`, slot `value`, item `id`, `stacks`, `position` and the other
  fields that only a fight record has. `decode` sets `start_shield` for Heavy Armor. Without `price`, the
  code has none.

| Error | Meaning |
| --- | --- |
| `not_a_build_code`, `damaged_build_code`, `build_code_too_large` | The text cannot be read |
| `unknown_build_item`, `missing_build_field`, `unsupported_build_value` | The content cannot be used |
| `out_of_range` | A value is outside the limits of a tower |
| `no_build_name`, `missing_blessing`, `unclear_day` | The tower has no code |

## Static rules

`static_rules` returns everything that needs no input as one value. A build step can write it to a file
with `oaken-rs rules <out.json>`, so a page shows it without loading WASM. The same version always writes the
same bytes.

| Field | Content |
| --- | --- |
| `schema`, `game_version` | Layout of the value and game version |
| `shop_odds` | Percent per rarity for levels 1 to 7. The last row counts for higher levels too |
| `luck` | Days that give Luck, and the limit |
| `slots` | `support`, `recorded_fights` and the bonus with every day that changes it |
| `items` | `support`, `needs` and `recorded_fights` per star |
| `quirks` | ID for `disabled_quirks`, current and intended behavior, last confirmed version |
| `modules` | The rules of every module with their evidence |

```rust
use oakentower_api::{Catalog, static_rules::static_rules};

let rules = serde_json::to_value(static_rules(&Catalog::load_default()?)?)?;
assert_eq!(rules["shop_odds"][0]["common"], 75);
assert_eq!(rules["modules"][0]["module"], "shop");
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Evidence

`rules` lists the rules of a module, each `confirmed` by a recording or only `assumed`. The shop list
is `RULES` of [`oakentower-shop`](../../crates/shop). A Lucky Shop has its own `confirmed` flag, which a
recording or a static check can set. All loot rules are still assumed. All public recorded fights ran at
2x speed, so fights at 1x are assumed.

Chances come from the rules, not from sampling. They treat a shuffled list as evenly mixed. The eight
swaps per entry of the game miss that by less than one in a million. The tests compare every chance with
sampled shops and openings. The item preference of the shop is also compared with the exact random words
at which the simulator switches from one item to the next.

## Changes

- **New module:** add it next to the others with its own requests, `RuleInfo` list and golden file. If it
  has a state, implement `ModuleState`. Existing modules stay as they are.
- **New rules:** add the list of a new module to `modules` in `static_rules`.
- **Recorded fights:** after a change in `data/fixtures`, run
  `UPDATE_GOLDEN=1 cargo test -p oakentower-api --test fight` to count them again.
- **Golden files:** [`tests/golden`](../../crates/api/tests/golden) holds one exchange per module. If it
  changes, decide first whether saved states or consumers break. Then run
  `UPDATE_GOLDEN=1 cargo test -p oakentower-api --test golden`.
