//! Enumerates distinct layouts.

use std::collections::HashSet;

use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::effects::{default_rotation, is_directional, known_pack};
use oakentower_combat::setup::effective_slot_day;
use oakentower_model::{Rotation, SlotKind, adjacent_slot};

use crate::build::{Board, PlacedItem, SLOTS};

/// Slot and facing of every board item, in board order.
pub(crate) type Layout = Vec<(u8, Option<Rotation>)>;

/// Canonical representation of a layout up to interchangeable items, equivalent slots, and exact
/// board reflection symmetries.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct CanonicalKey {
    anchored: [Option<(usize, Option<u16>)>; SLOTS],
    free: [(u8, u8, u8, Option<usize>); SLOTS],
}

/// Precomputed per-board metadata used during layout enumeration and deduplication.
struct SearchContext<'a> {
    board: &'a Board,
    catalog: &'a TypedItemCatalog,
    wild_magic_active: bool,
    has_active_wild_magic: bool,
    prune_dominated: bool,
    slot_groups: [u8; SLOTS],
    kinds: Vec<usize>,
    directional: Vec<bool>,
    adjacent: Vec<bool>,
    position_sensitive: Vec<bool>,
    anchored: Vec<bool>,
    can_v_flip: bool,
    can_h_flip: bool,
    corner_pruned_item: Option<usize>,
}

impl<'a> SearchContext<'a> {
    fn new(
        board: &'a Board,
        catalog: &'a TypedItemCatalog,
        can_rotate: bool,
        wild_magic_active: bool,
        prune_dominated: bool,
    ) -> Self {
        let slot_groups = slot_groups(board);
        let kinds: Vec<usize> = board
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                board.items[..index]
                    .iter()
                    .position(|earlier| {
                        interchangeable(earlier, item, can_rotate, wild_magic_active)
                    })
                    .unwrap_or(index)
            })
            .collect();
        let directional: Vec<bool> = board
            .items
            .iter()
            .map(|item| is_search_directional(&item.slug, item.star, wild_magic_active))
            .collect();
        let adjacent: Vec<bool> = board
            .items
            .iter()
            .map(|item| is_adjacency_item(&item.slug, item.star))
            .collect();
        let has_active_wild_magic =
            wild_magic_active && board.items.iter().any(|item| item.slug == "wild_magic");
        let position_sensitive: Vec<bool> = board
            .items
            .iter()
            .map(|item| has_active_wild_magic || is_position_sensitive(item, catalog))
            .collect();
        let anchored: Vec<bool> = (0..board.items.len())
            .map(|i| position_sensitive[i] || directional[i] || adjacent[i])
            .collect();
        let any_position_sensitive = position_sensitive.iter().any(|&v| v);
        let can_v_flip = !any_position_sensitive
            && slot_groups[0] == slot_groups[4]
            && slot_groups[1] == slot_groups[5]
            && (can_rotate
                || !board.items.iter().any(|item| {
                    facing(item, wild_magic_active)
                        .is_some_and(|r| matches!(r, Rotation::Up | Rotation::Down))
                }));
        let can_h_flip = !any_position_sensitive
            && slot_groups[0] == slot_groups[1]
            && slot_groups[2] == slot_groups[3]
            && slot_groups[4] == slot_groups[5]
            && (can_rotate
                || !board.items.iter().any(|item| {
                    facing(item, wild_magic_active)
                        .is_some_and(|r| matches!(r, Rotation::Left | Rotation::Right))
                }));
        let corner_pruned_item = if prune_dominated {
            corner_pruned_item(
                board,
                catalog,
                &slot_groups,
                &directional,
                &adjacent,
                &position_sensitive,
            )
        } else {
            None
        };
        Self {
            board,
            catalog,
            wild_magic_active,
            has_active_wild_magic,
            prune_dominated,
            slot_groups,
            kinds,
            directional,
            adjacent,
            position_sensitive,
            anchored,
            can_v_flip,
            can_h_flip,
            corner_pruned_item,
        }
    }

    /// Returns true when an adjacency buff item sits in a corner slot that is strictly dominated by
    /// swapping it with its opposite middle slot.
    fn is_corner_dominated(&self, layout: &Layout) -> bool {
        if !self.prune_dominated || self.has_active_wild_magic || self.corner_pruned_item.is_some()
        {
            return false;
        }
        let mut occ = [None; SLOTS];
        let mut targeted_slots = 0u8;
        for (idx, &(slot, rot)) in layout.iter().enumerate() {
            occ[usize::from(slot)] = Some(idx);
            if self.directional[idx] {
                let dir = rot.unwrap_or_else(|| default_rotation(&self.board.items[idx].slug));
                if let Some(target_slot) = adjacent_slot(u16::from(slot), dir) {
                    targeted_slots |= 1u8 << target_slot;
                }
            }
        }
        for (idx, &(slot, _)) in layout.iter().enumerate() {
            let source = &self.board.items[idx];
            if !is_corner_dominated_adjacency_item(&source.slug, source.star)
                || self.directional[idx]
                || self.position_sensitive[idx]
            {
                continue;
            }
            let Some((opp_middle, extra)) = opposite_middle(slot) else {
                continue;
            };
            if self.slot_groups[usize::from(slot)] != self.slot_groups[usize::from(opp_middle)] {
                continue;
            }
            if occ[usize::from(opp_middle)].is_some_and(|b| self.anchored[b]) {
                continue;
            }
            if targeted_slots & ((1u8 << slot) | (1u8 << opp_middle)) != 0 {
                continue;
            }
            let Some(extra_idx) = occ[usize::from(extra)] else {
                continue;
            };
            if !self.adjacent[extra_idx]
                && benefits_from_adjacency(
                    self.board,
                    self.catalog,
                    source,
                    &self.board.items[extra_idx],
                    usize::from(extra),
                )
            {
                return true;
            }
        }
        false
    }

    fn canonical(&self, layout: &Layout) -> CanonicalKey {
        let mut best = self.transformed_key(layout, false, false);
        if self.can_v_flip {
            best = best.min(self.transformed_key(layout, true, false));
        }
        if self.can_h_flip {
            best = best.min(self.transformed_key(layout, false, true));
        }
        if self.can_v_flip && self.can_h_flip {
            best = best.min(self.transformed_key(layout, true, true));
        }
        best
    }

    fn transformed_key(&self, layout: &Layout, v_flip: bool, h_flip: bool) -> CanonicalKey {
        let mut occ = [None; SLOTS];
        let mut t_slots = [0u8; SLOTS];
        let mut t_rots = [None; SLOTS];
        for (idx, &(slot, rot)) in layout.iter().enumerate() {
            let ts = flip_slot(slot, v_flip, h_flip);
            t_slots[idx] = ts;
            t_rots[idx] = rot.map(|r| flip_rotation(r, v_flip, h_flip));
            occ[usize::from(ts)] = Some(idx);
        }

        let mut anchored = [None; SLOTS];
        let mut dir_mask = [0u8; SLOTS];
        let mut adj_mask = [0u8; SLOTS];
        for (idx, item) in self.board.items.iter().enumerate() {
            if !self.anchored[idx] {
                continue;
            }
            let ts = t_slots[idx];
            let target = self.directional[idx]
                .then(|| {
                    let dir = t_rots[idx].unwrap_or_else(|| {
                        flip_rotation(default_rotation(&item.slug), v_flip, h_flip)
                    });
                    adjacent_slot(u16::from(ts), dir)
                })
                .flatten()
                .filter(|&target_slot| {
                    occ[usize::from(target_slot)].is_some_and(|target_idx| {
                        can_affect(
                            self.board,
                            self.catalog,
                            item,
                            &self.board.items[target_idx],
                            target_slot as u8,
                            self.wild_magic_active,
                        )
                    })
                });
            anchored[usize::from(ts)] = Some((self.kinds[idx], target));
            if let Some(target_slot) = target {
                dir_mask[usize::from(target_slot)] |= 1u8 << ts;
            }
            if self.adjacent[idx] {
                for dir in Rotation::ALL {
                    if let Some(neighbor) = adjacent_slot(u16::from(ts), dir) {
                        adj_mask[usize::from(neighbor)] |= 1u8 << ts;
                    }
                }
            }
        }

        let mut free = [(u8::MAX, 0u8, 0u8, None); SLOTS];
        for (s, entry) in free.iter_mut().enumerate() {
            if anchored[s].is_none() {
                let free_kind = occ[s].map(|idx| self.kinds[idx]);
                *entry = (self.slot_groups[s], dir_mask[s], adj_mask[s], free_kind);
            }
        }
        free.sort_unstable();
        CanonicalKey { anchored, free }
    }
}

