//! Items that remove debuffs from their own tower on trigger.

use oakentower_records::Side;

use crate::state::CombatState;
use crate::status::{CLEANSE_ORDER, cleanse_flat, cleanse_ratio};

use super::gain::by_star;

/// Debuff stacks a single debuff needs before Paladin's Hammer removes some below star 2.
const PALADIN_THRESHOLD: f64 = 25.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cleanse {
    /// Removes this many stacks of each debuff.
    Flat(f64),
    /// Like `Flat`, but only from debuffs with at least 25 stacks.
    FlatAboveThreshold(f64),
    /// Removes this share of each debuff.
    Share(f64),
}

/// The cleanse of `slug` and how many triggers it takes.
fn cleanse(slug: &str, star: u8) -> Option<(u32, Cleanse)> {
    let stars = |values: [f64; 4]| by_star(star, values);
    Some(match slug {
        "divine_axe" => (
            by_star(star, [3, 3, 3, 1]),
            Cleanse::Flat(stars([5.0, 10.0, 20.0, 20.0])),
        ),
        "lifeguard" => (1, Cleanse::Flat(stars([2.0, 5.0, 10.0, 30.0]))),
        "paladins_hammer" if star < 2 => {
            (1, Cleanse::FlatAboveThreshold(stars([5.0, 10.0, 0.0, 0.0])))
        }
        "paladins_hammer" => (1, Cleanse::Flat(stars([0.0, 0.0, 15.0, 20.0]))),
        "protector" => (1, Cleanse::Share(stars([0.2, 0.4, 0.6, 0.8]))),
        _ => return None,
    })
}

/// Returns `true` when `slug` removes debuffs at star level `star`.
pub(super) fn has_cleanse(slug: &str, star: u8) -> bool {
    cleanse(slug, star).is_some()
}

pub(super) fn apply_cleanse(state: &mut CombatState, owner: Side, source_idx: usize) {
    let tower = state.tower_mut(owner);
    let it = &mut tower.items[source_idx];
    let Some((every, cleanse)) = cleanse(&it.slug, it.tier) else {
        return;
    };
    if every > 1 {
        it.trigger_count += 1;
        if !it.trigger_count.is_multiple_of(every) {
            return;
        }
    }
    match cleanse {
        Cleanse::Flat(stacks) => {
            cleanse_flat(&mut tower.statuses, stacks);
        }
        Cleanse::FlatAboveThreshold(stacks) => {
            for kind in CLEANSE_ORDER {
                let pool = tower.statuses.get_mut(kind);
                if *pool >= PALADIN_THRESHOLD {
                    *pool -= stacks;
                }
            }
        }
        Cleanse::Share(share) => {
            cleanse_ratio(&mut tower.statuses, 1.0 - share);
        }
    }
    let pools = tower.statuses;
    let sources = &mut tower.status_sources;
    sources.burn.decay_to(pools.burn);
    sources.poison.decay_to(pools.poison);
    sources.bleed.decay_to(pools.bleed);
    sources.shock.decay_to(pools.shock);
}
