//! Placement optimizer: finds the item layout with the best simulated damage, or the one that wins
//! most often against a rival.
//!
//! Pure computation without file access, threads or clocks, so it also runs in WASM.
//!
//! ```
//! use oakentower_catalog::TypedItemCatalog;
//! use oakentower_model::SlotKind;
//! use oakentower_search::{Board, PlacedItem, SearchConfig, optimize};
//!
//! let catalog = TypedItemCatalog::from_records([r#"{
//!     "id": "bone_club", "damage_type": "Melee", "tags": ["Mace"], "packs": ["Neutral"],
//!     "star_stats": {
//!         "0": {"cooldown": 3.0, "damage": 20}, "1": {"cooldown": 3.0, "damage": 40},
//!         "2": {"cooldown": 3.0, "damage": 80}, "3": {"cooldown": 3.0, "damage": 160}
//!     }
//! }"#]).unwrap();
//! let mut slots: [SlotKind; 6] = Default::default();
//! slots[3] = SlotKind::Multicast;
//! let board = Board {
//!     day: 5,
//!     slots,
//!     items: vec![PlacedItem::from_catalog(1, "bone_club", 0, 0, &catalog).unwrap()],
//!     ..Board::default()
//! };
//! let report = optimize(&board, &catalog, &SearchConfig::default()).unwrap();
//! assert_eq!(report.best.items[0].slot, 3);
//! ```

mod build;
mod candidate;
mod evaluation;
mod optimizer;

pub use build::{Board, PlacedItem, SearchError, Warning};
pub use evaluation::{RivalScore, Score};
pub use optimizer::{
    Candidate, Evaluation, Layouts, Placement, Report, Search, SearchConfig, evaluate, optimize,
};
