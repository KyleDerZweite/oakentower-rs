# JavaScript bindings

[`oakentower-wasm`](../../crates/wasm) makes the [API](12_api.md) callable from JavaScript. It only passes
JSON text on. All requests, results and errors are those of the API.

## Build

The version of `wasm-bindgen-cli` must be the one of `wasm-bindgen` in `Cargo.lock`.

```sh
cargo build --locked --release -p oakentower-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir <dir> <target>/wasm32-unknown-unknown/release/oakentower_wasm.wasm
cargo run -p oakentower-cli --bin oaken-rs -- bundle <dir>/catalog.json
```

`<target>` is the target directory of Cargo, `target` by default. `--target web` is for browsers and
workers, `--target nodejs` for Node.

## Use

```js
import init, { Simulator, gameVersion } from "./oakentower_wasm.js";

await init();
const bundle = await (await fetch("./catalog.json")).text();
const simulator = new Simulator(bundle);

const request = { code: "..." };
const { tower, estimated_day, warnings } = JSON.parse(simulator.call("build_code.decode", JSON.stringify(request)));
```

| Export | Use |
| --- | --- |
| `new Simulator(bundle)` | Builds all modules from the [catalog bundle](12_api.md#catalog-without-files) once |
| `simulator.call(entry, request)` | Runs an entry point, named `module.function` like in the [API](12_api.md), for example `shop.start` or `health.table` |
| `simulator.staticRules()` | The [static rules](12_api.md#static-rules) with the rules of every module |
| `gameVersion()` | Version the bundle must have |

- **Errors** are thrown as a string, not as an `Error`. It is the JSON of an API error with `code` and
  `message`. An unknown entry point gives `invalid_input`.
- **Blocking:** a call runs until it is done. Use a worker and small [blocks](12_api.md#batches) for
  searches and batches. Every worker needs its own `Simulator`.
- **Saved states** are plain JSON and can move between workers.

## Changes

Add a new entry point of the API to `Simulator::call` and to the list in
[`tests/entries.rs`](../../crates/wasm/tests/entries.rs). The tests also run every golden exchange of the API
through the bindings. CI builds the crate for `wasm32-unknown-unknown` with the other libraries.
