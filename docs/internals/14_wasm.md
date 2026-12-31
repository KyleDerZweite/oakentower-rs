# JavaScript bindings

[`oakentower-wasm`](../../crates/wasm) makes the [API](12_api.md) callable from JavaScript. For the API, it only
passes JSON text on, so requests, results and errors are the same. It also reads
[fight](02_otfr.md) and [run records](07_otrr.md).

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
| `decodeOtrr(bytes)`, `decodeOtfr(bytes)` | A run or fight record as JSON. Values that were not observed are `null` |
| `validateOtrr(bytes)`, `validateOtfr(bytes)` | `{"valid", "issues"}` as JSON. Each issue has a `field` and a `message` |

- **Errors** are thrown as a string, not as an `Error`. For `Simulator`, it is the JSON of an API error with
  `code` and `message`. An unknown entry point gives `invalid_input`.
- **Record errors** are plain text, not JSON. All four functions throw if the file cannot be decoded, for
  example because of the [legacy header](07_otrr.md#layout).
- **Rules of a module**, such as `shop.rules`, are not entries of `call`. `staticRules()` has them in `modules`.
- **Blocking:** a call runs until it is done. Use a worker and small [blocks](12_api.md#batches) for
  searches and batches. Every worker needs its own `Simulator`.
- **Saved states** are plain JSON and can move between workers.

## Changes

Add a new entry point of the API to `Simulator::call` and to the list in
[`tests/entries.rs`](../../crates/wasm/tests/entries.rs). The tests also run every golden exchange of the API
through the bindings. CI builds the crate for `wasm32-unknown-unknown` with the other libraries.
