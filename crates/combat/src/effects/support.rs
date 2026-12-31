//! Which item abilities and slot effects the simulator covers.

use oakentower_model::{ItemDef, SlotKind};

use super::cleanse::has_cleanse;
use super::gift::has_gift;
use super::reaction::has_reaction;
use super::self_gain::has_self_gain;
use super::start_of_combat::has_start_of_combat_effect;

/// How the simulator treats an item's ability at one star level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilitySupport {
    /// No ability at this star, or a slot that cannot be obtained.
    NoAbility,
    /// The combat effect is simulated.
    Modelled,
    /// The ability only pays off outside the fight, e.g. gold, potions or new items.
    OutOfCombat,
    /// The ability affects combat and is not simulated.
    Unmodelled,
}

/// A value that an ability reads and that a caller may not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeededInput {
    /// Current price of the item.
    Price,
    /// Level of the tower.
    Level,
    /// [Item pools](super::TransformPools) of the run.
    Pools,
}

/// The input without which the ability of `slug` does nothing in a simulated fight.
pub fn needed_input(slug: &str, star: u8) -> Option<NeededInput> {
    match slug {
        "midas_goblet" => Some(NeededInput::Price),
        "moon_knife" if star >= 3 => Some(NeededInput::Level),
        "wild_magic" => Some(NeededInput::Pools),
        _ => None,
    }
}

/// Reports whether the ability of `item` at star level `star` (`0..=3`) is simulated.
///
/// `known` tells whether the fight has the value that the ability [needs](needed_input). An
/// ability without it counts as not simulated.
///
/// Items without an ability text at that star level need no support entry.
pub fn ability_support(
    item: &ItemDef,
    star: u8,
    known: impl Fn(NeededInput) -> bool,
) -> AbilitySupport {
    if item
        .abilities
        .get(usize::from(star))
        .is_some_and(Option::is_none)
    {
        return AbilitySupport::NoAbility;
    }
    let slug = item.id.as_str();
    if is_out_of_combat(slug, star) {
        AbilitySupport::OutOfCombat
    } else if needed_input(slug, star).is_some_and(|input| !known(input)) {
        AbilitySupport::Unmodelled
    } else if has_start_of_combat_effect(slug, star)
        || has_self_gain(slug, star)
        || has_gift(slug, star)
        || has_reaction(slug, star)
        || has_cleanse(slug, star)
        || is_modelled(slug, star)
    {
        AbilitySupport::Modelled
    } else {
        AbilitySupport::Unmodelled
    }
}

/// Reports whether the effect of `kind` is simulated.
pub fn slot_support(kind: &SlotKind) -> AbilitySupport {
    match kind {
        SlotKind::Frog | SlotKind::Lifesteal => AbilitySupport::NoAbility,
        SlotKind::Unknown(_) => AbilitySupport::Unmodelled,
        SlotKind::Hex | SlotKind::Midas | SlotKind::Pandora | SlotKind::Time | SlotKind::Wild => {
            AbilitySupport::OutOfCombat
        }
        _ => AbilitySupport::Modelled,
    }
}

fn is_modelled(slug: &str, star: u8) -> bool {
    match slug {
        "arcane_cleaver" | "arcane_mace" | "arcane_orb" | "arson_bomb" | "bio_bomb"
        | "blazing_bull" | "blood_pact" | "bomb_wagon" | "brass_knife" | "chopper" | "cutlass"
        | "dark_necklace" | "diamond_axe" | "draconic_spear" | "dragonbone" | "dread"
        | "dream_catcher" | "elvish_orb" | "executioner" | "fairy_orb" | "fire_orb"
        | "frog_idol" | "frozen_jaw" | "goobert" | "how_to_grow" | "icicle" | "icy_axe"
        | "launcher" | "lightning_to_go" | "log" | "lost_fragment" | "midas_diary"
        | "modern_archery" | "multitool" | "natures_call" | "nightquill" | "novice_blade"
        | "opal_knife" | "rainbow_rod" | "recharge_rod" | "red_rose" | "runic_shield"
        | "sanguine_blade" | "sharpsteel" | "silver_lance" | "staff_of_zeus" | "stake"
        | "tempest" | "time_pendant" | "toxins" | "turnbound_ring" | "warhorn" | "wildfire"
        | "wrench" => true,
        "amethyst_bow" | "glass_knife" => star >= 2,
        "poison_dagger" => star >= 1,
        "moon_knife" => star >= 3,
        "hook" => star < 3,
        _ => false,
    }
}

fn is_out_of_combat(slug: &str, star: u8) -> bool {
    match slug {
        "anvil" | "blue_shard" | "brew_today" | "candle" | "cannon" | "cauldron"
        | "cobalt_spear" | "conjure_spear" | "crook" | "cursed_garnet" | "dark_shard"
        | "elven_shield" | "goblet" | "green_shard" | "home_brew" | "kings_blade" | "kings_bow"
        | "kings_shield" | "lucky_clover" | "lunar_codex" | "mimic_rod" | "nightbloom"
        | "orange_shard" | "pandoras_box" | "piggy_bank" | "potion_belt" | "prismatic_shard"
        | "purple_shard" | "shard_pouch" | "silver_ring" | "simple_curses" | "treasure_chest"
        | "wand" | "whetstone" | "wicked_staff" => true,
        "glass_knife" | "moon_knife" => star < 3,
        "coffin" => star < 2,
        "hook" => star >= 3,
        _ => false,
    }
}
