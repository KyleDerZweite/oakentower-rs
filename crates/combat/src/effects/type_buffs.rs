//! Type-specific buffs of Frog Idol and Rainbow Rod.

use oakentower_records::Side;

use crate::state::CombatState;

use super::gain::{by_star, give_random_debuffs};
use super::trigger::give_random_types;

/// Thematic Types in the order in which an item gets their buffs.
const BUFF_ORDER: [&str; 14] = [
    "Arcane", "Witch", "Elven", "Storm", "Crystal", "Vampire", "Holy", "Fairy", "Dark", "Goblin",
    "Dragon", "Frosty", "Moon", "Flame",
];

/// Gives an item the buff of every Type it has, once.
///
/// Only the Lifesteal of Vampire and the Multicast of Moon end with the fight.
fn give_type_buffs(state: &mut CombatState, owner: Side, idx: usize) {
    for theme in BUFF_ORDER {
        let it = &mut state.tower_mut(owner).items[idx];
        if !it.in_pack(theme) {
            continue;
        }
        match theme {
            "Arcane" | "Witch" => give_random_debuffs(state, owner, idx, 1),
            "Elven" => it.base_poison += 1.0,
            "Storm" => it.base_shock += 1.0,
            "Crystal" => it.base_bleed += 1.0,
            "Vampire" => {
                it.lifesteal = it.lifesteal.max(1.0);
                it.base_damage += 1.0;
            }
            "Holy" => it.base_heal += 5.0,
            "Fairy" => it.base_heal += 2.0,
            "Dark" | "Goblin" => it.base_damage += 8.0,
            "Dragon" => {
                it.base_crit += 5.0;
                it.base_damage += 3.0;
            }
            "Frosty" => it.base_crit += 12.0,
            "Moon" => it.multicast_bonus = it.multicast_bonus.saturating_add(1),
            "Flame" => it.base_burn += 1.0,
            _ => {}
        }
    }
}

/// Frog Idol gives friendly Fairy items their buffs. Star 3 reaches all friendly items.
pub(super) fn trigger_frog_idol(state: &mut CombatState, owner: Side, star: u8) {
    for idx in 0..state.tower(owner).items.len() {
        let it = &state.tower(owner).items[idx];
        if !it.active || (star < 3 && !it.in_pack("Fairy")) {
            continue;
        }
        for _ in 0..by_star(star, [1, 2, 3, 5]) {
            give_type_buffs(state, owner, idx);
        }
    }
}

/// Rainbow Rod gives itself two new Types, then its buffs.
pub(super) fn trigger_rainbow_rod(state: &mut CombatState, owner: Side, idx: usize) {
    let star = state.tower(owner).items[idx].tier;
    give_random_types(state, owner, idx, 2);
    for _ in 0..by_star(star, [0, 1, 2, 1]) {
        give_type_buffs(state, owner, idx);
    }
}
