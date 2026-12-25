//! On-trigger item ability implementations.

use oakentower_otfr::Side;
use oakentower_rng::draws;

use crate::mechanics::cooldown::{
    clamp_active_cooldown, clamp_base_cooldown, restart_cooldown_timer, shorten_cooldown_timer,
};
use crate::mechanics::targeting::{icicle_target_count, pick_icicle_target};
use crate::state::{CombatItem, CombatState};
use crate::timeline::tick::Clock;

use super::gain::{by_star, give_random_debuffs};
use super::modifier::{
    find_adjacent_items, find_facing_item, is_bomb_item, is_elven_item, is_fairy, is_flame_item,
    is_vampire_item,
};

/// Credits a qualifying combat gold payout to active friendly Cutlass copies.
pub(super) fn grant_combat_gold(state: &mut CombatState, owner: Side, amount: f64) {
    if amount <= 0.0 {
        return;
    }
    for it in &mut state.tower_mut(owner).items {
        if it.active && it.slug == "cutlass" {
            let mult = match it.tier {
                0 => 2.0,
                1 | 2 => 4.0,
                _ => 6.0,
            };
            it.base_damage += amount * mult;
        }
    }
}

pub(super) fn trigger_hook_crit(state: &mut CombatState, owner: Side, tier: u8) {
    let payout = match tier {
        0 => 2.0,
        1 => 4.0,
        2 => 6.0,
        _ => 0.0,
    };
    grant_combat_gold(state, owner, payout);
}

pub(super) fn trigger_midas_diary(state: &mut CombatState, owner: Side, tier: u8) {
    let payout = match tier {
        0 => 1.0,
        1 => 2.0,
        2 => 3.0,
        _ => 6.0,
    };
    grant_combat_gold(state, owner, payout);
}

pub(super) fn trigger_brass_knife(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    let payout = {
        let it = &mut state.tower_mut(owner).items[source_idx];
        let remaining = it.brass_knife_gold.get_or_insert(match tier {
            0 => 5,
            1 => 8,
            2 => 12,
            _ => 15,
        });
        let cur = *remaining;
        if *remaining > 0 {
            *remaining -= 1;
        }
        cur as f64
    };
    grant_combat_gold(state, owner, payout);
}

pub(super) fn trigger_bomb_wagon(state: &mut CombatState, owner: Side, tier: u8) {
    let clock = state.clock;
    let in_combat = state.in_combat;
    let charges_added = match tier {
        0 | 1 => 1.0,
        2 => 2.0,
        _ => 3.0,
    };
    let trigger_after = tier >= 3;
    let targets: Vec<usize> = state
        .tower(owner)
        .items
        .iter()
        .enumerate()
        .filter(|(_, it)| it.active && is_bomb_item(&it.slug))
        .map(|(i, _)| i)
        .collect();
    for idx in targets {
        let it = &mut state.tower_mut(owner).items[idx];
        if let Some(c) = it.charges_left.as_mut() {
            *c += charges_added;
        } else {
            it.charges_left = Some(charges_added);
        }
        if trigger_after {
            let bonus_mc = it.bonus_multicast();
            it.cast_queue.queue_trigger(1, bonus_mc, clock, in_combat);
        }
    }
}

pub(super) fn trigger_multitool(state: &mut CombatState, owner: Side, tier: u8) {
    let clock = state.clock;
    let in_combat = state.in_combat;
    let targets: Vec<usize> = state
        .tower(owner)
        .items
        .iter()
        .enumerate()
        .filter(|(_, it)| it.active && it.is_goblin && it.slug != "multitool")
        .map(|(i, _)| i)
        .collect();
    if tier >= 3 {
        for idx in targets {
            let it = &mut state.tower_mut(owner).items[idx];
            let bonus_mc = it.bonus_multicast();
            it.cast_queue.queue_trigger(1, bonus_mc, clock, in_combat);
        }
    } else {
        let seconds = match tier {
            0 => 0.5,
            1 => 1.0,
            _ => 2.0,
        };
        let reduction = seconds * (clock.rate() / clock.speedup());
        for idx in targets {
            let it = &mut state.tower_mut(owner).items[idx];
            if let Some(rem) = it.cooldown_timer.as_mut() {
                *rem = shorten_cooldown_timer(*rem, reduction);
            }
        }
    }
}

