pub mod board;
pub mod identifiers;
pub mod inventory;
pub mod item;
pub mod slot;
pub mod stats;
pub mod tower;

pub use board::BoardSlot;
pub use identifiers::{ActivationPriority, InstanceId, ItemSlug, ProjectileId, Team};
pub use inventory::EquippedItem;
pub use item::{DamageType, ItemDef, ProjectileDescriptor, SpriteBBox};
pub use slot::{SlotKind, slot_position, tower_position};
pub use stats::{ItemStats, StatusKind, StatusStacks, TempStats};
pub use tower::TowerVitals;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_coordinates_match_arena_layout() {
        assert_eq!(slot_position(Team::Player, 0), Some((165.0, 237.0)));
        assert_eq!(slot_position(Team::Player, 1), Some((305.0, 237.0)));
        assert_eq!(slot_position(Team::Player, 2), Some((165.0, 377.0)));
        assert_eq!(slot_position(Team::Player, 3), Some((305.0, 377.0)));
        assert_eq!(slot_position(Team::Player, 4), Some((165.0, 517.0)));
        assert_eq!(slot_position(Team::Player, 5), Some((305.0, 517.0)));
        assert_eq!(slot_position(Team::Player, 6), None);

        assert_eq!(slot_position(Team::Enemy, 0), Some((1060.0, 237.0)));
        assert_eq!(slot_position(Team::Enemy, 1), Some((1200.0, 237.0)));
        assert_eq!(slot_position(Team::Enemy, 2), Some((1060.0, 377.0)));
        assert_eq!(slot_position(Team::Enemy, 3), Some((1200.0, 377.0)));
        assert_eq!(slot_position(Team::Enemy, 4), Some((1060.0, 517.0)));
        assert_eq!(slot_position(Team::Enemy, 5), Some((1200.0, 517.0)));
        assert_eq!(slot_position(Team::Enemy, 6), None);

        assert_eq!(tower_position(Team::Player), (232.0, 425.0));
        assert_eq!(tower_position(Team::Enemy), (1134.0, 426.0));
    }

    #[test]
    fn slot_kind_parsing_and_day_scaling() {
        assert_eq!(SlotKind::parse("night"), SlotKind::Night);
        assert_eq!(SlotKind::parse("damage"), SlotKind::Damage);
        assert_eq!(SlotKind::parse("burn"), SlotKind::Burn);
        assert_eq!(SlotKind::parse("normal"), SlotKind::Normal);
        assert_eq!(
            SlotKind::parse("custom_slot"),
            SlotKind::Unknown("custom_slot".into())
        );

        // Burn & Poison: 1 + 2 * floor(day / 4)
        assert_eq!(SlotKind::Burn.stat_value(1), Some(1.0));
        assert_eq!(SlotKind::Burn.stat_value(3), Some(1.0));
        assert_eq!(SlotKind::Burn.stat_value(4), Some(3.0));
        assert_eq!(SlotKind::Poison.stat_value(8), Some(5.0));

        // Damage: 8 + 3 * floor(day / 3)
        assert_eq!(SlotKind::Damage.stat_value(2), Some(8.0));
        assert_eq!(SlotKind::Damage.stat_value(3), Some(11.0));
        assert_eq!(SlotKind::Damage.stat_value(6), Some(14.0));

        // Heal & Shield: 10 + 5 * floor(day / 3)
        assert_eq!(SlotKind::Heal.stat_value(2), Some(10.0));
        assert_eq!(SlotKind::Shield.stat_value(3), Some(15.0));

        // Static values
        assert_eq!(SlotKind::Bleed.stat_value(1), Some(2.0));
        assert_eq!(SlotKind::Shock.stat_value(10), Some(2.0));
        assert_eq!(SlotKind::Crit.stat_value(1), Some(25.0));
        assert_eq!(SlotKind::Multicast.stat_value(1), Some(1.0));
        assert_eq!(SlotKind::Night.stat_value(1), None);
    }

    #[test]
    fn temp_stats_reset_preserves_base_cooldown_charges_lifesteal() {
        let base = ItemStats {
            cooldown: 3.5,
            damage: 12.0,
            charges: Some(3.0),
            lifesteal: 1.0,
            ..ItemStats::default()
        };
        let mut temp = TempStats::from_base(&base);
        temp.damage = 99.0;
        temp.burn = 4.0;
        temp.cooldown = 1.75;
        temp.reset_from_base(&base);

        assert_eq!(temp.damage, 0.0);
        assert_eq!(temp.burn, 0.0);
        assert_eq!(temp.cooldown, 3.5);
        assert_eq!(temp.charges, Some(3.0));
        assert_eq!(temp.lifesteal, 1.0);
    }

    #[test]
    fn team_u8_roundtrip() {
        assert_eq!(Team::Player.as_u8(), 1);
        assert_eq!(Team::Enemy.as_u8(), 2);
        assert_eq!(Team::from_u8(1), Some(Team::Player));
        assert_eq!(Team::from_u8(2), Some(Team::Enemy));
        assert_eq!(Team::from_u8(0), None);
        assert_eq!(Team::Player.opponent(), Team::Enemy);
        assert_eq!(Team::Enemy.opponent(), Team::Player);
    }
}