/// Two items are interchangeable when they differ only in ID and position.
fn interchangeable(
    a: &PlacedItem,
    b: &PlacedItem,
    can_rotate: bool,
    wild_magic_active: bool,
) -> bool {
    a.slug == b.slug
        && a.star == b.star
        && a.stats == b.stats
        && a.base_cooldown == b.base_cooldown
        && a.granted_types == b.granted_types
        && a.further_stats == b.further_stats
        && (can_rotate || facing(a, wild_magic_active) == facing(b, wild_magic_active))
}

/// Directional items that can actually affect combat in this search.
fn is_search_directional(slug: &str, star: u8, wild_magic_active: bool) -> bool {
    if matches!(slug, "conjure_spear" | "mimic_rod") {
        return false;
    }
    if slug == "wild_magic" && !wild_magic_active {
        return false;
    }
    is_directional(slug, star)
}

fn facing(item: &PlacedItem, wild_magic_active: bool) -> Option<Rotation> {
    is_search_directional(&item.slug, item.star, wild_magic_active).then(|| {
        item.rotation
            .unwrap_or_else(|| default_rotation(&item.slug))
    })
}

/// Items whose combat behavior depends on orthogonal adjacency.
fn is_adjacency_item(slug: &str, star: u8) -> bool {
    match slug {
        "spyglass" | "mug_of_bock" | "pan" | "jack_of_clubs" | "queen_of_hearts" => true,
        "warhorn" | "six_of_clubs" | "wardbinder" => star < 3,
        _ => false,
    }
}

