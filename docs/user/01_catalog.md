# Load item stats

The game catalog lives directly in this repository under [`data/`](../../data/),
matching [`GAME_VERSION`](../../GAME_VERSION). Call `Catalog::load_default()` to
resolve `OAKEN_DATA_DIR`, the workspace root, or the current directory, or pass
an explicit path to `Catalog::load`.

From a Rust program that depends on [`oakentower-catalog`](../../crates/catalog),
pass the catalog root as the first argument.

```rust
use oakentower_catalog::Catalog;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::args_os().nth(1).ok_or("missing catalog root")?;
    let catalog = Catalog::load(Path::new(&root))?;
    let damage = catalog
        .item_stat("bone_club", 0, "damage")
        .ok_or("missing base damage")?;
    println!("Bone Club base damage: {damage}");
    Ok(())
}
```

The lookup uses the item ID, star level and stat name. A missing value returns
`None`. A stat explicitly set to zero returns `Some(0.0)`.

Without a filesystem, such as in a browser, use
[one bundled JSON file](../internals/12_api.md#catalog-without-files) instead.