pub(super) fn trigger_launcher(state: &mut CombatState, owner: Side, tier: u8) {
    let clock = state.clock;
    let in_combat = state.in_combat;
    let eligible: Vec<usize> = state
        .tower(owner)
        .items
        .iter()
        .enumerate()
        .filter(|(_, it)| it.active && it.has_bow_tag && it.slug != "launcher")
        .map(|(i, _)| i)
        .collect();
    if eligible.is_empty() {
        return;
    }
    let picks = match tier {
        0 => 1,
        1 => 2,
        2 => 3,
        // The ability text names no limit, but a cast reaches at most four Bows.
        _ => 4,
    };
    let dmg_bonus = match tier {
        2 => 2.0,
        3 => 10.0,
        _ => 0.0,
    };
    let mut pool = eligible;
    let max_picks = picks.min(pool.len());
    let mut chosen = Vec::with_capacity(max_picks);
    for _ in 0..max_picks {
        let pick = draws::int_up_to(&mut state.rng, (pool.len() - 1) as i64) as usize;
        chosen.push(pool.swap_remove(pick));
    }
    for idx in chosen {
        let it = &mut state.tower_mut(owner).items[idx];
        if dmg_bonus > 0.0 {
            it.base_damage += dmg_bonus;
        }
        let bonus_mc = it.bonus_multicast();
        it.cast_queue.queue_trigger(1, bonus_mc, clock, in_combat);
    }
}

pub(super) fn trigger_warhorn(state: &mut CombatState, owner: Side, tier: u8, slot_index: u16) {
    let (mult, targets) = if tier >= 3 {
        let all: Vec<usize> = state
            .tower(owner)
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.active)
            .map(|(i, _)| i)
            .collect();
        (6.0, all)
    } else {
        let m = match tier {
            0 => 1.0,
            1 => 2.0,
            _ => 4.0,
        };
        (m, find_adjacent_items(state, owner, slot_index))
    };
    for idx in targets {
        let it = &mut state.tower_mut(owner).items[idx];
        let bonus = it.effective_crit() * mult;
        if bonus > 0.0 {
            it.damage_bonus += bonus;
        }
    }
}

pub(super) fn trigger_time_pendant(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    let clock = state.clock;
    let in_combat = state.in_combat;
    if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let it = &mut state.tower_mut(owner).items[target_idx];
        if tier >= 3 {
            let bonus_mc = it.bonus_multicast();
            it.cast_queue.queue_trigger(1, bonus_mc, clock, in_combat);
        } else {
            let seconds = match tier {
                0 => 1.0,
                1 => 2.0,
                _ => 4.0,
            };
            let reduction = seconds * (clock.rate() / clock.speedup());
            if let Some(rem) = it.cooldown_timer.as_mut() {
                *rem = shorten_cooldown_timer(*rem, reduction);
            }
        }
    }
}

pub(super) fn trigger_dream_catcher(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    let clock = state.clock;
    if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let it = &mut state.tower_mut(owner).items[target_idx];
        if it.base_cooldown <= 0.0 {
            return;
        }
        if tier >= 3 {
            if it.base_cooldown > 1.0 {
                it.base_cooldown = 1.0;
                it.active_cooldown =
                    clamp_active_cooldown(1.0 / clock.speedup(), clock.speed, it.is_astral_hammer);
                it.cooldown_timer = Some(restart_cooldown_timer(1.0 / clock.speedup(), clock));
            }
        } else {
            let pct = match tier {
                0 => 0.05,
                1 => 0.10,
                _ => 0.15,
            };
            shorten_cooldown_by_share(it, pct, clock);
        }
    }
}

pub(super) fn trigger_lost_fragment(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    let clock = state.clock;
    if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        if tier >= 3 {
            target.base_multicast = target.base_multicast.saturating_add(1);
        } else {
            target.multicast_bonus = target.multicast_bonus.saturating_add(1);
        }
    }
    let base_slow = match tier {
        0 => 4.0,
        1 => 2.0,
        _ => 0.0,
    };
    if base_slow > 0.0 {
        let slow = base_slow / clock.speedup();
        let src = &mut state.tower_mut(owner).items[source_idx];
        // The penalty ends with the fight, so the base cooldown stays unchanged.
        src.active_cooldown += slow;
        if let Some(rem) = src.cooldown_timer.as_mut() {
            *rem = shorten_cooldown_timer(*rem, -slow * clock.rate());
        }
    }
}

