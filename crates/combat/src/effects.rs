mod cleanse;
mod gain;
mod gift;
mod item;
mod modifier;
mod reaction;
mod self_gain;
mod start_of_combat;
mod support;
mod transform;
mod trigger;
mod type_buffs;

pub(crate) use gift::count_unique;
pub(crate) use item::{
    EFFECT_DARK_NECKLACE, EFFECT_DIAMOND_AXE, EFFECT_ELVISH_ORB, EFFECT_ON_CRIT,
    EFFECT_REPEATS_SOC, EFFECT_SHARDFANG, EFFECT_SKYBOLT, TriggerEffect, item_effect_flags,
};
pub use item::{
    TriggerOutcome, apply_cast_listeners, apply_on_crit_effect, apply_on_trigger_effect,
    shock_events_on_hit,
};
pub use modifier::{default_rotation, is_directional, known_pack, theme};
pub(crate) use modifier::{
    find_adjacent_items, find_facing_item, has_only_unique_types, is_bomb_item,
};
pub use reaction::{CombatSignal, ReactionOutcome, apply_reactions};
pub(crate) use reaction::{apply_reactions_inline, item_reaction_mask, signal_bit};
pub use start_of_combat::{
    StartOfCombatOutcome, apply_start_of_combat_effect, dark_necklace_rounds,
    has_start_of_combat_effect, nightquill_rounds, repeats_on_trigger, start_of_combat_delay,
};
pub use support::{AbilitySupport, NeededInput, ability_support, needed_input, slot_support};
pub use transform::TransformPools;
pub(crate) use trigger::{acts_every_turn, can_execute, waits_for_change};
pub use trigger::{refill_faced_item, share_types_with_turnbound_rings, watch_faced_item};
