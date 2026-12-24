//! Enumerates distinct layouts.

use oakentower_combat::effects::{default_rotation, is_directional};
use oakentower_model::{Rotation, adjacent_slot};

use crate::build::{Board, PlacedItem, SLOTS};

/// Slot and facing of every board item, in board order.
pub(crate) type Layout = Vec<(u8, Option<Rotation>)>;

/// Two items are interchangeable when they differ only in ID and position.
fn interchangeable(a: &PlacedItem, b: &PlacedItem, can_rotate: bool) -> bool {
    a.slug == b.slug
        && a.star == b.star
        && a.stats == b.stats
        && (can_rotate || facing(a) == facing(b))
}

fn facing(item: &PlacedItem) -> Option<Rotation> {
    is_directional(&item.slug, item.star).then(|| {
        item.rotation
            .unwrap_or_else(|| default_rotation(&item.slug))
    })
}

/// Lists every distinct layout. The current layout comes first.
pub(crate) fn layouts(board: &Board, can_rotate: bool) -> Vec<Layout> {
    let current: Layout = board.items.iter().map(|i| (i.slot, i.rotation)).collect();
    let twins: Vec<Option<usize>> = board
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            board.items[..index]
                .iter()
                .rposition(|earlier| interchangeable(earlier, item, can_rotate))
        })
        .collect();

    let mut slot_sets = Vec::new();
    place(&twins, &mut Vec::new(), &mut slot_sets);

    let mut found = vec![current.clone()];
    for slots in slot_sets {
        if can_rotate {
            rotate(board, &slots, &mut Vec::new(), &mut found);
        } else {
            found.push(
                slots
                    .iter()
                    .zip(&board.items)
                    .map(|(&slot, item)| (slot, item.rotation))
                    .collect(),
            );
        }
    }
    let key = canonical(board, &current, can_rotate);
    let mut index = 0;
    found.retain(|layout| {
        index += 1;
        index == 1 || canonical(board, layout, can_rotate) != key
    });
    found
}

/// Assigns slots. Interchangeable items only appear in ascending slot order.
fn place(twins: &[Option<usize>], placed: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
    let index = placed.len();
    if index == twins.len() {
        out.push(placed.clone());
        return;
    }
    let first = twins[index].map_or(0, |twin| placed[twin] + 1);
    for slot in first..SLOTS as u8 {
        if !placed.contains(&slot) {
            placed.push(slot);
            place(twins, placed, out);
            placed.pop();
        }
    }
}

/// Adds every facing with a distinct target for the given slots.
fn rotate(board: &Board, slots: &[u8], layout: &mut Layout, out: &mut Vec<Layout>) {
    let index = layout.len();
    if index == slots.len() {
        out.push(layout.clone());
        return;
    }
    for rotation in facings(&board.items[index], slots[index], slots) {
        layout.push((slots[index], rotation));
        rotate(board, slots, layout, out);
        layout.pop();
    }
}

/// One facing per occupied neighbor, plus one facing that targets nothing if there is any.
fn facings(item: &PlacedItem, slot: u8, occupied: &[u8]) -> Vec<Option<Rotation>> {
    let Some(current) = facing(item) else {
        return vec![item.rotation];
    };
    let mut out = Vec::new();
    let mut idle = None;
    // Prefer the current facing so that ties do not suggest a pointless turn.
    let order = std::iter::once(current).chain(Rotation::ALL.into_iter().filter(|r| *r != current));
    for rotation in order {
        let targets_item = adjacent_slot(u16::from(slot), rotation)
            .is_some_and(|target| occupied.iter().any(|&s| u16::from(s) == target));
        if targets_item {
            out.push(Some(rotation));
        } else if idle.is_none() {
            idle = Some(Some(rotation));
        }
    }
    out.extend(idle);
    out
}

/// Layout key that ignores the identity of interchangeable items and the exact empty target.
fn canonical(
    board: &Board,
    layout: &Layout,
    can_rotate: bool,
) -> [Option<(usize, Option<u16>)>; SLOTS] {
    let mut key = [None; SLOTS];
    for (index, (item, &(slot, rotation))) in board.items.iter().zip(layout).enumerate() {
        let kind = board.items[..index]
            .iter()
            .position(|earlier| interchangeable(earlier, item, can_rotate))
            .unwrap_or(index);
        let target = is_directional(&item.slug, item.star)
            .then(|| {
                let facing = rotation.unwrap_or_else(|| default_rotation(&item.slug));
                adjacent_slot(u16::from(slot), facing)
            })
            .flatten()
            .filter(|target| layout.iter().any(|(s, _)| u16::from(*s) == *target));
        key[usize::from(slot)] = Some((kind, target));
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_model::{ItemStats, SlotKind};
    use std::collections::HashSet;

    fn board(slugs: &[&str]) -> Board {
        Board {
            day: 1,
            slots: std::array::from_fn(|_| SlotKind::Normal),
            items: (0u8..)
                .zip(slugs)
                .map(|(slot, slug)| PlacedItem {
                    id: u64::from(slot),
                    slug: (*slug).to_owned(),
                    star: 0,
                    slot,
                    rotation: None,
                    stats: ItemStats::default(),
                })
                .collect(),
            perks: vec![],
        }
    }

    fn count(slugs: &[&str], can_rotate: bool) -> usize {
        let board = board(slugs);
        let found = layouts(&board, can_rotate);
        let distinct: HashSet<_> = found
            .iter()
            .map(|layout| canonical(&board, layout, can_rotate))
            .collect();
        assert_eq!(distinct.len(), found.len(), "layouts repeat");
        assert!(
            found[0]
                .iter()
                .zip(&board.items)
                .all(|(p, i)| p.0 == i.slot)
        );
        found.len()
    }

    #[test]
    fn fixed_facings_give_one_layout_per_arrangement() {
        assert_eq!(count(&[], false), 1);
        assert_eq!(count(&["a"], false), 6);
        assert_eq!(count(&["a", "b", "c"], false), 120);
        assert_eq!(
            count(&["a", "b", "c", "d", "e", "time_pendant"], false),
            720
        );
    }

    #[test]
    fn interchangeable_items_are_not_permuted() {
        assert_eq!(count(&["a", "a"], false), 15);
        assert_eq!(count(&["a", "a", "a", "b", "b", "c"], false), 60);
        assert_eq!(count(&["a"; 6], false), 1);
    }

    #[test]
    fn rotations_count_once_per_target() {
        // Undirected items never rotate.
        assert_eq!(count(&["a", "b"], true), 30);
        // A lone pendant has no target in any facing.
        assert_eq!(count(&["time_pendant"], true), 6);
        // On a full tower a corner has two neighbors plus "no target", a middle slot three.
        let per_pendant_slot = 4 * 3 + 2 * 4;
        assert_eq!(
            count(&["a", "b", "c", "d", "e", "time_pendant"], true),
            120 * per_pendant_slot
        );
    }
}