pub(super) fn trigger_natures_call(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        match tier {
            0 => target.multicast_bonus = target.multicast_bonus.saturating_add(1),
            1 => target.multicast_bonus = target.multicast_bonus.saturating_add(2),
            2 => target.multicast_bonus = target.multicast_bonus.saturating_add(3),
            _ => target.base_multicast = target.base_multicast.saturating_add(4),
        }
    }
}

pub(super) fn trigger_modern_archery(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    if tier >= 2 {
        let mc = if tier == 2 { 3 } else { 6 };
        let dmg = if tier >= 3 { 10.0 } else { 0.0 };
        let targets: Vec<usize> = state
            .tower(owner)
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.active && it.has_bow_tag)
            .map(|(i, _)| i)
            .collect();
        for idx in targets {
            let it = &mut state.tower_mut(owner).items[idx];
            it.base_multicast = it.base_multicast.saturating_add(mc);
            it.base_damage += dmg;
        }
    } else if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        if target.has_bow_tag {
            let mc = if tier == 0 { 1 } else { 2 };
            target.base_multicast = target.base_multicast.saturating_add(mc);
        }
    }
}

pub(super) fn trigger_fire_orb(state: &mut CombatState, owner: Side, source_idx: usize, tier: u8) {
    let clock = state.clock;
    let in_combat = state.in_combat;
    if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        if is_flame_item(&target.slug) {
            let burn_add = match tier {
                0 => 1.0,
                1 | 2 => 2.0,
                _ => 4.0,
            };
            target.base_burn += burn_add;
            if tier == 2 && target.slug != "fire_orb" {
                let bonus_mc = target.bonus_multicast();
                target
                    .cast_queue
                    .queue_trigger(1, bonus_mc, clock, in_combat);
            } else if tier >= 3 {
                let bonus_mc = target.bonus_multicast();
                target
                    .cast_queue
                    .queue_trigger(2, bonus_mc, clock, in_combat);
            }
        }
    }
}

pub(super) fn trigger_wrench(state: &mut CombatState, owner: Side, source_idx: usize, tier: u8) {
    if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        if target.is_goblin {
            match tier {
                0 => target.multicast_bonus = target.multicast_bonus.saturating_add(1),
                1 => target.multicast_bonus = target.multicast_bonus.saturating_add(2),
                2 => target.multicast_bonus = target.multicast_bonus.saturating_add(3),
                _ => target.base_multicast = target.base_multicast.saturating_add(1),
            }
        }
    }
}

pub(super) fn trigger_how_to_grow(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    if tier >= 3 {
        let targets: Vec<usize> = state
            .tower(owner)
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.active && is_elven_item(&it.slug))
            .map(|(i, _)| i)
            .collect();
        for idx in targets {
            state.tower_mut(owner).items[idx].base_damage += 12.0;
        }
    } else if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        if is_elven_item(&target.slug) {
            let dmg = match tier {
                0 => 3.0,
                1 => 6.0,
                _ => 12.0,
            };
            target.base_damage += dmg;
        }
    }
}

pub(super) fn trigger_elvish_orb(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    tier: u8,
) {
    let clock = state.clock;
    let in_combat = state.in_combat;
    if tier < 3 {
        let src = &mut state.tower_mut(owner).items[source_idx];
        if src.base_multicast > 0 || src.multicast_bonus > 0 {
            src.base_multicast = 0;
            src.multicast_bonus = 0;
        }
    }
    if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        if is_elven_item(&target.slug) {
            if target.slug != "elvish_orb" || target.tier >= 3 {
                let mc = match tier {
                    0 => 1,
                    1 => 2,
                    2 => 4,
                    _ => 5,
                };
                target.base_multicast = target.base_multicast.saturating_add(mc);
            }
            if tier >= 3 {
                let bonus_mc = target.bonus_multicast();
                target
                    .cast_queue
                    .queue_trigger(1, bonus_mc, clock, in_combat);
            }
        }
    }
}

