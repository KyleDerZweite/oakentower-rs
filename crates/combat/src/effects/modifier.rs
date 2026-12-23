//! Pack predicates and board-slot geometry helpers.

use oakentower_otfr::Side;

use crate::state::CombatState;

/// Returns `true` for items belonging to the Goblin pack.
pub fn is_goblin_item(slug: &str) -> bool {
    matches!(
        slug,
        "arson_bomb"
            | "bio_bomb"
            | "bomb_wagon"
            | "cannon"
            | "heavy_bomb"
            | "honing_steel"
            | "multitool"
            | "rusty_cleaver"
            | "wrench"
    )
}

/// Returns `true` for items belonging to the Flame pack.
pub fn is_flame_item(slug: &str) -> bool {
    matches!(
        slug,
        "blazing_bull"
            | "doom_guide"
            | "fiery_war_axe"
            | "fire_mace"
            | "fire_orb"
            | "flare"
            | "molten_bow"
            | "molten_core"
            | "staff_of_zeus"
            | "wildfire"
    )
}

/// Returns `true` for items belonging to the Elven pack.
pub fn is_elven_item(slug: &str) -> bool {
    matches!(
        slug,
        "elven_shield"
            | "elvish_orb"
            | "how_to_grow"
            | "jade"
            | "petal_staff"
            | "poison_dagger"
            | "razorleaf"
            | "refined_bow"
            | "refined_spear"
            | "venom_ring"
    )
}

/// Returns `true` for active Bomb items eligible for Bomb Wagon refills.
/// Excludes `cannon` and `bomb_wagon`.
pub fn is_bomb_item(slug: &str) -> bool {
    matches!(slug, "heavy_bomb" | "arson_bomb" | "bio_bomb")
}

/// Returns `true` for items belonging to the Vampire pack.
pub fn is_vampire_item(slug: &str) -> bool {
    matches!(
        slug,
        "blood_pact"
            | "coffin"
            | "crimson_amulet"
            | "dread"
            | "hand_of_blood"
            | "red_rose"
            | "sanguine_blade"
            | "stake"
            | "vlado_s_mirror"
    )
}

/// Maps a canonical 0-based board slot index (`0..=5`) to `(row, col)` on the 2x3 grid.
pub fn slot_grid_pos(_side: Side, slot_index: u16) -> Option<(i32, i32)> {
    if slot_index > 5 {
        return None;
    }
    Some((i32::from(slot_index / 3), i32::from(slot_index % 3)))
}

pub(super) fn find_relative_item(
    state: &CombatState,
    owner: Side,
    source_slot: u16,
    d_row: i32,
    d_col: i32,
) -> Option<usize> {
    let (r, c) = slot_grid_pos(owner, source_slot)?;
    let target_pos = (r + d_row, c + d_col);
    state
        .tower(owner)
        .items
        .iter()
        .position(|it| it.active && slot_grid_pos(owner, it.slot_index) == Some(target_pos))
}

pub(super) fn find_adjacent_items(
    state: &CombatState,
    owner: Side,
    source_slot: u16,
) -> Vec<usize> {
    let Some((r, c)) = slot_grid_pos(owner, source_slot) else {
        return Vec::new();
    };
    state
        .tower(owner)
        .items
        .iter()
        .enumerate()
        .filter(|(_, it)| {
            if !it.active {
                return false;
            }
            if let Some((ir, ic)) = slot_grid_pos(owner, it.slot_index) {
                (ir - r).abs() + (ic - c).abs() == 1
            } else {
                false
            }
        })
        .map(|(i, _)| i)
        .collect()
}
