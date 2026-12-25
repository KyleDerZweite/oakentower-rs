//! Items that respond to something their tower does, such as a trigger, a Crit or a heal.

use oakentower_otfr::Side;

use crate::state::{CombatItem, CombatState};
use crate::status::StatusKind;
use crate::timeline::tick::Clock;

use super::gain::{BONUS, PERMANENT, StatGain, by_star, give_random_debuffs, lasting};
use super::modifier::find_facing_item;
use super::trigger::{cut_running_cooldown, queue_item_trigger};

/// Something a tower did that its items can respond to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CombatSignal {
    /// The item at this index was cast.
    Triggered {
        source_idx: usize,
    },
    /// A friendly cast was critical. The separate roll of a projectile's impact does not count.
    Crit,
    /// An item healed the tower. Lifesteal does not count.
    Healed {
        source: u64,
    },
    /// An item ability gave Shield. Shield from a reaction does not count.
    ShieldGained,
    /// Stacks of one debuff were applied to the enemy.
    DebuffApplied {
        kind: StatusKind,
        stacks: f64,
        source: u64,
    },
    Lifestole {
        source: u64,
    },
    /// One Shock trigger hit the enemy.
    ShockTriggered,
    /// Poison damaged the enemy.
    PoisonTriggered,
}

/// Results of a reaction that the engine applies and records.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReactionOutcome {
    pub source_instance_id: u64,
    /// Damage of an orb that flies to the enemy.
    pub orb_damage: f64,
    pub shield: f64,
    pub bleed: f64,
}

/// Response of one item to one signal.
#[derive(Debug, Clone, Copy)]
struct Reaction {
    gain: StatGain,
    /// Applies `gain` only on every Nth signal.
    every: u32,
    /// Gives `gain` to all friendly items instead of the reacting one.
    to_all: bool,
    /// How often the reacting item triggers.
    casts: u32,
    /// Seconds removed from the running cooldown.
    cooldown_cut: f64,
    random_debuffs: u32,
    orb_damage: f64,
    shield: f64,
    bleed: f64,
}

const NOTHING: Reaction = Reaction {
    gain: BONUS,
    every: 1,
    to_all: false,
    casts: 0,
    cooldown_cut: 0.0,
    random_debuffs: 0,
    orb_damage: 0.0,
    shield: 0.0,
    bleed: 0.0,
};

/// Slugs that respond to a [`CombatSignal`] at star level `star`.
pub(super) fn has_reaction(slug: &str, star: u8) -> bool {
    match slug {
        "ace_of_spades" | "coldshot" | "crimson_amulet" | "diamond_axe" | "fairytale"
        | "fiery_war_axe" | "frostbound" | "glacier" | "goobert" | "hand_of_blood"
        | "healers_oath" | "razorleaf" | "redemption" | "shardfang" | "skybolt"
        | "void_stinger" | "voidspike" | "warrior_shield" | "wasps" | "winters_embrace" => true,
        "a_thousand_cuts" => star < 3,
        "venomstrike" => star >= 2,
        _ => false,
    }
}