/// Items whose combat behavior depends on absolute coordinates or slot index tie-breaking.
fn is_position_sensitive(item: &PlacedItem, catalog: &TypedItemCatalog) -> bool {
    if item.id == 0 || item.slug == "warrior_shield" {
        return true;
    }
    if item
        .further_stats
        .iter()
        .any(|tag| tag.key == "ranged" && tag.value > 0.0)
    {
        return true;
    }
    catalog.get(&item.slug).is_none_or(|def| def.is_ranged())
}

/// Normalizes non-combat slots to `Normal` and resolves default day-scaled slot stats.
fn effective_slot(board: &Board, slot: usize, has_toxic: bool) -> (SlotKind, Option<u64>) {
    let kind = &board.slots[slot];
    match kind {
        SlotKind::Normal
        | SlotKind::Frog
        | SlotKind::Lifesteal
        | SlotKind::Hex
        | SlotKind::Midas
        | SlotKind::Pandora
        | SlotKind::Time
        | SlotKind::Wild
        | SlotKind::Unknown(_) => (SlotKind::Normal, None),
        _ => {
            let day = effective_slot_day(kind, board.day, has_toxic);
            (
                kind.clone(),
                board.slot_stats[slot]
                    .or_else(|| kind.stat_value(day))
                    .map(f64::to_bits),
            )
        }
    }
}

fn slot_groups(board: &Board) -> [u8; SLOTS] {
    let has_toxic = board
        .perks
        .iter()
        .any(|perk| perk.trim().eq_ignore_ascii_case("perk3"));
    let slots: [(SlotKind, Option<u64>); SLOTS] =
        std::array::from_fn(|s| effective_slot(board, s, has_toxic));
    let mut groups = [0u8; SLOTS];
    for s in 0..SLOTS {
        let group = slots[..s]
            .iter()
            .position(|earlier| *earlier == slots[s])
            .unwrap_or(s);
        groups[s] = group as u8;
    }
    groups
}

fn flip_slot(slot: u8, v_flip: bool, h_flip: bool) -> u8 {
    let mut row = slot / 2;
    let mut col = slot % 2;
    if v_flip {
        row = 2 - row;
    }
    if h_flip {
        col = 1 - col;
    }
    row * 2 + col
}

fn flip_rotation(rot: Rotation, v_flip: bool, h_flip: bool) -> Rotation {
    match rot {
        Rotation::Up if v_flip => Rotation::Down,
        Rotation::Down if v_flip => Rotation::Up,
        Rotation::Left if h_flip => Rotation::Right,
        Rotation::Right if h_flip => Rotation::Left,
        other => other,
    }
}

fn item_has_pack_direct(item: &PlacedItem, catalog: &TypedItemCatalog, pack: &str) -> bool {
    item.granted_types
        .iter()
        .any(|t| t.eq_ignore_ascii_case(pack))
        || catalog
            .get(&item.slug)
            .is_some_and(|def| def.packs.iter().any(|p| p.eq_ignore_ascii_case(pack)))
        || known_pack(&item.slug).is_some_and(|p| p.eq_ignore_ascii_case(pack))
}

fn item_has_tag(item: &PlacedItem, catalog: &TypedItemCatalog, tag: &str) -> bool {
    item.granted_types
        .iter()
        .any(|t| t.eq_ignore_ascii_case(tag))
        || catalog.get(&item.slug).is_some_and(|def| def.has_tag(tag))
}

fn item_has_pack(
    board: &Board,
    catalog: &TypedItemCatalog,
    target: &PlacedItem,
    pack: &str,
) -> bool {
    if item_has_pack_direct(target, catalog, pack) {
        return true;
    }
    // Rainbow Rod gains random thematic packs at start of combat and on trigger.
    if target.slug == "rainbow_rod" {
        return true;
    }
    if target.slug == "turnbound_ring"
        && board
            .items
            .iter()
            .any(|item| item.slug == "rainbow_rod" || item_has_pack_direct(item, catalog, pack))
    {
        return true;
    }
    if !pack.eq_ignore_ascii_case("Fairy") && board.items.iter().any(|i| i.slug == "fairy_orb") {
        let target_is_fairy = item_has_pack_direct(target, catalog, "Fairy")
            || (target.slug == "turnbound_ring"
                && board
                    .items
                    .iter()
                    .any(|item| item_has_pack_direct(item, catalog, "Fairy")));
        if target_is_fairy {
            return true;
        }
    }
    false
}

fn effective_cooldown(item: &PlacedItem, catalog: &TypedItemCatalog) -> f64 {
    if item.stats.cooldown > 0.0 {
        return item.stats.cooldown;
    }
    if let Some(base) = item.base_cooldown
        && base > 0.0
    {
        return base;
    }
    catalog
        .get(&item.slug)
        .and_then(|def| def.stats_for_star(item.star))
        .map_or(0.0, |stats| stats.cooldown)
}

fn effective_base_cooldown(item: &PlacedItem, catalog: &TypedItemCatalog) -> f64 {
    if let Some(base) = item.base_cooldown
        && base > 0.0
    {
        return base;
    }
    effective_cooldown(item, catalog)
}

