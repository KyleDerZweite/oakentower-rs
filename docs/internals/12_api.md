# API for websites and bots

[`oakentower-api`](../../crates/api) is the stable face of the simulators. It has no filesystem
access, no system randomness and no JavaScript bindings, and it builds for `wasm32-unknown-unknown`.

Every module stands alone. It takes all it needs as input and returns a result. None of them knows a
run. [`oakentower-run`](11_run_loop.md) is one more consumer of the same simulator crates.

| Module | Entry points |
| --- | --- |
| [`shop`](#shop) | `Shop::start`, `Shop::apply`, `Shop::prices`, `Shop::chances`, `Shop::rules` |
| [`loot`](#loot) | `Loot::open`, `Loot::open_next`, `Loot::chances`, `Loot::batch`, `Loot::rules` |
| [`health`](#health) | `health::table`, `health::rules` |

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
| `module` | `shop` or `loot` |
| `schema` | Layout of `state`, counted per module |
| `game_version` | Version the state belongs to |
| `random` | 16 WELL512 `words` and a `cursor` from 0 to 15 |
| `state` | The state of the module |

A wrong header gives `wrong_module`, `unsupported_schema` or `unsupported_game_version`. The header is
checked first, so an old state never fails with a confusing field error.

Raise `SCHEMA` of a module whenever its state changes its layout or meaning. The types of `state` are
separate from those of the simulator crates, so a change inside a simulator needs no new schema.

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
- A result only holds counts, never averages. Add the numbers of all blocks, then divide once.
- There are no callbacks. For progress or a stop button, use small blocks.
- Sample 77 of a batch is the opening with `"index": 77` and the same seed.

`Loot::batch` works this way. The shop has no batch in this crate yet.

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
- **`empty_pool`**: one Lucky Shop sells owned items. Without any, the reroll fails, and the same state
  fails again. Add an owned item to go on.

`chances` returns, without a draw:

- `offers`: every product of an ordinary offer, with its chance per offer and per shop. Frozen offers are
  not included.
- `repeated_item`: the item of Mass Production on day 3.
- `lucky_shops`: each Lucky Shop the next reroll can open. Their products are not part of `offers`.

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

## Evidence

`rules` lists the rules of a module, each `confirmed` by a recording or only `assumed`. The shop list
is `RULES` of [`oakentower-shop`](../../crates/shop). A Lucky Shop has its own `confirmed` flag. All loot
rules are still assumed.

Chances come from the rules, not from sampling. They treat a shuffled list as evenly mixed. The eight
swaps per entry of the game miss that by less than one in a million. The tests compare every chance with
sampled shops and openings. The item preference of the shop is also compared with the exact random words
at which the simulator switches from one item to the next.

## Changes

- **New module:** add it next to the others with its own requests, `RuleInfo` list and golden file. If it
  has a state, implement `ModuleState`. Existing modules stay as they are.
- **Golden files:** [`tests/golden`](../../crates/api/tests/golden) holds one exchange per module. If it
  changes, decide first whether saved states or consumers break. Then run
  `UPDATE_GOLDEN=1 cargo test -p oakentower-api --test golden`.