fn reaction(
    state: &CombatState,
    owner: Side,
    idx: usize,
    signal: CombatSignal,
) -> Option<Reaction> {
    let it = &state.tower(owner).items[idx];
    if !it.active || !has_reaction(&it.slug, it.tier) {
        return None;
    }
    let star = it.tier;
    let stars = |values: [f64; 4]| by_star(star, values);
    let casts = |values: [u32; 4]| Reaction {
        casts: by_star(star, values),
        ..NOTHING
    };
    let gains = |gain: StatGain| Reaction { gain, ..NOTHING };
    // Copies of an item never trigger each other.
    let from_copy = |source: u64| {
        let mut items = state.tower(owner).items.iter();
        items.any(|other| other.instance_id == source && other.slug == it.slug)
    };
    match signal {
        CombatSignal::Triggered { source_idx } => triggered(state, owner, idx, source_idx),
        CombatSignal::Crit => Some(match it.slug.as_str() {
            "frostbound" => Reaction {
                to_all: star >= 3,
                ..gains(StatGain {
                    damage: stars([2.0, 4.0, 8.0, 8.0]),
                    ..PERMANENT
                })
            },
            "winters_embrace" => gains(StatGain {
                multicast: by_star(star, [1, 2, 2, 2]),
                damage: stars([0.0, 0.0, 0.0, 2.0]),
                permanent: star >= 2,
                ..BONUS
            }),
            _ => return None,
        }),
        CombatSignal::Healed { source } => Some(match it.slug.as_str() {
            "healers_oath" if !from_copy(source) => Reaction {
                gain: StatGain {
                    heal: stars([0.0, 0.0, 2.0, 3.0]),
                    ..lasting(star)
                },
                ..casts([1, 2, 3, 4])
            },
            "redemption" => Reaction {
                gain: StatGain {
                    damage: stars([1.0, 2.0, 4.0, 4.0]),
                    heal: stars([2.0, 4.0, 8.0, 8.0]),
                    ..PERMANENT
                },
                casts: u32::from(star >= 3 && !from_copy(source)),
                ..NOTHING
            },
            _ => return None,
        }),
        CombatSignal::ShieldGained => (it.slug == "warrior_shield").then(|| Reaction {
            orb_damage: stars([50.0, 100.0, 200.0, 400.0]),
            shield: stars([0.0, 0.0, 50.0, 200.0]),
            ..NOTHING
        }),
        CombatSignal::DebuffApplied {
            kind,
            stacks,
            source,
        } => Some(match it.slug.as_str() {
            "fiery_war_axe" if kind == StatusKind::Burn => gains(StatGain {
                damage: stacks * stars([1.0, 2.0, 1.0, 2.0]),
                bonus_damage: stacks * stars([0.0, 0.0, 0.0, 1.0]),
                permanent: star >= 2,
                ..BONUS
            }),
            "shardfang" if kind == StatusKind::Bleed && !from_copy(source) => Reaction {
                bleed: stars([0.0, 0.0, 0.0, 5.0]),
                ..casts([1, 2, 3, 4])
            },
            "void_stinger" => Reaction {
                random_debuffs: by_star(star, [0, 0, 0, 1]),
                ..gains(StatGain {
                    damage: stars([1.0, 2.0, 4.0, 5.0]),
                    ..PERMANENT
                })
            },
            "voidspike" => gains(StatGain {
                damage: stars([2.0, 4.0, 8.0, 8.0]),
                ..lasting(star)
            }),
            _ => return None,
        }),
        CombatSignal::Lifestole { source } => Some(match it.slug.as_str() {
            "crimson_amulet" if !from_copy(source) => Reaction {
                gain: StatGain {
                    max_hp: stars([0.0, 0.0, 0.0, 100.0]),
                    ..PERMANENT
                },
                ..casts([1, 2, 3, 4])
            },
            "hand_of_blood" => gains(StatGain {
                damage: stars([2.0, 4.0, 8.0, 12.0]),
                max_hp: stars([0.0, 0.0, 0.0, 50.0]),
                ..PERMANENT
            }),
            _ => return None,
        }),
        CombatSignal::ShockTriggered => (it.slug == "skybolt").then(|| casts([1, 2, 3, 6])),
        CombatSignal::PoisonTriggered => (it.slug == "venomstrike").then(|| {
            gains(StatGain {
                poison: stars([0.0, 0.0, 1.0, 3.0]),
                ..PERMANENT
            })
        }),
    }
}

