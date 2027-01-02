//! Items that strengthen themselves on every trigger.

use oakentower_records::Side;

use crate::mechanics::critical::scale_crit_value;
use crate::quirks::GameQuirk;
use crate::state::{CombatItem, CombatState};

use super::gain::{BONUS, PERMANENT, StatGain, by_star, lasting};
use super::gift::count_unique;
use super::modifier::{find_adjacent_items, has_only_unique_types};

/// Stats an item gives itself after a cast.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SelfGain {
    /// Casts per fight that grant the gain. `None` means every cast.
    first_casts: Option<u32>,
    /// Applies the gain only on every Nth cast.
    every: u32,
    stats: StatGain,
}

fn self_gain(slug: &str, star: u8) -> Option<SelfGain> {
    let stars = |values: [f64; 4]| by_star(star, values);
    let lasting = lasting(star);
    let first_casts = match slug {
        "petal_staff" if star < 3 => Some(2),
        "ruby_knife" => Some(1),
        _ => None,
    };
    let every = match slug {
        "brass_shield" if star < 3 => 3,
        "fairytale" => 2,
        "morning_star" if star < 2 => 2,
        _ => 1,
    };
    let stats = match slug {
        "air_blast" => StatGain {
            damage: stars([2.0, 4.0, 8.0, 15.0]),
            ..lasting
        },
        "arson_bomb" if star >= 3 => StatGain {
            burn: 20.0,
            ..PERMANENT
        },
        "bio_bomb" if star >= 3 => StatGain {
            poison: 20.0,
            ..PERMANENT
        },
        "bone_club" if star >= 2 => StatGain {
            damage: stars([0.0, 0.0, 3.0, 6.0]),
            ..PERMANENT
        },
        "bulwark" => StatGain {
            shield: stars([1.0, 2.0, 4.0, 8.0]),
            ..PERMANENT
        },
        "crescentshot" if star >= 2 => StatGain {
            damage: stars([0.0, 0.0, 1.0, 2.0]),
            ..lasting
        },
        "fire_mace" if star >= 2 => StatGain {
            burn: stars([0.0, 0.0, 3.0, 6.0]),
            ..PERMANENT
        },
        "healing_word" => StatGain {
            heal: stars([3.0, 6.0, 12.0, 12.0]),
            ..lasting
        },
        "heavy_bomb" if star >= 3 => StatGain {
            damage: 150.0,
            ..PERMANENT
        },
        "hunters_tome" => StatGain {
            damage: stars([1.0, 2.0, 3.0, 6.0]),
            crit: stars([0.0, 0.0, 5.0, 10.0]),
            ..PERMANENT
        },
        "ice_spear" => StatGain {
            damage: stars([0.0, 0.0, 4.0, 8.0]),
            crit: stars([2.0, 4.0, 8.0, 16.0]),
            ..PERMANENT
        },
        "molten_bow" if star >= 3 => StatGain {
            burn: 1.0,
            ..PERMANENT
        },
        "petal_staff" => StatGain {
            poison: stars([1.0, 2.0, 4.0, 5.0]),
            ..PERMANENT
        },
        "ruby_knife" if star >= 2 => StatGain {
            bleed: stars([0.0, 0.0, 3.0, 6.0]),
            ..PERMANENT
        },
        "poison_dagger" if star >= 1 => StatGain {
            poison: stars([0.0, 1.0, 1.0, 3.0]),
            ..if star >= 2 { PERMANENT } else { BONUS }
        },
        "rusty_cleaver" => StatGain {
            damage: stars([3.0, 6.0, 12.0, 6.0]),
            ..lasting
        },
        "stormguard" if star < 3 => StatGain {
            shock_damage: stars([2.0, 4.0, 8.0, 0.0]),
            ..PERMANENT
        },
        "stormpike" => StatGain {
            shock: stars([1.0, 2.0, 3.0, 4.0]),
            shock_damage: stars([0.0, 0.0, 5.0, 20.0]),
            ..PERMANENT
        },
        "wildfire" if star >= 2 => StatGain {
            burn: stars([0.0, 0.0, 1.0, 2.0]),
            ..PERMANENT
        },
        // Stars 0 and 1 scale with the number of Poison items. See `apply_self_gain`.
        "venom_ring" => StatGain {
            poison: stars([1.0, 2.0, 16.0, 20.0]),
            ..PERMANENT
        },
        "amethyst_bow" if star >= 3 => StatGain {
            bleed: 1.0,
            ..BONUS
        },
        "brass_shield" => StatGain {
            gold: stars([2.0, 4.0, 4.0, 4.0]),
            ..PERMANENT
        },
        // Max HP and Gold are multiplied by a Crit. See `apply_self_gain`.
        "dragon_orb" => StatGain {
            max_hp: stars([50.0, 100.0, 200.0, 400.0]),
            gold: stars([0.0, 0.0, 0.0, 8.0]),
            ..PERMANENT
        },
        "fairytale" if matches!(star, 1 | 2) => StatGain {
            heal: stars([0.0, 1.0, 2.0, 0.0]),
            ..BONUS
        },
        "hoard" => StatGain {
            gold: stars([2.0, 4.0, 8.0, 16.0]),
            ..PERMANENT
        },
        // Only while touching the other card. See `apply_self_gain`.
        "jack_of_clubs" => StatGain {
            damage: stars([1.0, 2.0, 4.0, 5.0]),
            crit: stars([0.0, 0.0, 0.0, 5.0]),
            ..PERMANENT
        },
        "queen_of_hearts" => StatGain {
            heal: stars([2.0, 4.0, 8.0, 16.0]),
            max_hp: stars([0.0, 0.0, 0.0, 100.0]),
            ..PERMANENT
        },
        // Per Dragon item and multiplied by a Crit. See `apply_self_gain`.
        "kingslayer" => StatGain {
            damage: stars([1.0, 2.0, 3.0, 4.0]),
            ..PERMANENT
        },
        "lightblade" if star >= 2 => StatGain {
            max_hp: stars([0.0, 0.0, 200.0, 400.0]),
            ..PERMANENT
        },
        "morning_star" => StatGain {
            shock_damage: stars([2.0, 4.0, 4.0, 10.0]),
            ..PERMANENT
        },
        // Below star 3 only with unique item Types. See `apply_self_gain`.
        "mythic_rod" => StatGain {
            damage: stars([5.0, 10.0, 15.0, 30.0]),
            crit: stars([0.0, 0.0, 0.0, 5.0]),
            ..PERMANENT
        },
        "paladins_hammer" if star >= 3 => StatGain {
            heal: 5.0,
            ..PERMANENT
        },
        // Per adjacent Common item. See `apply_self_gain`.
        "pan" => StatGain {
            damage: stars([4.0, 8.0, 16.0, 32.0]),
            ..PERMANENT
        },
        // Per unique Card. See `apply_self_gain`.
        "two_of_diamonds" => StatGain {
            shield: stars([1.0, 2.0, 4.0, 2.0]),
            ..lasting
        },
        _ => return None,
    };
    Some(SelfGain {
        first_casts,
        every,
        stats,
    })
}

