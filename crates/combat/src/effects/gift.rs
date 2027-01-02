//! Items that strengthen or trigger other items of their tower on trigger.

use oakentower_records::Side;

use crate::mechanics::critical::scale_crit_value;
use crate::quirks::GameQuirk;
use crate::state::{CombatItem, CombatState};

use super::gain::{BONUS, PERMANENT, StatGain, by_star, lasting};
use super::modifier::{find_adjacent_items, find_facing_item, has_only_unique_types};
use super::trigger::queue_item_trigger;

type Filter = fn(&CombatItem) -> bool;

/// Which friendly items receive a gift.
#[derive(Debug, Clone, Copy)]
enum Targets {
    Facing(Filter),
    Adjacent(Filter),
    /// Every friendly item, including the source.
    All(Filter),
    /// Every friendly item except the source and its copies.
    Others(Filter),
}

/// What one trigger of an item does to other items.
#[derive(Debug, Clone, Copy)]
struct Gift {
    targets: Targets,
    gain: StatGain,
    /// How often every target is triggered.
    casts: u32,
}

fn gift(slug: &str, star: u8) -> Option<Gift> {
    use Targets::{Adjacent, All, Facing, Others};
    let stars = |values: [f64; 4]| by_star(star, values);
    let any: Filter = |_| true;
    let card: Filter = |it| it.has_tag("Card");
    let shield: Filter = |it| it.has_tag("Shield");
    let dread: Filter = |it| &*it.slug == "dread";
    let (targets, casts, gain) = match slug {
        "amber" => (
            Facing(|it| it.in_pack("Crystal")),
            by_star(star, [1, 2, 3, 3]),
            StatGain {
                bleed: stars([0.0, 0.0, 0.0, 1.0]),
                ..PERMANENT
            },
        ),
        "coffin" if star >= 2 => (
            All(dread),
            by_star(star, [0, 0, 0, 1]),
            StatGain {
                damage: stars([0.0, 0.0, 2.0, 5.0]),
                ..PERMANENT
            },
        ),
        "dragons_call" => (
            Others(|it| it.has_bow_tag),
            by_star(star, [1, 2, 3, 4]),
            // Star 3 also gives damage. See `apply_gift`.
            PERMANENT,
        ),
        "enchanted_deck" => (
            All(card),
            0,
            StatGain {
                damage: stars([3.0, 6.0, 12.0, 25.0]),
                ..PERMANENT
            },
        ),
        "flare" => (
            All(|it| it.effective_burn() > 0.0),
            0,
            StatGain {
                burn: stars([1.0, 2.0, 4.0, 2.0]),
                ..lasting(star)
            },
        ),
        "frozen_orb" => (
            Others(|it| it.in_pack("Frosty")),
            by_star(star, [1, 2, 3, 4]),
            StatGain {
                crit: stars([0.0, 0.0, 0.0, 50.0]),
                ..BONUS
            },
        ),
        "harp" => (
            All(|it| it.type_count() >= 3),
            0,
            StatGain {
                damage: stars([1.0, 2.0, 3.0, 2.0]),
                ..lasting(star)
            },
        ),
        "holy_sigil" => (
            Facing(|it| it.in_pack("Holy")),
            by_star(star, [1, 2, 3, 4]),
            StatGain {
                heal: stars([0.0, 0.0, 0.0, 50.0]),
                ..PERMANENT
            },
        ),
        "honing_steel" => (
            All(any),
            0,
            StatGain {
                damage: stars([1.0, 2.0, 4.0, 2.0]),
                ..lasting(star)
            },
        ),
        "jade" => (
            if star >= 3 {
                All(any)
            } else {
                All(|it| it.effective_poison() > 0.0)
            },
            0,
            StatGain {
                poison: stars([1.0, 2.0, 4.0, 8.0]),
                ..PERMANENT
            },
        ),
        "lapis_lazuli" => (
            Others(|it| it.in_pack("Moon")),
            0,
            StatGain {
                damage: stars([2.0, 4.0, 6.0, 6.0]),
                crit: stars([0.0, 0.0, 0.0, 3.0]),
                ..PERMANENT
            },
        ),
        "lily_pad_charm" => (
            Facing(|it| it.in_pack("Fairy")),
            by_star(star, [1, 2, 3, 4]),
            // Star 2 depends on a quirk. See `apply_gift`.
            StatGain {
                heal: stars([0.0, 0.0, 10.0, 30.0]),
                ..PERMANENT
            },
        ),
        "mace_study" => {
            let mace: Filter = |it| it.has_tag("Mace");
            (
                if star >= 3 { All(mace) } else { Facing(mace) },
                0,
                StatGain {
                    damage: stars([0.0, 0.0, 3.0, 3.0]),
                    multicast: by_star(star, [0, 0, 0, 4]),
                    bonus_multicast: by_star(star, [1, 2, 4, 0]),
                    ..PERMANENT
                },
            )
        }
        "mug_of_bock" => (Adjacent(any), by_star(star, [1, 2, 3, 4]), BONUS),
        "six_of_clubs" => (
            if star >= 3 {
                Others(card)
            } else {
                Adjacent(|it| it.has_tag("Card") && &*it.slug != "six_of_clubs")
            },
            by_star(star, [1, 2, 3, 3]),
            StatGain {
                damage: stars([0.0, 0.0, 0.0, 2.0]),
                ..PERMANENT
            },
        ),
        "spyglass" => (
            Adjacent(any),
            0,
            StatGain {
                crit: stars([5.0, 10.0, 20.0, 40.0]),
                damage: stars([0.0, 0.0, 0.0, 10.0]),
                ..PERMANENT
            },
        ),
        "sword_techniques" => {
            let sword: Filter = |it| it.has_tag("Sword");
            (
                if star >= 3 { All(sword) } else { Facing(sword) },
                0,
                StatGain {
                    damage: stars([3.0, 6.0, 10.0, 20.0]),
                    crit: stars([5.0, 10.0, 15.0, 20.0]),
                    ..PERMANENT
                },
            )
        }
        "trigem" => (
            All(any),
            0,
            StatGain {
                damage: stars([5.0, 10.0, 20.0, 40.0]),
                crit: stars([0.0, 0.0, 0.0, 15.0]),
                ..PERMANENT
            },
        ),
        "vlado_s_mirror" => (
            All(dread),
            by_star(star, [1, 2, 3, 4]),
            StatGain {
                damage: stars([0.0, 0.0, 2.0, 10.0]),
                ..PERMANENT
            },
        ),
        "wardbinder" => (
            if star >= 3 {
                All(shield)
            } else {
                Adjacent(shield)
            },
            by_star(star, [1, 2, 4, 6]),
            BONUS,
        ),
        // Multiplied by the number of unique Axes. See `apply_gift`.
        "woodchopping" => (
            All(|it| it.has_tag("Axe")),
            0,
            StatGain {
                damage: stars([3.0, 6.0, 12.0, 24.0]),
                crit: stars([0.0, 0.0, 0.0, 5.0]),
                ..PERMANENT
            },
        ),
        _ => return None,
    };
    Some(Gift {
        targets,
        gain,
        casts,
    })
}

