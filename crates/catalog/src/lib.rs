pub mod items;
pub mod loader;
pub mod packs;
pub mod perks;
pub mod slots;
pub mod status_effects;

pub use items::TypedItemCatalog;
pub use loader::{Catalog, resolve_data_dir};
pub use packs::{PackDef, TypedPackCatalog};
pub use perks::{PerkDef, TypedPerkCatalog};
pub use slots::{SlotDef, TypedSlotCatalog};
pub use status_effects::{CLEANSE_ORDER, cleanse_order};

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_model::{ActivationPriority, DamageType, SlotKind, StatusKind};

    #[test]
    fn cleanse_order_matches_v0656_spec() {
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
    fn load_real_sibling_oakentower_data_items_and_slots() {
        let Some(data_dir) = resolve_data_dir() else {
            eprintln!("skipping real data test: ../oakentower-data not found");
            return;
        };

        let catalog = Catalog::load(&data_dir).expect("load sibling oakentower-data");
        let mut items = TypedItemCatalog::from_catalog(&catalog).expect("parse typed items");
        let slots = TypedSlotCatalog::from_catalog(&catalog).expect("parse typed slots");

        assert_eq!(items.len(), 206, "expected 206 items in v0.6.5.6 data");
        assert_eq!(slots.len(), 21, "expected 21 slots in v0.6.5.6 data");

        // Spot-check Amethyst Bow stats.
        let bow = items.item_def("amethyst_bow").expect("amethyst_bow");
        assert_eq!(bow.display_name, "Amethyst Bow");
        assert_eq!(bow.damage_type, Some(DamageType::Ranged));
        assert!(bow.is_ranged());
        assert_eq!(bow.star_stats[0].damage, 8.0);
        assert_eq!(bow.star_stats[0].cooldown, 3.9);
        assert_eq!(bow.star_stats[0].bleed, 1.0);
        assert_eq!(bow.star_stats[0].multicast, 1.0);
        assert_eq!(bow.star_stats[3].damage, 64.0);

        // Spot-check shard item without damage_type.
        let shard = items.item_def("blue_shard").expect("blue_shard");
        assert_eq!(shard.damage_type, None);
        assert_eq!(shard.star_stats[0].cost, 6.0);

        // Verify all 21 slots resolve to known SlotKind variants (no Unknown).
        for (id, slot) in slots.iter() {
            assert!(
                !matches!(slot.kind, SlotKind::Unknown(_)),
                "slot '{id}' parsed as Unknown"
            );
        }
        assert_eq!(slots.stat_value("burn", 4), Some(3.0));
        assert_eq!(slots.stat_value("poison", 8), Some(5.0));
        assert_eq!(slots.stat_value("bleed", 1), Some(2.0));
        assert_eq!(slots.stat_value("crit", 1), Some(25.0));
        assert_eq!(slots.kind("night"), SlotKind::Night);

        // Verify optional metadata JSON overlay.
        let metadata_overlay = r#"{
            "items": {
                "amethyst_bow": {
                    "activation_priority": 50,
                    "has_start_of_combat": false,
                    "projectile": {
                        "kind": "arrow",
                        "base_speed": 22.0,
                        "scale": 1.0,
                        "quadratic_tick_scale": false,
                        "collision_radius": 30.0,
                        "bbox": {
                            "width": 64,
                            "height": 16,
                            "left": 0,
                            "top": 0,
                            "right": 63,
                            "bottom": 15,
                            "origin_x": 32,
                            "origin_y": 8
                        }
                    }
                }
            }
        }"#;
        items
            .load_item_metadata_str(metadata_overlay)
            .expect("apply metadata overlay");
        let bow = items.item_def("amethyst_bow").unwrap();
        assert_eq!(bow.activation_priority, Some(ActivationPriority::new(50)));
        assert_eq!(
            items.activation_priority("amethyst_bow"),
            Some(ActivationPriority::new(50))
        );
        let proj = bow.projectile.as_ref().expect("projectile attached");
        assert_eq!(proj.kind, "arrow");
        assert_eq!(proj.collision_radius, 30.0);
        assert_eq!(proj.bbox.width, 64);
    }

    #[test]
    fn load_from_env_or_sibling_succeeds_when_data_present() {
        if resolve_data_dir().is_none() {
            return;
        }
        let catalog = Catalog::load_from_env_or_sibling().expect("load_from_env_or_sibling");
        assert_eq!(catalog.collection("items").map(|m| m.len()), Some(206));
        assert_eq!(catalog.collection("slots").map(|m| m.len()), Some(21));
    }

    #[test]
    fn load_real_sibling_oakentower_data_packs_and_perks() {
        let Some(data_dir) = resolve_data_dir() else {
            eprintln!("skipping real data test: ../oakentower-data not found");
            return;
        };

        let catalog = Catalog::load(&data_dir).expect("load sibling oakentower-data");
        let packs = TypedPackCatalog::from_catalog(&catalog).expect("parse typed packs");
        let perks = TypedPerkCatalog::from_catalog(&catalog).expect("parse typed perks");

        assert_eq!(packs.len(), 15, "expected 15 packs in v0.6.5.6 data");
        assert_eq!(perks.len(), 32, "expected 32 perks in v0.6.5.6 data");

        let arcane = packs.get("arcane").expect("arcane pack");
        assert_eq!(arcane.display_name, "Arcane");
        assert_eq!(arcane.item_count, 9);
        assert_eq!(arcane.items.len(), 9);
        assert_eq!(packs.pack_for_item("arcane_cleaver"), Some("arcane"));
        assert!(packs.is_item_in_pack("arcane_cleaver", "arcane"));
        assert!(!packs.is_item_in_pack("arcane_cleaver", "neutral"));
        assert_eq!(packs.pack_for_item("blue_shard"), Some("neutral"));
        assert_eq!(packs.pack_for_item("nonexistent_item"), None);

        let perk0 = perks.perk_def("perk0").expect("perk0");
        assert_eq!(perk0.display_name, "RANDOM");
        let perk1 = perks.perk_def("perk1").expect("perk1");
        assert_eq!(perk1.display_name, "TEMPO");
        assert!(perks.perk_def("nonexistent_perk").is_none());
    }
}