/// Response of the item at `idx` to a cast of the item at `source_idx`.
fn triggered(state: &CombatState, owner: Side, idx: usize, source_idx: usize) -> Option<Reaction> {
    let items = &state.tower(owner).items;
    let (it, source): (&CombatItem, &CombatItem) = (&items[idx], &items[source_idx]);
    let star = it.tier;
    let other = it.slug != source.slug;
    let stars = |values: [f64; 4]| by_star(star, values);
    let casts = |values: [u32; 4]| Reaction {
        casts: by_star(star, values),
        ..NOTHING
    };
    let damage = |values: [f64; 4], gain: StatGain| StatGain {
        damage: by_star(star, values),
        ..gain
    };
    Some(match it.slug.as_str() {
        "a_thousand_cuts" if other && source.has_tag("Sword") => casts([1, 2, 4, 0]),
        "ace_of_spades" if other && source.has_tag("Card") => Reaction {
            gain: damage([0.0, 0.0, 0.0, 1.0], PERMANENT),
            ..casts([1, 2, 3, 3])
        },
        "coldshot" if other && source.in_pack("Frosty") => Reaction {
            gain: damage([0.0, 0.0, 0.0, 5.0], BONUS),
            ..casts([1, 2, 4, 5])
        },
        "diamond_axe" if find_facing_item(state, owner, idx) == Some(source_idx) => Reaction {
            every: by_star(star, [7, 7, 7, 1]),
            gain: StatGain {
                bleed: stars([2.0, 4.0, 6.0, 1.0]),
                shock: stars([2.0, 4.0, 6.0, 1.0]),
                ..lasting(star)
            },
            ..NOTHING
        },
        "fairytale" if other && source.has_tag("Spell") => Reaction {
            // Stars 1 and 2 gain Heal from their own triggers. See `self_gain`.
            gain: StatGain {
                heal: stars([0.0, 0.0, 0.0, 2.0]),
                ..PERMANENT
            },
            ..casts([1, 1, 1, 1])
        },
        "glacier" if source.in_pack("Frosty") => Reaction {
            gain: StatGain {
                crit: stars([2.0, 4.0, 8.0, 16.0]),
                ..damage([0.0, 0.0, 5.0, 10.0], PERMANENT)
            },
            ..NOTHING
        },
        "goobert" if find_facing_item(state, owner, idx) == Some(source_idx) => Reaction {
            gain: StatGain {
                shield: stars([0.0, 0.0, 0.0, 2.0]),
                ..PERMANENT
            },
            ..casts([1, 2, 3, 4])
        },
        "razorleaf" if other && source.in_pack("Elven") => Reaction {
            cooldown_cut: stars([1.0, 2.0, 0.0, 0.0]),
            gain: damage([0.0, 0.0, 1.0, 1.0], lasting(star)),
            ..casts([0, 0, 1, 1])
        },
        "wasps" if other && source.has_tag("Spell") => Reaction {
            gain: damage([2.0, 4.0, 8.0, 8.0], PERMANENT),
            ..casts([0, 0, 0, 1])
        },
        _ => return None,
    })
}

/// Lets every item of `owner` respond to `signal`. Reactions do not raise further signals here.
pub fn apply_reactions(
    state: &mut CombatState,
    owner: Side,
    signal: CombatSignal,
) -> Vec<ReactionOutcome> {
    let mut outcomes = Vec::new();
    if !state.in_combat {
        return outcomes;
    }
    let clock: Clock = state.clock;
    for idx in 0..state.tower(owner).items.len() {
        let Some(reaction) = reaction(state, owner, idx, signal) else {
            continue;
        };
        let it = &mut state.tower_mut(owner).items[idx];
        let source_instance_id = it.instance_id;
        let mut gain_now = true;
        if reaction.every > 1 {
            it.trigger_count += 1;
            gain_now = it.trigger_count.is_multiple_of(reaction.every);
        }
        if reaction.cooldown_cut > 0.0 {
            cut_running_cooldown(it, reaction.cooldown_cut, clock);
        }
        if gain_now {
            if reaction.to_all {
                for it in &mut state.tower_mut(owner).items {
                    if it.active {
                        reaction.gain.give(it);
                    }
                }
            } else {
                reaction.gain.give(&mut state.tower_mut(owner).items[idx]);
            }
            reaction.gain.give_tower(state, owner);
        }
        give_random_debuffs(state, owner, idx, reaction.random_debuffs);
        if reaction.casts > 0 {
            queue_item_trigger(state, owner, idx, reaction.casts);
        }
        if reaction.orb_damage > 0.0 || reaction.shield > 0.0 || reaction.bleed > 0.0 {
            outcomes.push(ReactionOutcome {
                source_instance_id,
                orb_damage: reaction.orb_damage,
                shield: reaction.shield,
                bleed: reaction.bleed,
            });
        }
    }
    outcomes
}
