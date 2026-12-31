//! Loads the static game data of `GAME_VERSION` from `data/` and gives typed views of it.
//!
//! [`Catalog::load`] reads a given directory and [`Catalog::load_default`] finds it.

pub mod chests;
pub mod effects;
pub mod encounters;
pub mod error;
pub mod items;
pub mod loader;
pub mod lucky_shops;
pub mod packs;
pub mod perks;
pub mod presents;
pub mod products;
pub mod shop_pools;
pub mod slots;
pub mod status_effects;
mod value;

pub use chests::{ChestContents, ChestDef, PackEssence, TreasureSale, TypedChestCatalog};
pub use effects::{DiscoveryPool, RunEffect, RunRule, RunStat, SideEvent, StatChange};
pub use encounters::{EncounterDef, EncounterOption, EncounterSchedule, TypedEncounterCatalog};
pub use error::CatalogError;
pub use items::TypedItemCatalog;
pub use loader::{Catalog, game_version, resolve_data_dir};
pub use lucky_shops::{LuckyShopDef, TypedLuckyShops};
pub use packs::{PackDef, TypedPackCatalog};
pub use perks::{PerkDays, PerkDef, PerkLevel, TypedPerkCatalog};
pub use presents::{
    ConditionalReward, PresentContents, PresentDef, PresentReward, TypedPresentCatalog,
};
pub use products::{ProductDef, TypedProductCatalog};
pub use shop_pools::{RunPools, SHOP_RARITIES, TypedShopPools, UnknownPack};
pub use slots::{SlotDef, TypedSlotCatalog};
pub use status_effects::{CLEANSE_ORDER, cleanse_order};

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_model::{ActivationPriority, SlotKind, StatusKind};

    #[test]
    fn cleanse_order_matches_spec() {
        assert_eq!(
            cleanse_order(),
            &[
                StatusKind::Burn,
                StatusKind::Poison,
                StatusKind::Bleed,
                StatusKind::Shock,
            ]
        );
    }

    #[test]
    fn load_catalog_items_and_slots_invariants() {
        let data_dir = resolve_data_dir()
            .expect("failed to resolve catalog directory")
            .expect("catalog data directory not found");

        let catalog = Catalog::load(&data_dir).expect("load local catalog");
        let mut items = TypedItemCatalog::from_catalog(&catalog).expect("parse typed items");
        let slots = TypedSlotCatalog::from_catalog(&catalog).expect("parse typed slots");

        assert!(!items.is_empty(), "items collection must not be empty");
        assert!(!slots.is_empty(), "slots collection must not be empty");

        // Every item has a valid ID, display name, and finite non-negative stats.
        let mut has_ranged = false;
        let mut has_non_weapon = false;
        for (id, def) in items.iter() {
            assert_eq!(def.id, id);
            assert!(
                !def.display_name.is_empty(),
                "item '{id}' missing display_name"
            );
            if def.is_ranged() {
                has_ranged = true;
            }
            if def.damage_type.is_none() {
                has_non_weapon = true;
            }
            for star in 0..4u8 {
                let stats = def.stats_for_star(star).expect("4 star tiers");
                assert!(stats.cooldown.is_finite() && stats.cooldown >= 0.0);
                assert!(stats.damage.is_finite() && stats.damage >= 0.0);
                assert!(stats.cost.is_finite() && stats.cost >= 0.0);
            }
        }
        assert!(has_ranged, "expected at least one ranged item");
        assert!(
            has_non_weapon,
            "expected at least one item without damage_type"
        );
        assert!(items.get("nonexistent_item").is_none());

        // Verify all slots resolve to known SlotKind variants (no Unknown).
        for (id, slot) in slots.iter() {
            assert_eq!(slot.id, id);
            assert!(
                !matches!(slot.kind, SlotKind::Unknown(_)),
                "slot '{id}' parsed as Unknown"
            );
            assert_eq!(slots.get(id), Some(slot));
            let unobtainable = slot.availability.as_deref() == Some("unobtainable");
            assert_eq!(slot.kind.is_obtainable(), !unobtainable, "slot '{id}'");
            assert_eq!(unobtainable, ["frog", "lifesteal"].contains(&id));
        }
        assert_eq!(slots.stat_value("burn", 4), Some(3.0));
        assert_eq!(slots.stat_value("poison", 8), Some(5.0));
        assert_eq!(slots.stat_value("bleed", 1), Some(2.0));
        assert_eq!(slots.stat_value("crit", 1), Some(25.0));
        assert_eq!(slots.kind("night"), SlotKind::Night);

        // Verify optional metadata JSON overlay against an existing item.
        let target_slug = items
            .iter()
            .find(|(_, def)| def.is_ranged())
            .map(|(id, _)| id.to_owned())
            .expect("at least one ranged item");
        let metadata_overlay = format!(
            r#"{{
            "items": {{
                "{target_slug}": {{
                    "activation_priority": 50,
                    "has_start_of_combat": false,
                    "projectile": {{
                        "kind": "arrow",
                        "base_speed": 22.0,
                        "scale": 1.0,
                        "quadratic_tick_scale": false,
                        "collision_radius": 30.0,
                        "bbox": {{
                            "width": 64,
                            "height": 16,
                            "left": 0,
                            "top": 0,
                            "right": 63,
                            "bottom": 15,
                            "origin_x": 32,
                            "origin_y": 8
                        }}
                    }}
                }}
            }}
        }}"#
        );
        items
            .load_item_metadata_str(&metadata_overlay)
            .expect("apply metadata overlay");
        let overlaid = items.get(&target_slug).unwrap();
        assert_eq!(
            overlaid.activation_priority,
            Some(ActivationPriority::new(50))
        );
        assert_eq!(
            items.activation_priority(&target_slug),
            Some(ActivationPriority::new(50))
        );
        let proj = overlaid.projectile.as_ref().expect("projectile attached");
        assert_eq!(proj.kind, "arrow");
        assert_eq!(proj.collision_radius, 30.0);
        assert_eq!(proj.bbox.width, 64);
    }

    #[test]
    fn load_default_succeeds_when_data_present() {
        let catalog = Catalog::load_default().expect("load_default");
        assert!(
            catalog
                .collection("items")
                .is_some_and(|collection| !collection.is_empty())
        );
        assert!(
            catalog
                .collection("slots")
                .is_some_and(|collection| !collection.is_empty())
        );
    }

    #[test]
    fn load_catalog_packs_and_perks_invariants() {
        let catalog = Catalog::load_default().expect("load default catalog");
        let packs = TypedPackCatalog::from_catalog(&catalog).expect("parse typed packs");
        let perks = TypedPerkCatalog::from_catalog(&catalog).expect("parse typed perks");

        assert!(!packs.is_empty(), "packs collection must not be empty");
        assert!(!perks.is_empty(), "perks collection must not be empty");

        for (id, pack) in packs.iter() {
            assert_eq!(pack.id, id);
            assert!(!pack.display_name.is_empty());
            assert_eq!(
                pack.item_count,
                pack.items.len(),
                "pack '{id}' item_count must match items.len()"
            );
            assert_eq!(packs.get(id), Some(pack));
            for item_slug in &pack.items {
                assert!(
                    packs.pack_for_item(item_slug).is_some(),
                    "item '{item_slug}' in pack '{id}' should be indexed"
                );
            }
        }
        assert_eq!(packs.pack_for_item("nonexistent_item"), None);

        for (id, perk) in perks.iter() {
            assert_eq!(perk.id, id);
            assert!(!perk.display_name.is_empty());
            assert_eq!(perks.get(id), Some(perk));
        }
        assert!(perks.get("nonexistent_perk").is_none());
    }
}