/// Returns `true` when `slug` strengthens itself on trigger at star level `star`.
pub fn has_self_gain(slug: &str, star: u8) -> bool {
    self_gain(slug, star).is_some()
}

/// Applies the gain of the cast that just resolved. The cast itself used the old stats.
///
/// `crit_mult` is the cast's Crit multiplier, or `1.0` without a Crit.
pub(super) fn apply_self_gain(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    crit_mult: f64,
) {
    let source = &state.tower(owner).items[source_idx];
    let (star, slot) = (source.tier, source.slot_index);
    let Some(SelfGain {
        first_casts,
        every,
        mut stats,
    }) = self_gain(&source.slug, star)
    else {
        return;
    };
    if &*source.slug == "queen_of_hearts"
        && star >= 3
        && !state.clock.quirks.has(GameQuirk::QueenOfHeartsStar3Gains16)
    {
        stats.heal = 8.0;
    }
    let items = &state.tower(owner).items;
    let count = |filter: &dyn Fn(&CombatItem) -> bool| {
        items.iter().filter(|it| it.active && filter(it)).count() as f64
    };
    let adjacent = |filter: &dyn Fn(&CombatItem) -> bool| {
        find_adjacent_items(state, owner, slot)
            .into_iter()
            .filter(|&i| filter(&items[i]))
            .count() as f64
    };
    let factor = match &*source.slug {
        "dragon_orb" | "hoard" => crit_mult,
        "jack_of_clubs" => adjacent(&|it| &*it.slug == "queen_of_hearts").min(1.0),
        "kingslayer" => count(&|it| it.in_pack("Dragon")) * crit_mult,
        "mythic_rod" if star < 3 => f64::from(u8::from(has_only_unique_types(state, owner))),
        "pan" => adjacent(&|it| it.profile.rarity == "Common"),
        "queen_of_hearts" => adjacent(&|it| &*it.slug == "jack_of_clubs").min(1.0),
        "two_of_diamonds" => count_unique(state, owner, |it| it.has_tag("Card")) as f64,
        "venom_ring" if star < 2 => count(&|it| it.effective_poison() > 0.0),
        _ => 1.0,
    };
    let gain = stats.map(|v| scale_crit_value(v, factor));

    let it = &mut state.tower_mut(owner).items[source_idx];
    if let Some(limit) = first_casts {
        if it.trigger_count >= limit {
            return;
        }
        it.trigger_count += 1;
    }
    if every > 1 {
        it.trigger_count += 1;
        if !it.trigger_count.is_multiple_of(every) {
            return;
        }
    }
    gain.give(it);
    gain.give_tower(state, owner);
}
