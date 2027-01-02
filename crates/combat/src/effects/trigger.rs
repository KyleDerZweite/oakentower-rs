//! On-trigger item ability implementations.

use std::sync::Arc;

use oakentower_records::Side;
use oakentower_rng::draws;

use crate::mechanics::cooldown::{
    clamp_active_cooldown, clamp_base_cooldown, restart_cooldown_timer, shorten_cooldown_timer,
};
use crate::mechanics::targeting::{icicle_target_count, pick_icicle_target};
use crate::quirks::GameQuirk;
use crate::state::{CombatItem, CombatState};
use crate::timeline::tick::Clock;

use super::gain::{StatGain, by_star, give_random_debuffs, lasting};
use super::modifier::{THEMES, find_adjacent_items, find_facing_item, is_bomb_item};

/// Credits a qualifying combat gold payout to active friendly Cutlass copies.
pub(super) fn grant_combat_gold(state: &mut CombatState, owner: Side, amount: f64) {
    if amount <= 0.0 {
        return;
    }
    let tower = state.tower_mut(owner);
    tower.gold_gain += amount;
    if !tower.has_cutlass {
        return;
    }
    for it in &mut tower.items {
        if it.active && &*it.slug == "cutlass" {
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
        _ => {
            state
                .tower_mut(owner)
                .rewards
                .push(crate::accounting::FightReward::Item {
                    slug: "goblet".to_owned(),
                    count: 2,
                });
            0.0
        }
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
        if tier == 0 {
            *it.charges_left.get_or_insert(0.0) += charges_added;
        } else {
            it.add_max_charges(charges_added);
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
        .filter(|(_, it)| it.active && it.in_pack("Goblin") && &*it.slug != "multitool")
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
                *rem = shorten_cooldown_timer(*rem, reduction, clock);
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
        .filter(|(_, it)| it.active && it.has_bow_tag && &*it.slug != "launcher")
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
    let chosen = if state.exact_visuals {
        // The game shuffles all Bows and takes the first ones.
        draws::shuffle(state.rng.pick(pool.len()), &mut pool);
        pool.truncate(max_picks);
        pool
    } else {
        let mut chosen = Vec::with_capacity(max_picks);
        for _ in 0..max_picks {
            let pick =
                draws::int_up_to(state.rng.pick(pool.len()), (pool.len() - 1) as i64) as usize;
            chosen.push(pool.swap_remove(pick));
        }
        chosen
    };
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
    let mut targets = [0usize; 6];
    let mut len = 0usize;
    let mult = if tier >= 3 {
        for (i, it) in state.tower(owner).items.iter().enumerate() {
            if it.active && len < targets.len() {
                targets[len] = i;
                len += 1;
            }
        }
        6.0
    } else {
        let m = match tier {
            0 => 1.0,
            1 => 2.0,
            _ => 4.0,
        };
        let adj = find_adjacent_items(state, owner, slot_index);
        len = adj.len();
        targets[..len].copy_from_slice(adj.as_slice());
        m
    };
    for &idx in &targets[..len] {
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
                *rem = shorten_cooldown_timer(*rem, reduction, clock);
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
                it.active_cooldown = clamp_active_cooldown(
                    1.0 / clock.speedup(),
                    clock.speed,
                    it.keeps_short_cooldown,
                );
                it.cooldown_timer = Some(restart_cooldown_timer(1.0 / clock.speedup(), clock));
            }
        } else {
            let pct = match tier {
                0 => 0.05,
                1 => 0.10,
                _ => 0.15,
            };
            let tenths = (it.base_cooldown * pct * 10.0).round_ties_even();
            shorten_cooldown(it, tenths / 10.0, clock);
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
            *rem = shorten_cooldown_timer(*rem, -slow * clock.rate(), clock);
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
        if target.in_pack("Flame") {
            let burn_add = match tier {
                0 => 1.0,
                1 | 2 => 2.0,
                _ => 4.0,
            };
            target.base_burn += burn_add;
            if tier == 2 && &*target.slug != "fire_orb" {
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
        if target.in_pack("Goblin") {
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
            .filter(|(_, it)| it.active && it.in_pack("Elven"))
            .map(|(i, _)| i)
            .collect();
        for idx in targets {
            state.tower_mut(owner).items[idx].base_damage += 12.0;
        }
    } else if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
        let target = &mut state.tower_mut(owner).items[target_idx];
        if target.in_pack("Elven") {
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
        if target.in_pack("Elven") {
            if &*target.slug != "elvish_orb" || target.tier >= 3 {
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
        if target.active && target.in_pack("Vampire") {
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
        if it.active && &*it.slug == "dread" {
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

/// Permanently shortens an item's cooldown by `seconds`. The running cooldown loses the same
/// time divided by `speedup`.
pub(super) fn reduce_permanent_cooldown(
    it: &mut CombatItem,
    seconds: f64,
    speedup: f64,
    clock: Clock,
) {
    let before = it.base_cooldown;
    if before <= 0.0 {
        return;
    }
    it.base_cooldown = clamp_base_cooldown(before - seconds).min(before);
    let step = (before - it.base_cooldown) / speedup;
    it.active_cooldown = clamp_active_cooldown(
        it.active_cooldown - step,
        clock.speed,
        it.keeps_short_cooldown,
    );
    if let Some(rem) = it.cooldown_timer.as_mut() {
        *rem = shorten_cooldown_timer(*rem, step * clock.rate(), clock);
    }
}

/// Permanently shortens a cooldown by `seconds`, at least 0.1 s.
///
/// The running length can fall below its minimum. The item's next turn restores the minimum, but
/// a cooldown that restarts on that turn still uses the short length.
fn shorten_cooldown(it: &mut CombatItem, seconds: f64, clock: Clock) {
    if it.base_cooldown <= 0.0 {
        return;
    }
    let reduction = seconds.max(0.1);
    it.base_cooldown = clamp_base_cooldown(it.base_cooldown - reduction);
    it.active_cooldown -= reduction / clock.speedup();
    if let Some(rem) = it.cooldown_timer.as_mut() {
        *rem = shorten_cooldown_timer(*rem, reduction * clock.rate() / clock.speedup(), clock);
    }
}

/// Removes `seconds` of game time from a running cooldown only.
pub(super) fn cut_running_cooldown(it: &mut CombatItem, seconds: f64, clock: Clock) {
    if let Some(rem) = it.cooldown_timer.as_mut() {
        *rem = shorten_cooldown_timer(*rem, seconds * clock.rate() / clock.speedup(), clock);
    }
}

/// Gives an item `count` random thematic Types it does not have yet.
///
/// Types whose pack is part of the run come first. The others follow once it has all of those.
pub(super) fn give_random_types(state: &mut CombatState, owner: Side, idx: usize, count: usize) {
    for _ in 0..count {
        let it = &state.tower(owner).items[idx];
        let (in_run, others): (Vec<&str>, Vec<&str>) = THEMES
            .into_iter()
            .filter(|theme| !it.in_pack(theme))
            .partition(|theme| {
                state
                    .run_packs
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(theme))
            });
        let missing = if in_run.is_empty() { others } else { in_run };
        if missing.is_empty() {
            break;
        }
        let pick =
            draws::int_up_to(state.rng.pick(missing.len()), (missing.len() - 1) as i64) as usize;
        state.tower_mut(owner).items[idx].add_theme(missing[pick]);
    }
    share_types_with_turnbound_rings(&mut state.tower_mut(owner).items);
}

/// Turnbound Ring borrows the thematic Types of all other items in its tower.
///
/// It replaces the Types it had, including ones another item gave it directly.
pub fn share_types_with_turnbound_rings(items: &mut [CombatItem]) {
    let is_ring = |it: &CombatItem| &*it.slug == "turnbound_ring";
    if !items.iter().any(is_ring) {
        return;
    }
    let mut themes: Vec<String> = Vec::new();
    for it in items.iter().filter(|it| it.active && !is_ring(it)) {
        for theme in it.themes() {
            if !themes.iter().any(|known| known.as_str() == theme) {
                themes.push(theme.to_owned());
            }
        }
    }
    let shared = Arc::new(themes);
    for ring in items.iter_mut().filter(|it| is_ring(it)) {
        ring.packs = Arc::clone(&shared);
        ring.refresh_pack_mask();
    }
}

/// Fairy Orb gives the Fairy item it faces a new Type and a shorter cooldown.
pub(super) fn trigger_fairy_orb(state: &mut CombatState, owner: Side, source_idx: usize, star: u8) {
    let clock = state.clock;
    let Some(idx) = find_facing_item(state, owner, source_idx)
        .filter(|&idx| state.tower(owner).items[idx].in_pack("Fairy"))
    else {
        return;
    };
    if star >= 3 {
        give_random_types(state, owner, idx, THEMES.len());
    } else {
        give_random_types(state, owner, idx, 1);
    }
    let it = &mut state.tower_mut(owner).items[idx];
    // The reduction is rounded to whole seconds, so short cooldowns lose the minimum of 0.1 s.
    let shortened = it.base_cooldown * by_star(star, [0.95, 0.9, 0.8, 0.75]);
    let reduction = (it.base_cooldown - shortened).round_ties_even();
    shorten_cooldown(it, reduction, clock);
}

/// Recharge Rod adds Charges to the item it faces. Star 3 works through [`refill_faced_item`].
pub(super) fn trigger_recharge_rod(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    star: u8,
) {
    let Some(idx) = find_facing_item(state, owner, source_idx) else {
        return;
    };
    let it = &mut state.tower_mut(owner).items[idx];
    if let Some(charges) = it.charges_left.as_mut() {
        match star {
            0 | 1 => *charges += by_star(star, [1.0, 2.0, 0.0, 0.0]),
            2 => it.add_max_charges(1.0),
            _ => {}
        }
    }
}

/// Items whose ability also acts on turns without a cast.
pub(crate) fn acts_every_turn(slug: &str) -> bool {
    matches!(
        slug,
        "diamond_axe" | "executioner" | "goobert" | "recharge_rod"
    )
}

/// Whether the enemy's HP is low enough for the Executioner at `source_idx` to kill it now.
pub(crate) fn can_execute(state: &CombatState, owner: Side, source_idx: usize) -> bool {
    let it = &state.tower(owner).items[source_idx];
    if !it.active || &*it.slug != "executioner" || it.trigger_count > 0 {
        return false;
    }
    let share = by_star(it.tier, [0.15, 0.20, 0.25, 0.40]);
    let target = state.tower(CombatState::opposing_side(owner));
    target.health.hp > 0.0 && target.health.hp <= (target.max_hp * share).round_ties_even()
}

/// Whether the item at `source_idx`, one that [`acts_every_turn`], does nothing on its next turns
/// unless something else happens first.
pub(crate) fn waits_for_change(state: &CombatState, owner: Side, source_idx: usize) -> bool {
    let it = &state.tower(owner).items[source_idx];
    let faced =
        || find_facing_item(state, owner, source_idx).map(|idx| &state.tower(owner).items[idx]);
    match &*it.slug {
        "recharge_rod" => {
            it.tier < 3 || faced().is_none_or(|item| item.charges_left == item.max_charges)
        }
        "diamond_axe" | "goobert" => faced().is_none_or(|item| item.casts == it.seen_casts),
        "executioner" => !can_execute(state, owner, source_idx),
        _ => false,
    }
}

/// Recharge Rod star 3 sets the item it faces to its full Charges on every tick.
pub fn refill_faced_item(state: &mut CombatState, owner: Side, source_idx: usize) {
    let rod = &state.tower(owner).items[source_idx];
    if !rod.active || &*rod.slug != "recharge_rod" || rod.tier < 3 {
        return;
    }
    if let Some(idx) = find_facing_item(state, owner, source_idx) {
        let it = &mut state.tower_mut(owner).items[idx];
        it.charges_left = it.max_charges;
    }
}

/// Goobert and Diamond Axe check the casts of the item they face on their own turn.
/// Returns `true` if a Diamond Axe gained debuffs.
pub fn watch_faced_item(state: &mut CombatState, owner: Side, source_idx: usize) -> bool {
    let watcher = &state.tower(owner).items[source_idx];
    let is_axe = &*watcher.slug == "diamond_axe";
    if !watcher.active || !(is_axe || &*watcher.slug == "goobert") {
        return false;
    }
    let (star, seen) = (watcher.tier, watcher.seen_casts);
    let Some(idx) = find_facing_item(state, owner, source_idx) else {
        return false;
    };
    let casts = state.tower(owner).items[idx].casts;
    if casts == seen {
        return false;
    }
    let quirks = state.clock.quirks;
    if is_axe {
        let axe = &mut state.tower_mut(owner).items[source_idx];
        axe.seen_casts = casts;
        let gains = match (star, quirks.has(GameQuirk::DiamondAxeSkipsTriggers)) {
            (0..=2, true) => u32::from(casts.is_multiple_of(7)),
            (0..=2, false) => casts / 7 - seen / 7,
            (_, true) => 1,
            (_, false) => casts - seen,
        };
        let stacks = by_star(star, [2.0, 4.0, 6.0, 1.0]) * f64::from(gains);
        let gain = StatGain {
            bleed: stacks,
            shock: stacks,
            ..lasting(star)
        };
        gain.give(axe);
        return gains > 0;
    }
    let reactions = if quirks.has(GameQuirk::GoobertBatchesTriggers) {
        1
    } else {
        casts - seen
    };
    let goobert = &mut state.tower_mut(owner).items[source_idx];
    goobert.seen_casts = casts;
    goobert.base_shield += by_star(star, [0.0, 0.0, 0.0, 2.0]) * f64::from(reactions);
    let triggers = by_star(star, [1, 2, 3, 4]) * reactions;
    queue_item_trigger(state, owner, source_idx, triggers);
    false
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

/// Freezes random enemy items, unfrozen ones first. Further picks refresh a random item.
pub(super) fn trigger_icicle(state: &mut CombatState, owner: Side, star: u8) {
    let clock = state.clock;
    let enemy = CombatState::opposing_side(owner);
    for _ in 0..icicle_target_count(star) {
        let mut unfrozen = [0usize; 6];
        let mut unfrozen_len = 0usize;
        let mut frozen = [0usize; 6];
        let mut frozen_len = 0usize;
        for (i, it) in state.tower(enemy).items.iter().enumerate() {
            if !it.active {
                continue;
            }
            if it.freeze.is_frozen() {
                if frozen_len < frozen.len() {
                    frozen[frozen_len] = i;
                    frozen_len += 1;
                }
            } else if unfrozen_len < unfrozen.len() {
                unfrozen[unfrozen_len] = i;
                unfrozen_len += 1;
            }
        }
        let choices = if unfrozen_len == 0 {
            frozen_len
        } else {
            unfrozen_len
        };
        let Some((idx, _)) = pick_icicle_target(
            state.rng.pick(choices),
            &unfrozen[..unfrozen_len],
            &frozen[..frozen_len],
        ) else {
            return;
        };
        let tower = state.tower_mut(enemy);
        tower.items[idx].freeze.apply_or_refresh(clock);
        tower.has_frozen = true;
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
    if star >= 2 {
        health.shield = (health.shield * by_star(star, [1.0, 1.0, 0.6, 0.2])).round_ties_even();
    }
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
        match &*it.slug {
            "kings_blade" if star >= 3 => {
                it.base_damage += (it.effective_crit() / 2.0).round_ties_even();
            }
            "kings_blade" => {
                let gain = by_star(star, [2.0, 4.0, 8.0, 0.0]);
                it.base_damage += gain;
                it.base_crit += gain;
            }
            "kings_bow" if star >= 3 => {
                // Reaches the Bows of both towers.
                for side in [Side::Player, Side::Opponent] {
                    let bows = state.tower_mut(side).items.iter_mut();
                    for bow in bows.filter(|it| it.has_bow_tag) {
                        bow.base_damage += 1.0;
                    }
                }
            }
            "kings_bow" => {
                if it.base_cooldown > 0.0 {
                    let cut = by_star(star, [0.1, 0.2, 0.5, 0.0]);
                    it.base_cooldown =
                        clamp_base_cooldown(it.base_cooldown - cut).min(it.base_cooldown);
                    let speedup = if clock.quirks.has(GameQuirk::KingsBowUsesUnscaledCooldown) {
                        1.0
                    } else {
                        clock.speedup()
                    };
                    // The timer that is already running keeps its time.
                    it.active_cooldown = clamp_active_cooldown(
                        it.base_cooldown / speedup,
                        clock.speed,
                        it.keeps_short_cooldown,
                    );
                }
                it.base_damage += by_star(star, [0.0, 0.0, 1.0, 0.0]);
            }
            "kings_shield" => {
                it.base_shield += by_star(star, [4.0, 8.0, 16.0, 16.0]);
                it.base_heal += by_star(star, [0.0, 0.0, 0.0, 16.0]);
            }
            "whetstone" if star >= 3 || it.trigger_count > 0 => {
                it.trigger_count = it.trigger_count.saturating_sub(1);
                let damage = if star >= 3 { 10.0 } else { 5.0 };
                for it in items.iter_mut().filter(|it| it.active) {
                    it.base_damage += damage;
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

/// Draconic Spear moves all of its Crit to the item it faces. Star 3 keeps its own.
/// Another Draconic Spear gets nothing and costs nothing.
pub(super) fn trigger_draconic_spear_crit(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    star: u8,
) {
    let Some(target_idx) = find_facing_item(state, owner, source_idx)
        .filter(|&idx| &*state.tower(owner).items[idx].slug != "draconic_spear")
    else {
        return;
    };
    let items = &mut state.tower_mut(owner).items;
    let crit = items[source_idx].effective_crit();
    items[target_idx].base_crit += crit * by_star(star, [1.0, 2.0, 3.0, 3.0]);
    if star < 3 {
        items[source_idx].base_crit = 0.0;
        items[source_idx].crit_bonus = 0.0;
    }
}