pub(super) fn trigger_blood_pact(state: &mut CombatState, owner: Side, tier: u8) {
    let bonus = match tier {
        0 => 1.0,
        1 => 2.0,
        2 => 4.0,
        _ => 10.0,
    };
    for target in &mut state.tower_mut(owner).items {
        if target.active && is_vampire_item(&target.slug) {
            target.base_damage += bonus;
        }
    }
}

/// Counts Dread casts and grants its permanent damage after the cast that earned it.
pub(super) fn trigger_dread(state: &mut CombatState, owner: Side, source_idx: usize, tier: u8) {
    let casts = {
        let it = &mut state.tower_mut(owner).items[source_idx];
        it.trigger_count = it.trigger_count.saturating_add(1);
        it.trigger_count
    };
    if tier < 3 && !casts.is_multiple_of(2) {
        return;
    }
    if tier < 2 {
        let gain = if tier == 0 { 1.0 } else { 2.0 };
        state.tower_mut(owner).items[source_idx].base_damage += gain;
        return;
    }
    for it in &mut state.tower_mut(owner).items {
        if it.active && it.slug == "dread" {
            it.base_damage += 2.0;
        }
    }
}

/// Permanently raises the damage of Shock triggers dealt by `owner`.
pub(super) fn raise_shock_damage(state: &mut CombatState, owner: Side, gain: f64) {
    state.tower_mut(owner).shock_damage_gain += gain;
    state
        .tower_mut(CombatState::opposing_side(owner))
        .shock_damage += gain;
}

/// Permanently gives friendly Axes damage and Crit.
pub(super) fn give_axes(state: &mut CombatState, owner: Side, damage: f64, crit: f64) {
    for it in &mut state.tower_mut(owner).items {
        if it.active && it.has_tag("Axe") {
            it.base_damage += damage;
            it.base_crit += crit;
        }
    }
}

/// Triggers an item `count` times through its cast queue.
pub(super) fn queue_item_trigger(state: &mut CombatState, owner: Side, idx: usize, count: u32) {
    let clock = state.clock;
    let in_combat = state.in_combat;
    let it = &mut state.tower_mut(owner).items[idx];
    let bonus_mc = it.bonus_multicast();
    it.cast_queue
        .queue_trigger(count, bonus_mc, clock, in_combat);
}

/// Sets an item's cooldown for this fight and restarts its timer. Never slows the item down.
pub(super) fn set_fight_cooldown(it: &mut CombatItem, seconds: f64, clock: Clock) {
    let target = clamp_active_cooldown(seconds / clock.speedup(), clock.speed, it.is_astral_hammer);
    if target < it.active_cooldown {
        it.active_cooldown = target;
        if it.cooldown_timer.is_some() {
            it.cooldown_timer = Some(restart_cooldown_timer(target, clock));
        }
    }
}

/// Permanently shortens an item's cooldown by `seconds` of game time.
pub(super) fn reduce_permanent_cooldown(it: &mut CombatItem, seconds: f64, clock: Clock) {
    let before = it.base_cooldown;
    if before <= 0.0 {
        return;
    }
    it.base_cooldown = clamp_base_cooldown(before - seconds).min(before);
    let step = (before - it.base_cooldown) / clock.speedup();
    it.active_cooldown =
        clamp_active_cooldown(it.active_cooldown - step, clock.speed, it.is_astral_hammer);
    if let Some(rem) = it.cooldown_timer.as_mut() {
        *rem = shorten_cooldown_timer(*rem, step * clock.rate());
    }
}

/// Permanently shortens a cooldown by `share`, rounded to 0.1 s and at least 0.1 s.
fn shorten_cooldown_by_share(it: &mut CombatItem, share: f64, clock: Clock) {
    if it.base_cooldown <= 0.0 {
        return;
    }
    let reduction = ((it.base_cooldown * share * 10.0).round() / 10.0).max(0.1);
    it.base_cooldown = clamp_base_cooldown(it.base_cooldown - reduction);
    it.active_cooldown = clamp_active_cooldown(
        it.active_cooldown - reduction / clock.speedup(),
        clock.speed,
        it.is_astral_hammer,
    );
    if let Some(rem) = it.cooldown_timer.as_mut() {
        *rem = shorten_cooldown_timer(*rem, reduction * clock.rate() / clock.speedup());
    }
}

