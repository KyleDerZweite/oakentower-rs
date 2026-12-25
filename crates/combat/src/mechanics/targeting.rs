//! Targeting and item iteration ordering helpers.

pub use crate::mechanics::projectile::{
    ENEMY_TOWER_POS, PLAYER_TOWER_POS, Point, ProjectileTeam, slot_position,
};
use oakentower_rng::{Random, draws};

/// Bounds for projectile destination Y coordinates.
pub const PROJECTILE_TARGET_Y_MIN: i64 = 180;
pub const PROJECTILE_TARGET_Y_MAX: i64 = 575;

/// Draws a projectile destination Y coordinate.
pub fn draw_projectile_y_target(rng: &mut impl Random) -> i64 {
    draws::int_range(rng, PROJECTILE_TARGET_Y_MIN, PROJECTILE_TARGET_Y_MAX)
}

/// Number of enemy items targeted per Icicle trigger at `star`.
pub const fn icicle_target_count(star: u8) -> usize {
    match star {
        0 => 1,
        1 => 2,
        2 => 3,
        _ => 6,
    }
}

/// Picks an Icicle target, preferring unfrozen items over frozen ones.
pub fn pick_icicle_target<T: Copy>(
    rng: &mut impl Random,
    unfrozen: &[T],
    frozen: &[T],
) -> Option<(T, bool)> {
    if !unfrozen.is_empty() {
        let idx = draws::int_up_to(rng, (unfrozen.len() - 1) as i64) as usize;
        Some((unfrozen[idx], false))
    } else if !frozen.is_empty() {
        let idx = draws::int_up_to(rng, (frozen.len() - 1) as i64) as usize;
        Some((frozen[idx], true))
    } else {
        None
    }
}

/// Sort key for item iteration order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ItemOrderKey {
    /// Position in the fixed order of a tick. See [`crate::timeline::turns`].
    pub turn_rank: u32,
    /// Catalog priority. Only separates items with the same rank.
    pub activation_priority: u32,
    /// Copies of an item count from the oldest one, other items in list order.
    pub creation_order: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_rng::Well512;

    #[test]
    fn icicle_prefers_unfrozen_then_falls_back_to_frozen_refresh() {
        let mut rng = Well512::seeded(42);
        assert_eq!(icicle_target_count(0), 1);
        assert_eq!(icicle_target_count(1), 2);
        assert_eq!(icicle_target_count(2), 3);
        assert_eq!(icicle_target_count(3), 6);

        let (picked, was_frozen) = pick_icicle_target(&mut rng, &[10, 20], &[30, 40]).unwrap();
        assert!(!was_frozen);
        assert!(picked == 10 || picked == 20);

        let (picked_f, was_frozen_f) =
            pick_icicle_target(&mut rng, &[] as &[u32], &[30, 40]).unwrap();
        assert!(was_frozen_f);
        assert!(picked_f == 30 || picked_f == 40);

        assert_eq!(
            pick_icicle_target(&mut rng, &[] as &[u32], &[] as &[u32]),
            None
        );
    }

    #[test]
    fn item_order_key_sorts_by_priority_then_creation() {
        let mut keys = [
            ItemOrderKey {
                turn_rank: 7,
                activation_priority: 100,
                creation_order: 1,
            },
            ItemOrderKey {
                turn_rank: 7,
                activation_priority: 50,
                creation_order: 5,
            },
            ItemOrderKey {
                turn_rank: 7,
                activation_priority: 50,
                creation_order: 2,
            },
        ];
        keys.sort();
        assert_eq!(
            keys,
            [
                ItemOrderKey {
                    turn_rank: 7,
                    activation_priority: 50,
                    creation_order: 2
                },
                ItemOrderKey {
                    turn_rank: 7,
                    activation_priority: 50,
                    creation_order: 5
                },
                ItemOrderKey {
                    turn_rank: 7,
                    activation_priority: 100,
                    creation_order: 1
                },
            ]
        );
    }
}
