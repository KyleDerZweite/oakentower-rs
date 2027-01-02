//! Start-of-Combat item effects.

use oakentower_records::Side;

use crate::mechanics::cooldown::{
    SHORT_COOLDOWN, clamp_base_cooldown, restart_cooldown_timer, shorten_cooldown_timer,
};
use crate::mechanics::critical::{opening_growth_multiplier, sapphire_crit_multiplier};
use crate::quirks::GameQuirk;
use crate::state::{CombatItem, CombatState};
use crate::timeline::tick::Clock;

use super::gain::{by_star, give_random_debuffs};
use super::modifier::find_facing_item;
use super::{transform, trigger, type_buffs};

/// Tower-level results of one Start-of-Combat execution. The engine applies and records these.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StartOfCombatOutcome {
    pub damage: f64,
    pub shield: f64,
    pub bleed: f64,
    pub poison: f64,
}

/// Returns `true` when `slug` has a simulated Start-of-Combat effect at star level `star`.
pub fn has_start_of_combat_effect(slug: &str, star: u8) -> bool {
    match slug {
        "astral_hammer" | "astralis" | "bat_wing" | "black_rose" | "cursed_shield"
        | "cursed_tiara" | "dark_orb" | "decay" | "dusk_shield" | "eclipse" | "emerald_sword"
        | "high_blade" | "marrow" | "midas_goblet" | "molten_core" | "moonveil" | "nightfall"
        | "nightquill" | "outdoor_knife" | "refined_bow" | "soulsplitter" | "spikey_mace"
        | "talon" | "the_pyramid" | "tome_of_blades" | "trident" | "twilights_edge" | "war_bow"
        | "wild_magic" => true,
        "chopper" | "rainbow_rod" => star < 3,
        "molten_bow" => star == 2,
        "butterflies" | "doom_guide" | "harbinger" | "moonstone" | "noble_spear"
        | "refined_spear" | "regular_bow" | "snowflakes" | "solaris" | "sturdy_shield"
        | "topaz_spear" => star >= 2,
        "a_thousand_cuts" | "bulwark" | "kingslayer" | "stormguard" => star >= 3,
        _ => false,
    }
}

/// Returns `true` for abilities worded "Start of Combat and On Trigger".
pub fn repeats_on_trigger(slug: &str, star: u8) -> bool {
    star >= 3
        && matches!(
            slug,
            "noble_spear" | "refined_spear" | "stormguard" | "sturdy_shield"
        )
}

/// Extra frames before an item's own Start of Combat. Nightquill repeats what the others did.
pub fn start_of_combat_delay(slug: &str, clock: Clock) -> f64 {
    if slug != "nightquill" {
        return 0.0;
    }
    let speedup = if clock.quirks.has(GameQuirk::NightquillDelayIgnores2x) {
        1.0
    } else {
        clock.speedup()
    };
    clock.timer_frames(0.1 * clock.rate() / speedup)
}

/// Rounds of Start-of-Combat effects that one Nightquill execution adds.
pub fn nightquill_rounds(star: u8) -> u32 {
    by_star(star, [1, 2, 3, 6])
}

/// Shield of an upgraded Dusk Shield.
pub(super) fn max_hp_share(state: &CombatState, owner: Side) -> f64 {
    (state.tower(owner).max_hp * 0.2).round()
}

/// Rounds of Start-of-Combat effects triggered by one Dark Necklace activation.
pub fn dark_necklace_rounds(star: u8) -> u32 {
    by_star(star, [1, 2, 3, 4])
}

/// Applies `change` to every active friendly item accepted by `filter`.
fn each_item(
    state: &mut CombatState,
    owner: Side,
    filter: impl Fn(&CombatItem) -> bool,
    change: impl Fn(&mut CombatItem),
) {
    for it in &mut state.tower_mut(owner).items {
        if it.active && filter(it) {
            change(it);
        }
    }
}