/// Removes `seconds` of game time from a running cooldown only.
pub(super) fn cut_running_cooldown(it: &mut CombatItem, seconds: f64, clock: Clock) {
    if let Some(rem) = it.cooldown_timer.as_mut() {
        *rem = shorten_cooldown_timer(*rem, seconds * clock.rate() / clock.speedup());
    }
}

/// Item Types that abilities can hand out. Potions and Shards are not tower items.
const ITEM_TYPES: [&str; 19] = [
    "Amulet", "Artifact", "Axe", "Bow", "Card", "Dagger", "Fairy", "Mace", "Magic", "Orb", "Relic",
    "Ring", "Shield", "Spear", "Spell", "Sword", "Vampire", "Warfare", "Wind",
];

/// Gives an item `count` random Types it does not have yet.
pub(super) fn give_random_types(state: &mut CombatState, owner: Side, idx: usize, count: usize) {
    for _ in 0..count {
        let it = &state.tower(owner).items[idx];
        let missing: Vec<&str> = ITEM_TYPES
            .into_iter()
            .filter(|tag| !it.has_tag(tag))
            .collect();
        if missing.is_empty() {
            break;
        }
        let pick = draws::int_up_to(&mut state.rng, (missing.len() - 1) as i64) as usize;
        state.tower_mut(owner).items[idx].add_type(missing[pick]);
    }
    share_types_with_turnbound_rings(state, owner);
}

/// Turnbound Ring always has every Type of the items in its tower.
fn share_types_with_turnbound_rings(state: &mut CombatState, owner: Side) {
    let items = &mut state.tower_mut(owner).items;
    if !items.iter().any(|it| it.slug == "turnbound_ring") {
        return;
    }
    let tags: Vec<String> = items.iter().flat_map(|it| it.tags.clone()).collect();
    for ring in items.iter_mut().filter(|it| it.slug == "turnbound_ring") {
        for tag in &tags {
            ring.add_type(tag);
        }
    }
}

/// Fairy Orb gives the Fairy item it faces a new Type and a shorter cooldown.
pub(super) fn trigger_fairy_orb(state: &mut CombatState, owner: Side, source_idx: usize, star: u8) {
    let clock = state.clock;
    let Some(idx) = find_facing_item(state, owner, source_idx)
        .filter(|&idx| is_fairy(&state.tower(owner).items[idx]))
    else {
        return;
    };
    if star >= 3 {
        for tag in ITEM_TYPES {
            state.tower_mut(owner).items[idx].add_type(tag);
        }
        share_types_with_turnbound_rings(state, owner);
    } else {
        give_random_types(state, owner, idx, 1);
    }
    let it = &mut state.tower_mut(owner).items[idx];
    shorten_cooldown_by_share(it, by_star(star, [0.05, 0.1, 0.2, 0.25]), clock);
}

/// Recharge Rod adds Charges to the item it faces. Star 3 works through its Start of Combat.
pub(super) fn trigger_recharge_rod(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    star: u8,
) {
    if let Some(idx) = find_facing_item(state, owner, source_idx)
        && let Some(charges) = state.tower_mut(owner).items[idx].charges_left.as_mut()
    {
        *charges += by_star(star, [1.0, 2.0, 1.0, 0.0]);
    }
}

/// Arcane Orb gives the Arcane item it faces random debuffs.
pub(super) fn trigger_arcane_orb(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    star: u8,
) {
    let Some(idx) = find_facing_item(state, owner, source_idx)
        .filter(|&idx| state.tower(owner).items[idx].in_pack("Arcane"))
    else {
        return;
    };
    give_random_debuffs(state, owner, idx, by_star(star, [1, 2, 4, 6]));
    if star >= 3 {
        queue_item_trigger(state, owner, idx, 1);
    }
}

/// Runic Shield star 3 gains one debuff per Arcane item.
pub(super) fn trigger_runic_shield(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    star: u8,
) {
    let items = &state.tower(owner).items;
    let arcane = items
        .iter()
        .filter(|it| it.active && it.in_pack("Arcane"))
        .count() as u32;
    let count = by_star(star, [0, 0, 1, arcane]);
    give_random_debuffs(state, owner, source_idx, count);
}

