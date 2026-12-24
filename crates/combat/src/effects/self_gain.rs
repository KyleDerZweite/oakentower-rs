//! Items that strengthen themselves on every trigger.

use oakentower_otfr::Side;

use crate::state::CombatState;

/// Stats gained by an item after each of its casts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct SelfGain {
    /// `true` changes base stats, `false` lasts for the fight.
    permanent: bool,
    /// Casts per fight that grant the gain. `None` means every cast.
    first_casts: Option<u32>,
    damage: f64,
    crit: f64,
    shield: f64,
    heal: f64,
    bleed: f64,
    burn: f64,
    poison: f64,
    shock: f64,
    shock_damage: f64,
}

const BONUS: SelfGain = SelfGain {
    permanent: false,
    first_casts: None,
    damage: 0.0,
    crit: 0.0,
    shield: 0.0,
    heal: 0.0,
    bleed: 0.0,
    burn: 0.0,
    poison: 0.0,
    shock: 0.0,
    shock_damage: 0.0,
};
const PERMANENT: SelfGain = SelfGain {
    permanent: true,
    ..BONUS
};

fn self_gain(slug: &str, star: u8) -> Option<SelfGain> {
    let star = star.min(3);
    let by_star = |values: [f64; 4]| values[usize::from(star)];
    let lasting = if star >= 3 { PERMANENT } else { BONUS };
    let gain = match slug {
        "air_blast" => SelfGain {
            damage: by_star([2.0, 4.0, 8.0, 15.0]),
            ..lasting
        },
        "arson_bomb" if star >= 3 => SelfGain {
            burn: 20.0,
            ..PERMANENT
        },
        "bio_bomb" if star >= 3 => SelfGain {
            poison: 20.0,
            ..PERMANENT
        },
        "bone_club" if star >= 2 => SelfGain {
            damage: by_star([0.0, 0.0, 3.0, 6.0]),
            ..PERMANENT
        },
        "bulwark" => SelfGain {
            shield: by_star([1.0, 2.0, 4.0, 8.0]),
            ..PERMANENT
        },
        "crescentshot" if star >= 2 => SelfGain {
            damage: by_star([0.0, 0.0, 1.0, 2.0]),
            ..lasting
        },
        "fire_mace" if star >= 2 => SelfGain {
            burn: by_star([0.0, 0.0, 3.0, 6.0]),
            ..PERMANENT
        },
        "healing_word" => SelfGain {
            heal: by_star([3.0, 6.0, 12.0, 12.0]),
            ..lasting
        },
        "heavy_bomb" if star >= 3 => SelfGain {
            damage: 150.0,
            ..PERMANENT
        },
        "hunters_tome" => SelfGain {
            damage: by_star([1.0, 2.0, 3.0, 6.0]),
            crit: by_star([0.0, 0.0, 5.0, 10.0]),
            ..PERMANENT
        },
        "ice_spear" => SelfGain {
            damage: by_star([0.0, 0.0, 4.0, 8.0]),
            crit: by_star([2.0, 4.0, 8.0, 16.0]),
            ..PERMANENT
        },
        "molten_bow" if star >= 3 => SelfGain {
            burn: 1.0,
            ..PERMANENT
        },
        "petal_staff" if star < 3 => SelfGain {
            first_casts: Some(2),
            poison: by_star([1.0, 2.0, 4.0, 0.0]),
            ..PERMANENT
        },
        "poison_dagger" if star == 1 => SelfGain {
            poison: 1.0,
            ..BONUS
        },
        "poison_dagger" if star >= 2 => SelfGain {
            poison: by_star([0.0, 0.0, 1.0, 3.0]),
            ..PERMANENT
        },
        "ruby_knife" if star >= 2 => SelfGain {
            first_casts: Some(1),
            bleed: by_star([0.0, 0.0, 3.0, 6.0]),
            ..PERMANENT
        },
        "rusty_cleaver" => SelfGain {
            damage: by_star([3.0, 6.0, 12.0, 6.0]),
            ..lasting
        },
        "stormguard" if star < 3 => SelfGain {
            shock_damage: by_star([2.0, 4.0, 8.0, 0.0]),
            ..PERMANENT
        },
        "stormpike" => SelfGain {
            shock: by_star([1.0, 2.0, 3.0, 4.0]),
            shock_damage: by_star([0.0, 0.0, 5.0, 20.0]),
            ..PERMANENT
        },
        "wildfire" if star >= 2 => SelfGain {
            burn: by_star([0.0, 0.0, 1.0, 2.0]),
            ..PERMANENT
        },
        // Stars 0 and 1 scale with the number of Poison items. See `apply_self_gain`.
        "venom_ring" => SelfGain {
            poison: by_star([1.0, 2.0, 16.0, 20.0]),
            ..PERMANENT
        },
        _ => return None,
    };
    Some(gain)
}

/// Returns `true` when `slug` strengthens itself on trigger at star level `star`.
pub fn has_self_gain(slug: &str, star: u8) -> bool {
    self_gain(slug, star).is_some()
}

/// Applies the gain of the cast that just resolved. The cast itself used the old stats.
pub(super) fn apply_self_gain(state: &mut CombatState, owner: Side, source_idx: usize) {
    let source = &state.tower(owner).items[source_idx];
    let Some(mut gain) = self_gain(&source.slug, source.tier) else {
        return;
    };
    if source.slug == "venom_ring" && source.tier < 2 {
        gain.poison *= state
            .tower(owner)
            .items
            .iter()
            .filter(|it| it.active && it.effective_poison() > 0.0)
            .count() as f64;
    }

    let it = &mut state.tower_mut(owner).items[source_idx];
    if let Some(limit) = gain.first_casts {
        if it.trigger_count >= limit {
            return;
        }
        it.trigger_count += 1;
    }
    if gain.permanent {
        it.base_damage += gain.damage;
        it.base_crit += gain.crit;
        it.base_shield += gain.shield;
        it.base_heal += gain.heal;
        it.base_bleed += gain.bleed;
        it.base_burn += gain.burn;
        it.base_poison += gain.poison;
        it.base_shock += gain.shock;
    } else {
        it.damage_bonus += gain.damage;
        it.crit_bonus += gain.crit;
        it.shield_bonus += gain.shield;
        it.heal_bonus += gain.heal;
        it.bleed_bonus += gain.bleed;
        it.burn_bonus += gain.burn;
        it.poison_bonus += gain.poison;
        it.shock_bonus += gain.shock;
    }
    if gain.shock_damage > 0.0 {
        super::trigger::raise_shock_damage(state, owner, gain.shock_damage);
    }
}