fn can_trigger_other_item(slug: &str, star: u8) -> bool {
    matches!(
        (slug, star),
        (
            "amber"
                | "holy_sigil"
                | "lily_pad_charm"
                | "launcher"
                | "mug_of_bock"
                | "six_of_clubs"
                | "wardbinder"
                | "dragons_call"
                | "frozen_orb"
                | "vlado_s_mirror",
            _
        ) | ("fire_orb", 2..)
            | (
                "arcane_orb"
                    | "coffin"
                    | "time_pendant"
                    | "elvish_orb"
                    | "bomb_wagon"
                    | "multitool",
                3..
            )
    )
}

fn can_accelerate_self_harming_target(slug: &str, star: u8) -> bool {
    matches!(
        (slug, star),
        (
            "amber"
                | "holy_sigil"
                | "lily_pad_charm"
                | "time_pendant"
                | "dream_catcher"
                | "lost_fragment"
                | "natures_call",
            _
        ) | ("fire_orb", 2..)
            | ("arcane_orb" | "elvish_orb", 3..)
    )
}

fn is_self_harming(slug: &str) -> bool {
    matches!(slug, "mug_of_bock" | "blood_pact")
}

/// Whether `source` facing `target` at `target_slot` can have any combat effect.
fn can_affect(
    board: &Board,
    catalog: &TypedItemCatalog,
    source: &PlacedItem,
    target: &PlacedItem,
    target_slot: u8,
    wild_magic_active: bool,
) -> bool {
    if wild_magic_active && board.items.iter().any(|item| item.slug == "wild_magic") {
        return true;
    }
    match source.slug.as_str() {
        "amber" => item_has_pack(board, catalog, target, "Crystal"),
        "holy_sigil" => item_has_pack(board, catalog, target, "Holy"),
        "lily_pad_charm" => {
            item_has_pack(board, catalog, target, "Fairy") && target.slug != "lily_pad_charm"
        }
        "fire_orb" => item_has_pack(board, catalog, target, "Flame"),
        "wrench" => item_has_pack(board, catalog, target, "Goblin"),
        "how_to_grow" => item_has_pack(board, catalog, target, "Elven"),
        "elvish_orb" => {
            item_has_pack(board, catalog, target, "Elven")
                && (source.star >= 3 || target.slug != "elvish_orb" || target.star >= 3)
        }
        "fairy_orb" => item_has_pack(board, catalog, target, "Fairy"),
        "arcane_orb" => item_has_pack(board, catalog, target, "Arcane"),
        "mace_study" => item_has_tag(target, catalog, "Mace"),
        "sword_techniques" => item_has_tag(target, catalog, "Sword"),
        "modern_archery" => item_has_tag(target, catalog, "Bow"),
        "draconic_spear" => target.slug != "draconic_spear",
        "recharge_rod" => {
            target.stats.charges.is_some()
                || catalog
                    .get(&target.slug)
                    .and_then(|def| def.stats_for_star(target.star))
                    .and_then(|s| s.charges)
                    .is_some()
                || board.slots[usize::from(target_slot)] == SlotKind::Vitality
        }
        "time_pendant" => source.star >= 3 || effective_cooldown(target, catalog) > 0.0,
        "dream_catcher" => {
            let base = effective_base_cooldown(target, catalog);
            if source.star >= 3 {
                base > 1.0
            } else {
                base > 0.0
            }
        }
        "diamond_axe" | "goobert" => {
            effective_cooldown(target, catalog) > 0.0
                || catalog.get(&target.slug).is_some_and(|def| {
                    def.abilities
                        .get(usize::from(target.star))
                        .is_some_and(Option::is_some)
                })
                || board.items.iter().any(|other| {
                    other.id != target.id && can_trigger_other_item(&other.slug, other.star)
                })
        }
        _ => true,
    }
}

fn is_corner_dominated_adjacency_item(slug: &str, star: u8) -> bool {
    match slug {
        "spyglass" | "pan" => true,
        "warhorn" | "wardbinder" | "six_of_clubs" => star < 3,
        _ => false,
    }
}

/// Returns `(opposite_middle, extra_neighbor)` for corner slots on the 3x2 grid.
fn opposite_middle(slot: u8) -> Option<(u8, u8)> {
    match slot {
        0 => Some((3, 5)),
        1 => Some((2, 4)),
        4 => Some((3, 1)),
        5 => Some((2, 0)),
        _ => None,
    }
}

fn benefits_from_adjacency(
    board: &Board,
    catalog: &TypedItemCatalog,
    source: &PlacedItem,
    other: &PlacedItem,
    other_slot: usize,
) -> bool {
    match source.slug.as_str() {
        "spyglass" => {
            if source.star >= 3 {
                return true;
            }
            if other.stats.damage > 0.0
                || other.stats.heal > 0.0
                || other.stats.shield > 0.0
                || matches!(other.slug.as_str(), "dragonbone" | "warhorn")
            {
                return true;
            }
            catalog
                .get(&other.slug)
                .and_then(|def| def.stats_for_star(other.star))
                .is_some_and(|s| s.damage > 0.0 || s.heal > 0.0 || s.shield > 0.0)
        }
        "warhorn" => {
            other.stats.crit > 0.0
                || board.slots[other_slot] == SlotKind::Crit
                || catalog
                    .get(&other.slug)
                    .and_then(|def| def.stats_for_star(other.star))
                    .is_some_and(|s| s.crit > 0.0)
        }
        "pan" => catalog
            .get(&other.slug)
            .is_some_and(|def| def.rarity.eq_ignore_ascii_case("Common")),
        "wardbinder" => item_has_tag(other, catalog, "Shield"),
        "six_of_clubs" => other.slug != "six_of_clubs" && item_has_tag(other, catalog, "Card"),
        _ => false,
    }
}

