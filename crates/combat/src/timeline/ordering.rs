//! Global item iteration ordering within a tick.

use crate::mechanics::targeting::ItemOrderKey;
use crate::state::{CombatItem, CombatState};
use oakentower_records::Side;

/// Reference to a single item across either tower, ordered by [`ItemOrderKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemRef {
    pub side: Side,
    pub index: usize,
    pub key: ItemOrderKey,
}

/// Sorts a tower's items in ascending [`ItemOrderKey`] order.
pub fn sort_tower_items(items: &mut [CombatItem]) {
    items.sort_by_key(|it| it.order_key);
}

/// Collects all items across both towers in global activation priority order:
/// position in the tick order, then catalog priority, then creation order, oldest copy first.
pub fn global_item_order(state: &CombatState) -> Vec<ItemRef> {
    let mut refs = Vec::with_capacity(state.player.items.len() + state.opponent.items.len());
    for (index, item) in state.player.items.iter().enumerate() {
        refs.push(ItemRef {
            side: Side::Player,
            index,
            key: item.order_key,
        });
    }
    for (index, item) in state.opponent.items.iter().enumerate() {
        refs.push(ItemRef {
            side: Side::Opponent,
            index,
            key: item.order_key,
        });
    }
    refs.sort_by_key(|r| r.key);
    refs
}