fn count_items(state: &CombatState, owner: Side, filter: impl Fn(&CombatItem) -> bool) -> u32 {
    state
        .tower(owner)
        .items
        .iter()
        .filter(|it| it.active && filter(it))
        .count() as u32
}

fn unique_bows(state: &CombatState, owner: Side) -> u32 {
    let mut slugs: Vec<&str> = state
        .tower(owner)
        .items
        .iter()
        .filter(|it| it.active && it.has_bow_tag)
        .map(|it| &*it.slug)
        .collect();
    slugs.sort_unstable();
    slugs.dedup();
    slugs.len() as u32
}

/// Runs the Start-of-Combat effect of one item once.
///
/// "Bonus" stats last for the fight. "Permanent" stats change the base stats.
pub fn apply_start_of_combat_effect(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
) -> StartOfCombatOutcome {
    let mut outcome = StartOfCombatOutcome::default();
    let (slug, star) = {
        let it = &state.tower(owner).items[source_idx];
        if !it.active || !has_start_of_combat_effect(&it.slug, it.tier) {
            return outcome;
        }
        (it.slug.clone(), it.tier)
    };
    let clock = state.clock;
    let in_combat = state.in_combat;

    match &*slug {
        "a_thousand_cuts" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            it.base_damage += 10.0;
            it.cast_queue.queue_endless(in_combat);
        }
        "astral_hammer" => {
            let maces = count_items(state, owner, |it| it.has_tag("Mace"));
            let it = &mut state.tower_mut(owner).items[source_idx];
            let enough = maces >= 4;
            if enough || star == 2 {
                // Every repeat starts the short cooldown again. At star 3 only the running one is
                // short, the normal minimum applies from the next one on.
                it.keeps_short_cooldown |= star == 1 || star == 2;
                it.active_cooldown = if star == 0 { 1.0 } else { SHORT_COOLDOWN } / clock.speedup();
                it.cooldown_timer = it
                    .cooldown_timer
                    .map(|_| restart_cooldown_timer(it.active_cooldown, clock));
            }
            match star {
                2 => it.base_damage += 3.0 * f64::from(maces),
                3.. => {
                    it.base_damage += 50.0;
                    it.cast_queue.queue_endless(in_combat);
                }
                _ => {}
            }
        }
        "astralis" | "moonveil" => {
            let casts = by_star(star, [1, 2, 4, 4]);
            let targets = |it: &CombatItem| {
                if &*slug == "astralis" {
                    it.has_tag("Sword")
                } else {
                    it.in_pack("Moon")
                }
            };
            each_item(state, owner, targets, |it| {
                if star >= 3 {
                    it.base_multicast = it.base_multicast.saturating_add(casts);
                } else {
                    it.multicast_bonus = it.multicast_bonus.saturating_add(casts);
                }
            });
        }
        "bat_wing" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 3 {
                it.base_damage += f64::from(it.bonus_multicast());
            } else {
                it.base_multicast = it
                    .base_multicast
                    .saturating_add(by_star(star, [3, 6, 12, 0]));
                it.base_damage += by_star(star, [0.0, 0.0, 25.0, 0.0]);
            }
        }
        "black_rose" => {
            let crit = by_star(star, [100.0, 200.0, 400.0, 400.0]);
            let damage = by_star(star, [20.0, 40.0, 80.0, 80.0]);
            each_item(
                state,
                owner,
                |it| it.has_tag("Sword"),
                |it| {
                    if star >= 3 {
                        it.base_crit += crit;
                        it.base_damage += damage;
                    } else {
                        it.crit_bonus += crit;
                        it.damage_bonus += damage;
                    }
                },
            );
        }
        "bulwark" => trigger::queue_item_trigger(state, owner, source_idx, 3),
        "butterflies" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 3 {
                it.base_multicast = it.base_multicast.saturating_add(3);
            } else {
                it.multicast_bonus = it.multicast_bonus.saturating_add(2);
            }
        }
        "chopper" => {
            let damage = by_star(star, [4.0, 8.0, 16.0, 16.0]);
            let crit = by_star(star, [0.0, 0.0, 10.0, 10.0]);
            trigger::give_axes(state, owner, damage, crit);
        }
        "cursed_shield" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 3 {
                it.base_shield += f64::from(it.bonus_multicast());
            } else {
                it.base_multicast = it
                    .base_multicast
                    .saturating_add(by_star(star, [4, 8, 16, 0]));
                it.base_shield += by_star(star, [0.0, 0.0, 30.0, 0.0]);
            }
        }
        "cursed_tiara" => {
            let casts = by_star(star, [5, 10, 15, 15]);
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 3 {
                it.base_multicast = it.base_multicast.saturating_add(casts);
            } else {
                it.multicast_bonus = it.multicast_bonus.saturating_add(casts);
            }
        }
        "dark_orb" => {
            let targets: Vec<usize> = state
                .tower(owner)
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| {
                    it.active && it.in_pack("Dark") && (star >= 3 || &*it.slug != "dark_necklace")
                })
                .map(|(i, _)| i)
                .collect();
            for idx in targets {
                trigger::queue_item_trigger(state, owner, idx, by_star(star, [1, 2, 3, 4]));
            }
        }
        "decay" => {
            outcome.damage = by_star(star, [300.0, 600.0, 1000.0, 2000.0]);
            outcome.poison = by_star(star, [0.0, 0.0, 100.0, 200.0]);
        }
        "doom_guide" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 3 {
                it.base_burn += 500.0;
            } else {
                it.burn_bonus += 500.0;
            }
        }
        "dusk_shield" => {
            outcome.shield = match star {
                0 => 100.0,
                1 => 200.0,
                _ if clock.quirks.has(GameQuirk::DuskShieldOpeningAdds100) => {
                    100.0 + max_hp_share(state, owner)
                }
                _ => max_hp_share(state, owner),
            };
        }
        "eclipse" => {
            if star >= 3 {
                each_item(
                    state,
                    owner,
                    |it| it.in_pack("Dark"),
                    |it| it.base_damage += 30.0,
                );
            } else {
                let dark = f64::from(count_items(state, owner, |it| it.in_pack("Dark")));
                state.tower_mut(owner).items[source_idx].base_damage +=
                    by_star(star, [4.0, 8.0, 16.0, 0.0]) * dark;
            }
        }
        "emerald_sword" => {
            let bleed = by_star(star, [1.0, 2.0, 4.0, 4.0]);
            each_item(
                state,
                owner,
                |it| it.in_pack("Crystal"),
                |it| {
                    if star >= 3 {
                        it.base_bleed += bleed;
                    } else {
                        it.bleed_bonus += bleed;
                    }
                },
            );
        }
        "harbinger" => {
            trigger::queue_item_trigger(state, owner, source_idx, by_star(star, [0, 0, 1, 2]));
        }
        "high_blade" => {
            let moon = f64::from(count_items(state, owner, |it| it.in_pack("Moon")));
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 2 {
                it.base_damage += by_star(star, [0.0, 0.0, 5.0, 10.0]) * moon;
            } else {
                let seconds = by_star(star, [0.2, 0.4, 0.0, 0.0]) * moon;
                let speedup = if clock.quirks.has(GameQuirk::HighBladeIgnores2x) {
                    1.0
                } else {
                    clock.speedup()
                };
                trigger::reduce_permanent_cooldown(it, seconds, speedup, clock);
            }
        }
        "kingslayer" => {
            let crit = state.tower(owner).items[source_idx].effective_crit();
            let roll = state.rng.opening_crit(crit);
            let mult = if roll >= crit {
                1.0
            } else if clock.quirks.has(GameQuirk::KingslayerOpeningMultiplier) {
                opening_growth_multiplier(state.tower(owner).active_sapphire_stars())
            } else {
                sapphire_crit_multiplier(state.tower(owner).active_sapphire_stars())
            };
            let dragons = f64::from(count_items(state, owner, |it| it.in_pack("Dragon")));
            state.tower_mut(owner).items[source_idx].base_damage += 4.0 * dragons * mult;
        }
        "marrow" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            let steps = (it.effective_crit() / 50.0).floor().max(0.0);
            let star_2_casts = if clock.quirks.has(GameQuirk::MarrowStar2Gives3) {
                3
            } else {
                2
            };
            let casts = steps as u32 * by_star(star, [1, 2, star_2_casts, 3]);
            if star >= 3 {
                it.base_multicast = it.base_multicast.saturating_add(casts);
                it.base_damage += 2.0 * steps;
            } else {
                it.multicast_bonus = it.multicast_bonus.saturating_add(casts);
                it.damage_bonus += by_star(star, [0.0, 0.0, 2.0, 0.0]) * steps;
            }
        }
        "midas_goblet" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            // Nothing without a known price.
            it.base_damage += it
                .profile
                .buy_price
                .map_or(0.0, |price| (price / 2.0).ceil());
        }
        "molten_bow" => state.tower_mut(owner).items[source_idx].base_burn += 2.0,
        "molten_core" => {
            let burn = by_star(star, [10.0, 20.0, 40.0, 40.0]);
            each_item(
                state,
                owner,
                |it| it.has_tag("Sword"),
                |it| {
                    if star >= 3 {
                        it.base_burn += burn;
                    } else {
                        it.burn_bonus += burn;
                    }
                },
            );
        }
        "moonstone" => {
            let moon = f64::from(count_items(state, owner, |it| it.in_pack("Moon")));
            state.tower_mut(owner).items[source_idx].base_damage +=
                by_star(star, [0.0, 0.0, 2.0, 4.0]) * moon;
        }
        "nightfall" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            it.base_damage += by_star(star, [25.0, 50.0, 75.0, 150.0]);
            it.base_crit += by_star(star, [15.0, 30.0, 45.0, 0.0]);
            if star >= 3 {
                it.base_multicast = it.base_multicast.saturating_add(1);
            }
        }
        "noble_spear" => state.tower_mut(owner).items[source_idx].base_damage += 50.0,
        "outdoor_knife" => {
            let storm = f64::from(count_items(state, owner, |it| it.in_pack("Storm")));
            let damage = by_star(star, [3.0, 6.0, 9.0, 15.0]) * storm;
            let crit = by_star(star, [0.0, 0.0, 6.0, 15.0]) * storm;
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 3 {
                it.base_damage += damage;
                it.base_crit += crit;
            } else {
                it.damage_bonus += damage;
                it.crit_bonus += crit;
            }
        }
        "rainbow_rod" => type_buffs::trigger_rainbow_rod(state, owner, source_idx),
        "refined_bow" => {
            let others = count_items(state, owner, |it| {
                it.in_pack("Elven") && &*it.slug != "refined_bow"
            });
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star >= 3 {
                it.cast_queue.queue_endless(in_combat);
            } else {
                it.multicast_bonus = it
                    .multicast_bonus
                    .saturating_add(by_star(star, [1, 2, 4, 0]) * others);
            }
        }
        "refined_spear" => state.tower_mut(owner).items[source_idx].base_damage += 12.0,
        "regular_bow" => {
            let alone = count_items(state, owner, |_| true) == 1;
            let it = &mut state.tower_mut(owner).items[source_idx];
            if star == 2 {
                it.base_damage += 3.0;
            } else if alone {
                it.base_damage += 10.0;
                it.base_multicast = it.base_multicast.saturating_add(3);
            }
        }
        "snowflakes" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            if clock.quirks.has(GameQuirk::SnowflakesCountDouble2x) {
                it.base_cooldown = clamp_base_cooldown(it.base_cooldown - 0.2);
                it.active_cooldown -= 0.2 * clock.speedup();
                // The first cooldown is only shorter if the later ones stay above 1 s.
                if it.active_cooldown > 1.0
                    && let Some(rem) = it.cooldown_timer.as_mut()
                {
                    *rem = shorten_cooldown_timer(*rem, 0.2 * clock.rate(), clock);
                }
            } else {
                trigger::reduce_permanent_cooldown(it, 0.2, clock.speedup(), clock);
            }
        }
        "solaris" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            it.base_multicast = it
                .base_multicast
                .saturating_add(by_star(star, [0, 0, 1, 2]));
            it.base_heal += by_star(star, [0.0, 0.0, 10.0, 20.0]);
        }
        "soulsplitter" => {
            let it = &mut state.tower_mut(owner).items[source_idx];
            let debuffs = [
                it.effective_bleed(),
                it.effective_burn(),
                it.effective_poison(),
                it.effective_shock(),
            ]
            .into_iter()
            .filter(|stacks| *stacks > 0.0)
            .count() as u32;
            let casts = by_star(star, [1, 2, 4, 4]) * debuffs;
            let damage = by_star(star, [0.0, 0.0, 5.0, 15.0]) * f64::from(debuffs);
            if star >= 3 {
                it.base_multicast = it.base_multicast.saturating_add(casts);
                it.base_damage += damage;
            } else {
                it.multicast_bonus = it.multicast_bonus.saturating_add(casts);
                it.damage_bonus += damage;
            }
        }
        "spikey_mace" => {
            let maces = f64::from(count_items(state, owner, |it| it.has_tag("Mace")));
            let it = &mut state.tower_mut(owner).items[source_idx];
            it.base_damage += by_star(star, [5.0, 10.0, 15.0, 20.0]) * maces;
            it.base_crit += by_star(star, [0.0, 0.0, 3.0, 6.0]) * maces;
        }
        "stormguard" => trigger::raise_shock_damage(state, owner, 20.0),
        "sturdy_shield" => state.tower_mut(owner).items[source_idx].base_shield += 10.0,
        "talon" => {
            let crit = by_star(star, [10.0, 20.0, 40.0, 100.0]);
            let damage = by_star(star, [0.0, 0.0, 0.0, 5.0]);
            each_item(
                state,
                owner,
                |_| true,
                |it| {
                    it.base_crit += crit;
                    it.base_damage += damage;
                },
            );
        }
        "the_pyramid" => {
            if let Some(target_idx) = find_facing_item(state, owner, source_idx) {
                give_random_debuffs(state, owner, target_idx, by_star(star, [1, 2, 4, 8]));
            }
        }
        "tome_of_blades" => {
            let armed = count_items(state, owner, |it| it.has_dagger_tag) >= 3;
            if armed {
                let it = &mut state.tower_mut(owner).items[source_idx];
                if star >= 3 {
                    it.cast_queue.queue_endless(in_combat);
                } else {
                    it.multicast_bonus = it
                        .multicast_bonus
                        .saturating_add(by_star(star, [4, 8, 16, 0]));
                }
            }
        }
        "topaz_spear" => outcome.bleed = by_star(star, [0.0, 0.0, 20.0, 40.0]),
        "trident" => outcome.bleed = by_star(star, [5.0, 10.0, 20.0, 40.0]),
        "twilights_edge" => {
            state.tower_mut(owner).items[source_idx].base_damage +=
                by_star(star, [7.0, 14.0, 28.0, 100.0]);
        }
        "war_bow" => {
            let bows = unique_bows(state, owner);
            let it = &mut state.tower_mut(owner).items[source_idx];
            it.base_damage += by_star(star, [2.0, 4.0, 4.0, 8.0]) * f64::from(bows);
            it.base_crit += by_star(star, [0.0, 0.0, 4.0, 8.0]) * f64::from(bows);
            it.base_multicast = it
                .base_multicast
                .saturating_add(by_star(star, [0, 0, 0, 8]) * bows);
        }
        "wild_magic" => transform::transform_faced_item(state, owner, source_idx),
        _ => {}
    }
    outcome
}