/// Returns the single adjacency buff item whose corner placements are strictly dominated by middle
/// slots, when all safety conditions hold.
fn corner_pruned_item(
    board: &Board,
    catalog: &TypedItemCatalog,
    slot_groups: &[u8; SLOTS],
    directional: &[bool],
    adjacent: &[bool],
    position_sensitive: &[bool],
) -> Option<usize> {
    if !slot_groups.iter().all(|&g| g == slot_groups[0]) {
        return None;
    }
    let mut special = None;
    for i in 0..board.items.len() {
        if directional[i] || adjacent[i] || position_sensitive[i] {
            if special.is_some() {
                return None;
            }
            special = Some(i);
        }
    }
    let idx = special?;
    let source = &board.items[idx];
    if !is_corner_dominated_adjacency_item(&source.slug, source.star)
        || directional[idx]
        || position_sensitive[idx]
    {
        return None;
    }
    let eligible = board
        .items
        .iter()
        .enumerate()
        .filter(|&(i, other)| i != idx && benefits_from_adjacency(board, catalog, source, other, 0))
        .count();
    (eligible >= 3).then_some(idx)
}

/// Lists every distinct layout. The current layout comes first.
pub(crate) fn layouts(
    board: &Board,
    catalog: &TypedItemCatalog,
    can_rotate: bool,
    wild_magic_active: bool,
    prune_dominated: bool,
) -> Vec<Layout> {
    let ctx = SearchContext::new(
        board,
        catalog,
        can_rotate,
        wild_magic_active,
        prune_dominated,
    );
    let current: Layout = board.items.iter().map(|i| (i.slot, i.rotation)).collect();
    let twins: Vec<Option<usize>> = board
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            board.items[..index]
                .iter()
                .rposition(|earlier| interchangeable(earlier, item, can_rotate, wild_magic_active))
        })
        .collect();

    let mut slot_sets = Vec::new();
    place(
        &twins,
        ctx.corner_pruned_item,
        &mut Vec::new(),
        &mut slot_sets,
    );

    let mut seen = HashSet::new();
    seen.insert(ctx.canonical(&current));
    let mut found = vec![current];
    for slots in slot_sets {
        if can_rotate {
            rotate(&ctx, &slots, &mut Vec::new(), &mut seen, &mut found);
        } else {
            let layout: Layout = slots
                .iter()
                .zip(&board.items)
                .map(|(&slot, item)| (slot, item.rotation))
                .collect();
            if !ctx.is_corner_dominated(&layout) && seen.insert(ctx.canonical(&layout)) {
                found.push(layout);
            }
        }
    }
    found
}

/// Assigns slots. Interchangeable items only appear in ascending slot order.
fn place(
    twins: &[Option<usize>],
    corner_pruned: Option<usize>,
    placed: &mut Vec<u8>,
    out: &mut Vec<Vec<u8>>,
) {
    let index = placed.len();
    if index == twins.len() {
        out.push(placed.clone());
        return;
    }
    let first = twins[index].map_or(0, |twin| placed[twin] + 1);
    for slot in first..SLOTS as u8 {
        if corner_pruned == Some(index) && !matches!(slot, 2 | 3) {
            continue;
        }
        if !placed.contains(&slot) {
            placed.push(slot);
            place(twins, corner_pruned, placed, out);
            placed.pop();
        }
    }
}

/// Adds every facing with a distinct effective target for the given slots.
fn rotate(
    ctx: &SearchContext<'_>,
    slots: &[u8],
    layout: &mut Layout,
    seen: &mut HashSet<CanonicalKey>,
    out: &mut Vec<Layout>,
) {
    let index = layout.len();
    if index == slots.len() {
        if !ctx.is_corner_dominated(layout) && seen.insert(ctx.canonical(layout)) {
            out.push(layout.clone());
        }
        return;
    }
    for rotation in facings(ctx, index, slots[index], slots) {
        layout.push((slots[index], rotation));
        rotate(ctx, slots, layout, seen, out);
        layout.pop();
    }
}

