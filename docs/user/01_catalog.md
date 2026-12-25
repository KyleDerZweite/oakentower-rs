# Load item stats

The game catalog lives directly in this repository under [`data/`](../../data/),
matching [`GAME_VERSION`](../../GAME_VERSION). Pass the repository root (or any
directory containing `GAME_VERSION` and `data/`) to `Catalog::load`, or set
`OAKEN_DATA_DIR` to override the default location.

From a Rust program that depends on the [API crate](../../crates/oakentower),
pass the checkout root as the first argument.

```rust
use oakentower_rs::catalog::Catalog;
use std::path::Path;

fn main() -> Result<(), String> {
    let root = std::env::args_os().nth(1).ok_or("missing catalog root")?;
    let catalog = Catalog::load(Path::new(&root))?;
    let damage = catalog.item_stat("bone_club", 0, "damage")
        .ok_or("missing base damage")?;
    println!("Bone Club base damage: {damage}");
    Ok(())
}
```

The lookup uses the item ID, star level and stat name. A missing value returns
`None`. A stat explicitly set to zero returns `Some(0.0)`.
