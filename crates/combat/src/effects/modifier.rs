//! Pack predicates and board-slot geometry helpers.

use oakentower_model::{Rotation, adjacent_slot, slot_grid_position};
use oakentower_otfr::Side;

use crate::state::{CombatItem, CombatState};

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

/// Returns `true` for items of the Fairy type or pack.
pub(super) fn is_fairy(it: &CombatItem) -> bool {
    it.has_tag("Fairy") || it.in_pack("Fairy")
}

/// Returns `true` if no two friendly items share a Type.
pub(super) fn has_only_unique_types(state: &CombatState, owner: Side) -> bool {
    let mut seen: Vec<&str> = Vec::new();
    for tag in state
        .tower(owner)
        .items
        .iter()
        .filter(|it| it.active)
        .flat_map(|it| &it.tags)
    {
        if seen.contains(&tag.as_str()) {
            return false;
        }
        seen.push(tag);
    }
    true
}

/// Direction an item faces unless it was rotated.
pub fn default_rotation(slug: &str) -> Rotation {
    match slug {
        "arcane_orb" | "diamond_axe" | "mace_study" | "natures_call" | "sword_techniques"
        | "time_pendant" => Rotation::Down,
        "amber" | "goobert" | "holy_sigil" | "modern_archery" => Rotation::Left,
        "draconic_spear" | "fire_orb" | "how_to_grow" | "recharge_rod" | "the_pyramid"
        | "wrench" => Rotation::Right,
        _ => Rotation::Up,
    }
}

/// Returns `true` when the simulated ability of `slug` targets the slot it faces.
pub fn is_directional(slug: &str, star: u8) -> bool {
    match slug {
        "amber" | "arcane_orb" | "diamond_axe" | "draconic_spear" | "dream_catcher"
        | "elvish_orb" | "fairy_orb" | "fire_orb" | "goobert" | "holy_sigil" | "lily_pad_charm"
        | "lost_fragment" | "natures_call" | "recharge_rod" | "the_pyramid" | "time_pendant"
        | "wrench" => true,
        "how_to_grow" | "mace_study" | "sword_techniques" => star < 3,
        "modern_archery" => star < 2,
        _ => false,
    }
}

/// Maps a canonical 0-based slot index (`0..=5`) to `(row, col)` on the 3x2 grid.
pub fn slot_grid_pos(_side: Side, slot_index: u16) -> Option<(i32, i32)> {
    slot_grid_position(slot_index).map(|(row, col)| (i32::from(row), i32::from(col)))
}

/// Finds the active friendly item in the slot that `source_idx` faces.
pub(super) fn find_facing_item(
    state: &CombatState,
    owner: Side,
    source_idx: usize,
) -> Option<usize> {
    let items = &state.tower(owner).items;
    let source = &items[source_idx];
    let target_slot = adjacent_slot(source.slot_index, source.rotation)?;
    items
        .iter()
        .position(|it| it.active && it.slot_index == target_slot)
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