/// One facing per valid target neighbor, plus an idle facing when required or guarded.
fn facings(
    ctx: &SearchContext<'_>,
    item_index: usize,
    slot: u8,
    occupied: &[u8],
) -> Vec<Option<Rotation>> {
    let item = &ctx.board.items[item_index];
    let Some(current) = facing(item, ctx.wild_magic_active) else {
        return vec![item.rotation];
    };
    let mut out = Vec::new();
    let mut idle = None;
    let mut has_self_harming_valid = false;
    // Prefer the current facing so that ties do not suggest a pointless turn.
    let order = std::iter::once(current).chain(Rotation::ALL.into_iter().filter(|r| *r != current));
    for rotation in order {
        let valid_target = adjacent_slot(u16::from(slot), rotation).and_then(|target_slot| {
            let target_idx = occupied.iter().position(|&s| u16::from(s) == target_slot)?;
            let target = &ctx.board.items[target_idx];
            can_affect(
                ctx.board,
                ctx.catalog,
                item,
                target,
                target_slot as u8,
                ctx.wild_magic_active,
            )
            .then_some(target)
        });
        if let Some(target) = valid_target {
            if is_self_harming(&target.slug) {
                has_self_harming_valid = true;
            }
            out.push(Some(rotation));
        } else if idle.is_none() {
            idle = Some(Some(rotation));
        }
    }
    let keep_idle = !ctx.prune_dominated
        || out.is_empty()
        || item.slug == "wild_magic"
        || (item.slug == "draconic_spear" && item.star < 3)
        || (item.slug == "fairy_orb"
            && ctx.board.items.iter().any(|other| {
                matches!(other.slug.as_str(), "trigem" | "mythic_rod") && other.star < 3
            }))
        || (can_accelerate_self_harming_target(&item.slug, item.star) && has_self_harming_valid);
    if keep_idle {
        out.extend(idle);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use oakentower_model::ItemStats;

    fn make_record(slug: &str, damage_type: &str, tag: &str, pack: &str, cooldown: f64) -> String {
        let star = format!(r#"{{"cooldown":{cooldown},"damage":10}}"#);
        format!(
            r#"{{"id":"{slug}","damage_type":"{damage_type}","tags":["{tag}"],"packs":["{pack}"],
            "star_stats":{{"0":{star},"1":{star},"2":{star},"3":{star}}}}}"#
        )
    }

    fn test_catalog() -> TypedItemCatalog {
        let records = [
            make_record("a", "Melee", "Mace", "Neutral", 3.0),
            make_record("b", "Melee", "Sword", "Neutral", 3.0),
            make_record("c", "Melee", "Axe", "Neutral", 3.0),
            make_record("d", "Melee", "Bow", "Neutral", 3.0),
            make_record("e", "Melee", "Mace", "Crystal", 3.0),
            make_record("time_pendant", "Melee", "Amulet", "Neutral", 2.0),
            make_record("mace_study", "Melee", "Artifact", "Neutral", 0.0),
            make_record("sword_techniques", "Melee", "Artifact", "Neutral", 0.0),
            make_record("amber", "Melee", "Artifact", "Crystal", 3.0),
            make_record("rainbow_rod", "Melee", "Artifact", "Neutral", 3.0),
            make_record("natures_call", "Melee", "Artifact", "Elven", 3.0),
            make_record("spyglass", "Melee", "Artifact", "Neutral", 0.0),
            make_record("pan", "Melee", "Weapon", "Neutral", 3.0),
            make_record("ranged_bow", "Ranged", "Bow", "Neutral", 3.0),
            make_record("draconic_spear", "Melee", "Spear", "Dragon", 3.0),
            make_record("conjure_spear", "Melee", "Spear", "Arcane", 3.0),
            make_record("wild_magic", "Melee", "Artifact", "Arcane", 0.0),
            make_record("mug_of_bock", "Melee", "Artifact", "Neutral", 3.0),
        ];
        TypedItemCatalog::from_records(records.iter().map(String::as_str)).unwrap()
    }

    fn board(slugs: &[&str]) -> Board {
        Board {
            day: 1,
            items: (0u8..)
                .zip(slugs)
                .map(|(slot, slug)| PlacedItem {
                    id: u64::from(slot) + 1,
                    slug: (*slug).to_owned(),
                    slot,
                    stats: ItemStats {
                        cooldown: 3.0,
                        damage: 10.0,
                        ..ItemStats::default()
                    },
                    ..PlacedItem::default()
                })
                .collect(),
            ..Board::default()
        }
    }

    fn count_with_catalog(
        board: &Board,
        catalog: &TypedItemCatalog,
        can_rotate: bool,
        wild_magic_active: bool,
    ) -> usize {
        let ctx = SearchContext::new(board, catalog, can_rotate, wild_magic_active, true);
        let found = layouts(board, catalog, can_rotate, wild_magic_active, true);
        let distinct: HashSet<_> = found.iter().map(|layout| ctx.canonical(layout)).collect();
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
    fn unknown_items_keep_full_slot_permutations() {
        let empty = TypedItemCatalog::default();
        assert_eq!(count_with_catalog(&board(&[]), &empty, false, false), 1);
        assert_eq!(count_with_catalog(&board(&["x"]), &empty, false, false), 6);
        assert_eq!(
            count_with_catalog(&board(&["x", "y", "z"]), &empty, false, false),
            120
        );
    }

    #[test]
    fn interchangeable_items_are_not_permuted() {
        let empty = TypedItemCatalog::default();
        assert_eq!(
            count_with_catalog(&board(&["x", "x"]), &empty, false, false),
            15
        );
        assert_eq!(
            count_with_catalog(
                &board(&["x", "x", "x", "y", "y", "z"]),
                &empty,
                false,
                false
            ),
            60
        );
        assert_eq!(
            count_with_catalog(&board(&["x"; 6]), &empty, false, false),
            1
        );
    }

    #[test]
    fn equivalent_normal_slots_collapse_free_melee_items() {
        let catalog = test_catalog();
        // Six identical Normal slots with only free melee items collapse to 1 layout.
        assert_eq!(
            count_with_catalog(&board(&["a", "b", "c"]), &catalog, false, false),
            1
        );
        // Adding one Damage slot gives 4 distinct assignments (empty or one of 3 items in Damage).
        let mut with_damage = board(&["a", "b", "c"]);
        with_damage.slots[1] = SlotKind::Damage;
        assert_eq!(count_with_catalog(&with_damage, &catalog, false, false), 4);
    }

    #[test]
    fn non_combat_directional_items_do_not_rotate() {
        let catalog = test_catalog();
        assert_eq!(
            count_with_catalog(&board(&["conjure_spear", "a"]), &catalog, true, false),
            1
        );
        assert_eq!(
            count_with_catalog(&board(&["wild_magic", "a"]), &catalog, true, false),
            1
        );
        // Active Wild Magic can transform its target into a ranged or adjacency item, so
        // reflections and free-slot collapsing stay disabled while valid/idle facings remain.
        assert!(count_with_catalog(&board(&["wild_magic", "a"]), &catalog, true, true) >= 15);
    }

    #[test]
    fn target_filter_and_idle_pruning_collapse_invalid_facings() {
        let catalog = test_catalog();
        // mace_study only affects Mace ("a"), never Sword ("b").
        // With smart idle drop, when mace_study is adjacent to "a", idle is dropped.
        let b = board(&["mace_study", "a", "b"]);
        let found = layouts(&b, &catalog, true, false, true);
        // Either mace_study targets "a" (1 canonical layout up to symmetry/slot equivalence)
        // or mace_study is not adjacent to "a" (idle, 1 layout for corner + 1 for middle? Let's verify).
        assert!(found.len() < 10);
        // No layout should have mace_study pointing at "b" when "a" is adjacent.
        for layout in &found[1..] {
            let ms_slot = layout[0].0;
            let ms_rot = layout[0]
                .1
                .unwrap_or_else(|| default_rotation("mace_study"));
            if let Some(target_slot) = adjacent_slot(u16::from(ms_slot), ms_rot)
                && target_slot == u16::from(layout[2].0)
            {
                // Pointing at "b" is only allowed as an idle fallback when "a" is not adjacent.
                let a_adjacent = Rotation::ALL
                    .into_iter()
                    .any(|r| adjacent_slot(u16::from(ms_slot), r) == Some(u16::from(layout[1].0)));
                assert!(!a_adjacent);
            }
        }
    }

    #[test]
    fn draconic_spear_below_star_3_keeps_idle_facing() {
        let catalog = test_catalog();
        let b = board(&["draconic_spear", "a"]);
        let ctx = SearchContext::new(&b, &catalog, true, false, true);
        let dirs = facings(&ctx, 0, 0, &[0, 1]);
        // Slot 0 has valid neighbor "a" at slot 1 (Right) plus guarded idle facing.
        assert_eq!(dirs.len(), 2);
    }

    #[test]
    fn spyglass_corner_dominance_and_symmetry_collapse_to_ten_layouts() {
        let catalog = test_catalog();
        // Put spyglass in middle slot 2 initially so layout 0 is also a middle placement.
        let mut b = board(&["a", "b", "spyglass", "c", "d", "e"]);
        // All 6 slots are Normal. Corner slots for spyglass are pruned; h-flip merges slot 2 and 3;
        // slot equivalence merges permutations within the 3 adjacent slots and within the 2 non-adjacent slots.
        // That leaves exactly C(5, 3) = 10 layouts!
        assert_eq!(count_with_catalog(&b, &catalog, false, false), 10);

        // When corner slot 0 is Multicast, corner dominance MUST NOT prune slot 0.
        b.slots[0] = SlotKind::Multicast;
        let found = layouts(&b, &catalog, false, false, true);
        assert!(found.iter().any(|layout| layout[2].0 == 0));
    }

    #[test]
    fn mixed_board_prunes_dominated_corner_while_preserving_multicast_corner() {
        let catalog = test_catalog();
        // Start with spyglass in middle slot 2 and ranged_bow in slot 5.
        let mut b = board(&["a", "b", "spyglass", "c", "e", "ranged_bow"]);
        b.slots[1] = SlotKind::Multicast;
        let found = layouts(&b, &catalog, false, false, true);

        // When spyglass is at corner 0 and ranged_bow is at extra slot 5, opposite middle 3
        // holds a free melee item on an identical Normal slot, so it must be pruned.
        assert!(
            !found
                .iter()
                .any(|layout| layout[2].0 == 0 && layout[5].0 == 5)
        );
        // Corner 1 is Multicast (different slot group from Normal slot 2), so it is preserved.
        assert!(found.iter().any(|layout| layout[2].0 == 1));
    }

    #[test]
    fn corner_dominance_preserves_corner_targeted_by_directional_item() {
        let catalog = test_catalog();
        // Place spyglass at 3 initially so layout 0 does not place it at corner 0, and break
        // reflection symmetry on slot 4 so (spyglass=0, time_pendant=2) stays distinct.
        let mut b = board(&["a", "b", "time_pendant", "spyglass", "c", "d"]);
        b.items[2].rotation = Some(Rotation::Up);
        b.slots[4] = SlotKind::Damage;
        let ctx = SearchContext::new(&b, &catalog, false, false, true);

        // spyglass at corner 0, time_pendant at 2 facing Up toward 0, free item at 3, d at 5.
        let targeted_layout = vec![
            (1, None),
            (3, None),
            (2, Some(Rotation::Up)),
            (0, None),
            (4, None),
            (5, None),
        ];
        assert!(!ctx.is_corner_dominated(&targeted_layout));

        let found = layouts(&b, &catalog, false, false, true);
        assert!(
            found
                .iter()
                .any(|layout| layout[3].0 == 0 && layout[2].0 == 2)
        );
    }

    #[test]
    fn corner_dominance_preserves_corner_when_extra_slot_is_adjacency_item() {
        let catalog = test_catalog();
        let b = board(&["a", "b", "spyglass", "c", "d", "pan"]);
        let ctx = SearchContext::new(&b, &catalog, false, false, true);

        // spyglass at corner 0, free item at 3, pan (adjacency item) at extra slot 5.
        let pan_extra_layout = vec![
            (1, None),
            (2, None),
            (0, None),
            (3, None),
            (4, None),
            (5, None),
        ];
        assert!(!ctx.is_corner_dominated(&pan_extra_layout));

        // Break symmetry so (0, 5) is not merged into another corner pair by reflections.
        let mut asym = b;
        asym.slots[1] = SlotKind::Damage;
        let found = layouts(&asym, &catalog, false, false, true);
        assert!(
            found
                .iter()
                .any(|layout| layout[2].0 == 0 && layout[5].0 == 5)
        );
    }

    #[test]
    fn corner_dominance_disabled_when_wild_magic_is_active() {
        let catalog = test_catalog();
        let b = board(&["a", "b", "spyglass", "c", "d", "wild_magic"]);
        let ctx = SearchContext::new(&b, &catalog, false, true, true);

        let corner_layout = vec![
            (1, None),
            (2, None),
            (0, None),
            (3, None),
            (4, None),
            (5, None),
        ];
        assert!(!ctx.is_corner_dominated(&corner_layout));

        let found = layouts(&b, &catalog, false, true, true);
        assert!(found.iter().any(|layout| layout[2].0 == 0));
    }

    #[test]
    fn toxic_day_7_distinguishes_explicit_3_from_implicit_poison_slot() {
        let catalog = test_catalog();
        let mut b = board(&["a"]);
        b.day = 7;
        b.perks = vec!["perk3".to_owned()];
        b.slots[0] = SlotKind::Poison;
        b.slot_stats[0] = Some(3.0);
        b.slots[1] = SlotKind::Poison;
        b.slot_stats[1] = None;
        // Slot 0 gives 3 Poison, slot 1 scales to day 8 (5 Poison), and slots 2..5 are Normal.
        let found = layouts(&b, &catalog, false, false, true);
        assert_eq!(found.len(), 3);
        assert!(found.iter().any(|layout| layout[0].0 == 1));
    }

    #[test]
    fn rainbow_rod_counts_as_valid_target_for_pack_filtered_directionals() {
        let catalog = test_catalog();
        let b = board(&["amber", "rainbow_rod"]);
        let ctx = SearchContext::new(&b, &catalog, true, false, true);
        let dirs = facings(&ctx, 0, 0, &[0, 1]);
        // Amber at slot 0 facing Right toward Rainbow Rod at slot 1 must be retained.
        assert!(dirs.contains(&Some(Rotation::Right)));
    }

    #[test]
    fn granted_class_tags_are_honored_by_class_filtered_directionals() {
        let catalog = test_catalog();
        let mut b = board(&["sword_techniques", "a"]);
        b.items[1].granted_types.push("Sword".to_owned());
        let ctx = SearchContext::new(&b, &catalog, true, false, true);
        let dirs = facings(&ctx, 0, 0, &[0, 1]);
        assert!(dirs.contains(&Some(Rotation::Right)));
    }

    #[test]
    fn active_wild_magic_and_natures_call_keep_idle_facing() {
        let catalog = test_catalog();
        let wm = board(&["wild_magic", "a"]);
        let ctx_wm = SearchContext::new(&wm, &catalog, true, true, true);
        // Right targets "a", plus an idle facing so Wild Magic can avoid a bad transform.
        assert_eq!(facings(&ctx_wm, 0, 0, &[0, 1]).len(), 2);

        let nc = board(&["natures_call", "mug_of_bock"]);
        let ctx_nc = SearchContext::new(&nc, &catalog, true, false, true);
        assert_eq!(facings(&ctx_nc, 0, 0, &[0, 1]).len(), 2);
    }

    #[test]
    fn non_monotonic_scoring_disables_corner_and_idle_dominance() {
        let catalog = test_catalog();
        let b = board(&["a", "b", "spyglass", "c", "d", "e"]);
        // With prune_dominated = false, corner placements of spyglass are preserved.
        let found = layouts(&b, &catalog, false, false, false);
        assert!(
            found
                .iter()
                .any(|layout| matches!(layout[2].0, 0 | 1 | 4 | 5))
        );

        let ms = board(&["mace_study", "a"]);
        let ctx = SearchContext::new(&ms, &catalog, true, false, false);
        // Both targeting "a" and idle facing are preserved when dominance pruning is disabled.
        assert_eq!(facings(&ctx, 0, 0, &[0, 1]).len(), 2);
    }
}
