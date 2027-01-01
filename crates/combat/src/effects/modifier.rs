//! Pack predicates and board-slot geometry helpers.

use oakentower_model::{Rotation, adjacent_slot, slot_grid_position};
use oakentower_records::Side;

use crate::state::{CombatItem, CombatState};

/// Thematic Types that abilities can hand out, in the order random picks use. Classes such as
/// `Sword` are never handed out.
pub(super) const THEMES: [&str; 14] = [
    "Arcane", "Crystal", "Dark", "Elven", "Flame", "Frosty", "Holy", "Moon", "Witch", "Storm",
    "Dragon", "Goblin", "Fairy", "Vampire",
];

/// Canonical name of the thematic Type `tag`, or `None` for a class such as `bow`.
pub fn theme(tag: &str) -> Option<&'static str> {
    THEMES
        .into_iter()
        .find(|theme| theme.eq_ignore_ascii_case(tag))
}

/// Pack of an item whose abilities depend on it. Used without a catalog.
pub fn known_pack(slug: &str) -> Option<&'static str> {
    Some(match slug {
        "arson_bomb" | "bio_bomb" | "bomb_wagon" | "cannon" | "heavy_bomb" | "honing_steel"
        | "multitool" | "rusty_cleaver" | "wrench" => "Goblin",
        "blazing_bull" | "doom_guide" | "fiery_war_axe" | "fire_mace" | "fire_orb" | "flare"
        | "molten_bow" | "molten_core" | "staff_of_zeus" | "wildfire" => "Flame",
        "elven_shield" | "elvish_orb" | "how_to_grow" | "jade" | "petal_staff"
        | "poison_dagger" | "razorleaf" | "refined_bow" | "refined_spear" | "venom_ring" => "Elven",
        "blood_pact" | "coffin" | "crimson_amulet" | "dread" | "hand_of_blood" | "red_rose"
        | "sanguine_blade" | "stake" | "vlado_s_mirror" => "Vampire",
        _ => return None,
    })
}

/// Returns `true` for active Bomb items eligible for Bomb Wagon refills.
/// Excludes `cannon` and `bomb_wagon`.
pub fn is_bomb_item(slug: &str) -> bool {
    matches!(slug, "heavy_bomb" | "arson_bomb" | "bio_bomb")
}

/// Returns `true` if no two friendly items share a thematic Type.
///
/// An item's class is not compared, so two Bows of different packs pass.
pub(crate) fn has_only_unique_types(state: &CombatState, owner: Side) -> bool {
    let mut seen_known = 0u16;
    let mut seen_other: Vec<&str> = Vec::new();
    for theme in state
        .tower(owner)
        .items
        .iter()
        .filter(|it| it.active)
        .flat_map(CombatItem::themes)
    {
        if let Some(pos) = THEMES.iter().position(|t| t.eq_ignore_ascii_case(theme)) {
            let bit = 1u16 << pos;
            if seen_known & bit != 0 {
                return false;
            }
            seen_known |= bit;
        } else {
            if seen_other.contains(&theme) {
                return false;
            }
            seen_other.push(theme);
        }
    }
    true
}

/// Direction an item faces unless it was rotated.
pub fn default_rotation(slug: &str) -> Rotation {
    match slug {
        "arcane_orb" | "conjure_spear" | "diamond_axe" | "mace_study" | "natures_call"
        | "sword_techniques" | "time_pendant" => Rotation::Down,
        "amber" | "goobert" | "holy_sigil" | "modern_archery" => Rotation::Left,
        "draconic_spear" | "fire_orb" | "how_to_grow" | "recharge_rod" | "the_pyramid"
        | "wild_magic" | "wrench" => Rotation::Right,
        _ => Rotation::Up,
    }
}

/// Returns `true` when the simulated ability of `slug` targets the slot it faces.
pub fn is_directional(slug: &str, star: u8) -> bool {
    match slug {
        "amber" | "arcane_orb" | "conjure_spear" | "diamond_axe" | "draconic_spear"
        | "dream_catcher" | "elvish_orb" | "fairy_orb" | "fire_orb" | "goobert" | "holy_sigil"
        | "lily_pad_charm" | "lost_fragment" | "mimic_rod" | "natures_call" | "recharge_rod"
        | "the_pyramid" | "time_pendant" | "wild_magic" | "wrench" => true,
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
pub(crate) fn find_facing_item(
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

/// Stack-allocated list of up to 3 orthogonal neighbors on the 3x2 tower grid.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AdjacentItems {
    items: [usize; 3],
    len: usize,
}

impl AdjacentItems {
    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub(crate) fn as_slice(&self) -> &[usize] {
        &self.items[..self.len]
    }
}

impl IntoIterator for AdjacentItems {
    type Item = usize;
    type IntoIter = std::iter::Take<std::array::IntoIter<usize, 3>>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter().take(self.len)
    }
}

pub(crate) fn find_adjacent_items(
    state: &CombatState,
    owner: Side,
    source_slot: u16,
) -> AdjacentItems {
    let mut out = AdjacentItems::default();
    let Some((r, c)) = slot_grid_pos(owner, source_slot) else {
        return out;
    };
    for (i, it) in state.tower(owner).items.iter().enumerate() {
        if !it.active {
            continue;
        }
        if let Some((ir, ic)) = slot_grid_pos(owner, it.slot_index)
            && (ir - r).abs() + (ic - c).abs() == 1
        {
            debug_assert!(out.len < out.items.len());
            out.items[out.len] = i;
            out.len += 1;
        }
    }
    out
}