/// Freezes random enemy items, unfrozen ones first.
pub(super) fn trigger_icicle(state: &mut CombatState, owner: Side, star: u8) {
    let clock = state.clock;
    let enemy = CombatState::opposing_side(owner);
    let items = &state.tower(enemy).items;
    let with_state = |frozen: bool| -> Vec<usize> {
        (0..items.len())
            .filter(|&i| items[i].active && items[i].freeze.is_frozen() == frozen)
            .collect()
    };
    let (mut unfrozen, mut frozen) = (with_state(false), with_state(true));
    if star >= 3 {
        for it in &mut state.tower_mut(enemy).items {
            it.freeze.apply_or_refresh(clock);
        }
        return;
    }
    for _ in 0..icicle_target_count(star) {
        let Some((idx, _)) = pick_icicle_target(&mut state.rng, &unfrozen, &frozen) else {
            return;
        };
        unfrozen.retain(|&i| i != idx);
        frozen.retain(|&i| i != idx);
        state.tower_mut(enemy).items[idx]
            .freeze
            .apply_or_refresh(clock);
    }
}

/// Triggers an item again on its first cast of the fight.
pub(super) fn trigger_first_cast_again(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    casts: u32,
) {
    let it = &mut state.tower_mut(owner).items[source_idx];
    if casts > 0 && it.trigger_count == 0 {
        it.trigger_count = 1;
        queue_item_trigger(state, owner, source_idx, casts);
    }
}

/// Novice Blade destroys a share of the enemy Shield.
pub(super) fn trigger_novice_blade(state: &mut CombatState, owner: Side, star: u8) {
    let health = &mut state.tower_mut(CombatState::opposing_side(owner)).health;
    let destroyed = (health.shield * by_star(star, [0.0, 0.0, 0.4, 0.8])).round_ties_even();
    health.shield = (health.shield - destroyed).max(0.0);
}

/// Glass Knife star 3 runs the "When you pass" abilities of all friendly items.
pub(super) fn trigger_pass_effects(state: &mut CombatState, owner: Side) {
    let clock = state.clock;
    for idx in 0..state.tower(owner).items.len() {
        let items = &mut state.tower_mut(owner).items;
        let it = &mut items[idx];
        if !it.active {
            continue;
        }
        let star = it.tier;
        match it.slug.as_str() {
            "kings_blade" if star >= 3 => it.base_damage += (it.effective_crit() / 2.0).floor(),
            "kings_blade" => {
                let gain = by_star(star, [2.0, 4.0, 8.0, 0.0]);
                it.base_damage += gain;
                it.base_crit += gain;
            }
            "kings_bow" if star >= 3 => {
                for bow in items.iter_mut().filter(|it| it.active && it.has_bow_tag) {
                    bow.base_damage += 1.0;
                }
            }
            "kings_bow" => {
                reduce_permanent_cooldown(it, by_star(star, [0.1, 0.2, 0.5, 0.0]), clock);
                it.base_damage += by_star(star, [0.0, 0.0, 1.0, 0.0]);
            }
            "kings_shield" => {
                it.base_shield += by_star(star, [4.0, 8.0, 16.0, 16.0]);
                it.base_heal += by_star(star, [0.0, 0.0, 0.0, 16.0]);
            }
            "whetstone" if star >= 3 => {
                for it in items.iter_mut().filter(|it| it.active) {
                    it.base_damage += 10.0;
                }
            }
            _ => {}
        }
    }
}

/// Sharpsteel gains damage from its own Crits. Star 3 gives it to all friendly items.
pub(super) fn trigger_sharpsteel_crit(state: &mut CombatState, owner: Side, idx: usize, star: u8) {
    if star < 3 {
        state.tower_mut(owner).items[idx].base_damage += by_star(star, [1.0, 2.0, 4.0, 0.0]);
        return;
    }
    for it in &mut state.tower_mut(owner).items {
        if it.active {
            it.base_damage += 5.0;
        }
    }
}

/// Draconic Spear moves its permanent Crit to the item it faces. Star 3 keeps its own.
pub(super) fn trigger_draconic_spear_crit(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    star: u8,
) {
    let Some(target_idx) = find_facing_item(state, owner, source_idx) else {
        return;
    };
    let items = &mut state.tower_mut(owner).items;
    let crit = items[source_idx].base_crit;
    items[target_idx].base_crit += crit * by_star(star, [1.0, 2.0, 3.0, 3.0]);
    if star < 3 {
        items[source_idx].base_crit = 0.0;
    }
}