/// Returns `true` when `slug` strengthens or triggers other items at star level `star`.
pub(super) fn has_gift(slug: &str, star: u8) -> bool {
    gift(slug, star).is_some()
}

/// Number of different friendly items accepted by `filter`. Copies count once.
pub(crate) fn count_unique(state: &CombatState, owner: Side, filter: Filter) -> usize {
    let items = &state.tower(owner).items;
    let matches = |it: &CombatItem| it.active && filter(it);
    items
        .iter()
        .enumerate()
        .filter(|(i, it)| {
            matches(it)
                && !items[..*i]
                    .iter()
                    .any(|other| matches(other) && other.slug == it.slug)
        })
        .count()
}

/// Applies the gift of the item that just triggered. Stats arrive before the queued triggers.
pub(super) fn apply_gift(state: &mut CombatState, owner: Side, source_idx: usize, crit_mult: f64) {
    let source = &state.tower(owner).items[source_idx];
    let (star, slot) = (source.tier, source.slot_index);
    let Some(mut gift) = gift(&source.slug, star) else {
        return;
    };
    let quirks = state.clock.quirks;
    match &*source.slug {
        "dragons_call" => {
            let bows = |it: &&CombatItem| it.active && it.has_bow_tag;
            let total = state.tower(owner).items.iter().filter(bows).count();
            if star < 2 && count_unique(state, owner, |it| it.has_bow_tag) < total {
                return;
            }
            let casts = scale_crit_value(f64::from(gift.casts), crit_mult);
            gift.casts = casts as u32;
            if star >= 3 {
                gift.gain.damage = casts;
            }
        }
        "lily_pad_charm" if star == 2 => {
            gift.gain.permanent = !quirks.has(GameQuirk::LilyPadCharmHealIsTemporary);
        }
        "spyglass"
            if star >= 3
                && owner == Side::Opponent
                && quirks.has(GameQuirk::SpyglassFavorsOpponent) =>
        {
            gift.gain.damage = 20.0;
        }
        "trigem" if star < 3 && !has_only_unique_types(state, owner) => return,
        "woodchopping" => {
            let axes = count_unique(state, owner, |it| it.has_tag("Axe")) as f64;
            gift.gain = gift.gain.map(|v| v * axes);
        }
        _ => {}
    }

    let items = &state.tower(owner).items;
    let mut raw = [0usize; 6];
    let mut raw_len = 0usize;
    match gift.targets {
        Targets::Facing(filter) => {
            if let Some(i) = find_facing_item(state, owner, source_idx)
                && filter(&items[i])
            {
                raw[0] = i;
                raw_len = 1;
            }
        }
        Targets::Adjacent(filter) => {
            for i in find_adjacent_items(state, owner, slot) {
                if filter(&items[i]) && raw_len < raw.len() {
                    raw[raw_len] = i;
                    raw_len += 1;
                }
            }
        }
        Targets::All(filter) => {
            for (i, it) in items.iter().enumerate() {
                if it.active && filter(it) && raw_len < raw.len() {
                    raw[raw_len] = i;
                    raw_len += 1;
                }
            }
        }
        Targets::Others(filter) => {
            for (i, it) in items.iter().enumerate() {
                if it.active && filter(it) && it.slug != source.slug && raw_len < raw.len() {
                    raw[raw_len] = i;
                    raw_len += 1;
                }
            }
        }
    }
    // Holy Sigil and Amber can strengthen a copy of themselves, but never trigger one. Lily Pad
    // Charm ignores its copies.
    let mut targets = [(0usize, 0u32); 6];
    let mut target_len = 0usize;
    for &i in &raw[..raw_len] {
        let is_copy = items[i].slug == source.slug;
        let entry = match &*source.slug {
            "lily_pad_charm" if is_copy => None,
            "amber" | "holy_sigil" if is_copy => Some((i, 0)),
            _ => Some((i, gift.casts)),
        };
        if let Some(entry) = entry
            && target_len < targets.len()
        {
            targets[target_len] = entry;
            target_len += 1;
        }
    }
    for &(idx, casts) in &targets[..target_len] {
        gift.gain.give(&mut state.tower_mut(owner).items[idx]);
        if casts > 0 {
            queue_item_trigger(state, owner, idx, casts);
        }
    }
}
