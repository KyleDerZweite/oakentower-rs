//! Items that respond to something their tower does, such as a trigger, a Crit or a heal.

use oakentower_records::Side;

use crate::quirks::GameQuirk;
use crate::state::{CombatItem, CombatState};
use crate::status::StatusKind;
use crate::timeline::tick::Clock;

use super::gain::{BONUS, PERMANENT, StatGain, by_star, give_random_debuffs, lasting};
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
    to_all: false,
    casts: 0,
    cooldown_cut: 0.0,
    random_debuffs: 0,
    orb_damage: 0.0,
    shield: 0.0,
    bleed: 0.0,
};

const SIGNAL_TRIGGERED: u8 = 1 << 0;
const SIGNAL_CRIT: u8 = 1 << 1;
const SIGNAL_HEALED: u8 = 1 << 2;
const SIGNAL_SHIELD_GAINED: u8 = 1 << 3;
const SIGNAL_DEBUFF_APPLIED: u8 = 1 << 4;
const SIGNAL_LIFESTOLEN: u8 = 1 << 5;
const SIGNAL_SHOCK_TRIGGERED: u8 = 1 << 6;
const SIGNAL_POISON_TRIGGERED: u8 = 1 << 7;

#[inline]
pub(crate) const fn signal_bit(signal: CombatSignal) -> u8 {
    match signal {
        CombatSignal::Triggered { .. } => SIGNAL_TRIGGERED,
        CombatSignal::Crit => SIGNAL_CRIT,
        CombatSignal::Healed { .. } => SIGNAL_HEALED,
        CombatSignal::ShieldGained => SIGNAL_SHIELD_GAINED,
        CombatSignal::DebuffApplied { .. } => SIGNAL_DEBUFF_APPLIED,
        CombatSignal::Lifestole { .. } => SIGNAL_LIFESTOLEN,
        CombatSignal::ShockTriggered => SIGNAL_SHOCK_TRIGGERED,
        CombatSignal::PoisonTriggered => SIGNAL_POISON_TRIGGERED,
    }
}

/// Signal mask for one item slug across all star levels.
pub(crate) fn item_reaction_mask(slug: &str) -> u8 {
    match slug {
        "a_thousand_cuts" | "ace_of_spades" | "coldshot" | "fairytale" | "glacier"
        | "razorleaf" | "wasps" => SIGNAL_TRIGGERED,
        "frostbound" | "winters_embrace" => SIGNAL_CRIT,
        "healers_oath" | "redemption" => SIGNAL_HEALED,
        "warrior_shield" => SIGNAL_SHIELD_GAINED,
        "fiery_war_axe" | "shardfang" | "void_stinger" | "voidspike" => SIGNAL_DEBUFF_APPLIED,
        "crimson_amulet" | "hand_of_blood" => SIGNAL_LIFESTOLEN,
        "skybolt" => SIGNAL_SHOCK_TRIGGERED,
        "venomstrike" => SIGNAL_POISON_TRIGGERED,
        _ => 0,
    }
}

/// Slugs that respond to a [`CombatSignal`] at star level `star`.
pub(super) fn has_reaction(slug: &str, star: u8) -> bool {
    match slug {
        "a_thousand_cuts" => star < 3,
        "venomstrike" => star >= 2,
        _ => item_reaction_mask(slug) != 0,
    }
}

fn reaction(
    state: &CombatState,
    owner: Side,
    idx: usize,
    signal: CombatSignal,
) -> Option<Reaction> {
    let it = &state.tower(owner).items[idx];
    if !it.active || it.reaction_mask & signal_bit(signal) == 0 {
        return None;
    }
    let star = it.tier;
    if (it.slug == "a_thousand_cuts" && star >= 3) || (it.slug == "venomstrike" && star < 2) {
        return None;
    }
    let quirks = state.clock.quirks;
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
                bonus_damage: if star >= 3 && quirks.has(GameQuirk::FieryWarAxeGainsBonusDamage) {
                    stacks
                } else {
                    0.0
                },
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

/// Stack-allocated reaction outcomes for one tower (at most 6 items).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ReactionOutcomes {
    items: [ReactionOutcome; 6],
    len: usize,
}

impl ReactionOutcomes {
    #[inline]
    pub(crate) fn as_slice(&self) -> &[ReactionOutcome] {
        &self.items[..self.len]
    }
}

/// Lets every item of `owner` respond to `signal`. Reactions do not raise further signals here.
pub fn apply_reactions(
    state: &mut CombatState,
    owner: Side,
    signal: CombatSignal,
) -> Vec<ReactionOutcome> {
    apply_reactions_inline(state, owner, signal)
        .as_slice()
        .to_vec()
}

/// Stack-allocated version of [`apply_reactions`] for the combat hot loop.
pub(crate) fn apply_reactions_inline(
    state: &mut CombatState,
    owner: Side,
    signal: CombatSignal,
) -> ReactionOutcomes {
    let mut outcomes = ReactionOutcomes::default();
    if !state.in_combat || state.tower(owner).reaction_mask & signal_bit(signal) == 0 {
        return outcomes;
    }
    let clock: Clock = state.clock;
    for idx in 0..state.tower(owner).items.len() {
        let Some(reaction) = reaction(state, owner, idx, signal) else {
            continue;
        };
        let it = &mut state.tower_mut(owner).items[idx];
        let source_instance_id = it.instance_id;
        if reaction.cooldown_cut > 0.0 {
            cut_running_cooldown(it, reaction.cooldown_cut, clock);
        }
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
        give_random_debuffs(state, owner, idx, reaction.random_debuffs);
        if reaction.casts > 0 {
            queue_item_trigger(state, owner, idx, reaction.casts);
        }
        if reaction.orb_damage > 0.0 || reaction.shield > 0.0 || reaction.bleed > 0.0 {
            debug_assert!(outcomes.len < outcomes.items.len());
            outcomes.items[outcomes.len] = ReactionOutcome {
                source_instance_id,
                orb_damage: reaction.orb_damage,
                shield: reaction.shield,
                bleed: reaction.bleed,
            };
            outcomes.len += 1;
        }
    }
    outcomes
}
