# Architecture

The [CLI](../../crates/cli) calls the [Rust API](../../src/lib.rs).
[Combat](../../crates/combat) takes a [random stream](../../crates/rng)
from its caller so separate simulations can replay independently.
Changing draw order can change seeded results even if probabilities stay equal.
[Shop rules](../../crates/shop) operate without client state or I/O.

Keep presentation and argument parsing outside the library so it builds for
WebAssembly. Browser bindings are still pending.
