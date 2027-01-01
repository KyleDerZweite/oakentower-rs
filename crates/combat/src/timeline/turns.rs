//! Fixed order of everything that acts within a tick after the timers.
//!
//! Items, projectiles, the result check, both towers, Freeze and Sudden Death take turns in one
//! shared order. Both sides use the same order, and copies of an item act in creation order.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::mechanics::projectile::ProjectileKind;
use crate::state::CombatState;
use crate::timeline::ordering::{ItemRef, global_item_order};
use oakentower_records::Side;

/// `>` marks a projectile kind and `#` a step of the fight itself. All other entries are items.
/// Only the relative order matters. Items missing here act after the last entry.
const ORDER: &str = "\
ace_of_spades air_blast amber anvil amethyst_bow arcane_cleaver arcane_mace arcane_orb
wild_magic >arrow >bat_shot >dragon_shot >arcing_arrow >heavy_arrow >storm_shot arson_bomb
>arson_bomb >artillery astral_hammer astralis a_thousand_cuts banana >banana bat_wing bio_bomb
>bio_bomb >bite blazing_bull >homing_orb blood_pact blue_shard mug_of_bock >spinning_bomb >bomb
bomb_wagon bone_club brass_knife brew_today bulwark butterflies >fluttering_shot candle cannon
>card cauldron chopper cobalt_spear coffin coldshot crescentshot crimson_amulet crook flare
#result_check cursed_garnet dark_necklace cursed_shield cursed_tiara tome_of_blades >dagger
>shadow_orb >accelerating_shot dark_orb black_rose dark_shard sharpsteel decay diamond_axe
divine_axe doom_guide draconic_spear dragonbone dragons_call kingslayer dread dream_catcher
dusk_shield eclipse elven_shield elvish_orb emerald_sword enchanted_deck #opponent_tower
executioner fairy_orb fairytale fire_mace fire_orb fiery_war_axe #freeze frog_idol frostbound
frozen_orb glacier glass_knife goblet midas_goblet goobert green_shard hand_of_blood harbinger
harp healers_oath healing_word heavy_bomb >hex high_blade hoard holy_sigil home_brew >home_brew
honing_steel hook how_to_grow conjure_spear hunters_tome >ice ice_spear icicle icy_axe
jack_of_clubs jade kings_blade kings_bow kings_shield launcher dragon_orb lifeguard lightblade
lightning_to_go lily_pad_charm log lost_fragment lucky_clover lunar_codex mace_study
>glowing_orb marrow >falling_shot midas_diary mimic_rod modern_archery >thrown_bottle molten_bow
molten_core >moon moon_knife moonstone lapis_lazuli moonveil morning_star multitool >burst_orb
mythic_rod natures_call nightbloom nightfall nightquill noble_spear >wave_orb novice_blade
brass_shield opal_knife orange_shard outdoor_knife paladins_hammer pan pandoras_box petal_staff
piggy_bank #player_tower poison_dagger potion_belt prismatic_shard protector purple_shard
queen_of_hearts >rainbow rainbow_rod razorleaf >razorleaf recharge_rod redemption red_rose
refined_bow refined_spear regular_bow ruby_knife runic_shield rusty_cleaver sanguine_blade
frozen_jaw shardfang shard_pouch silver_lance silver_ring simple_curses six_of_clubs
>flipping_shot skybolt >skybolt >straight_skybolt >snowflake snowflakes solaris soulsplitter
spikey_mace spyglass staff_of_zeus stake >star stormguard stormpike sturdy_shield #sudden_death
sword_techniques talon tempest the_pyramid time_pendant topaz_spear toxins treasure_chest
trident trigem turnbound_ring twilights_edge cutlass two_of_diamonds venom_ring venomstrike
vlado_s_mirror voidspike void_stinger wand war_bow wardbinder warhorn warrior_shield >wasp wasps
whetstone wicked_staff >wicked_staff wildfire >wind winters_embrace woodchopping wrench";

fn entries() -> &'static [&'static str] {
    static ENTRIES: OnceLock<Vec<&'static str>> = OnceLock::new();
    ENTRIES.get_or_init(|| ORDER.split_whitespace().collect())
}

fn rank(entry: &str) -> u32 {
    static RANKS: OnceLock<HashMap<&'static str, u32>> = OnceLock::new();
    let ranks = RANKS.get_or_init(|| entries().iter().copied().zip(0..).collect());
    let last = entries().len() as u32;
    ranks.get(entry).copied().unwrap_or(last)
}

/// Position of an item in the order of a tick.
pub fn item_rank(slug: &str) -> u32 {
    rank(slug)
}

/// Position of a projectile kind in the order of a tick.
pub fn projectile_rank(kind: ProjectileKind) -> u32 {
    rank(&format!(">{}", kind.slug()))
}

/// Something that takes a turn within a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnActor {
    Item(ItemRef),
    /// All projectiles of one kind, in launch order.
    Projectiles(ProjectileKind),
    ResultCheck,
    /// Clamps the HP of one tower to its maximum.
    Tower(Side),
    /// Pauses the cooldowns of frozen items.
    Freeze,
    SuddenDeath,
}

/// One turn and its position in the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    pub rank: u32,
    pub actor: TurnActor,
}

/// Turns that every fight has, in order.
fn shared_turns() -> &'static [Turn] {
    static SHARED: OnceLock<Vec<Turn>> = OnceLock::new();
    SHARED.get_or_init(|| {
        let steps = [
            ("#result_check", TurnActor::ResultCheck),
            ("#opponent_tower", TurnActor::Tower(Side::Opponent)),
            ("#player_tower", TurnActor::Tower(Side::Player)),
            ("#freeze", TurnActor::Freeze),
            ("#sudden_death", TurnActor::SuddenDeath),
        ];
        let mut turns: Vec<Turn> = ProjectileKind::ALL
            .into_iter()
            .map(|kind| Turn {
                rank: projectile_rank(kind),
                actor: TurnActor::Projectiles(kind),
            })
            .chain(steps.into_iter().map(|(name, actor)| Turn {
                rank: rank(name),
                actor,
            }))
            .collect();
        turns.sort_by_key(|turn| turn.rank);
        turns
    })
}

/// Builds the turns of every tick. The order only changes when an item is replaced.
pub fn build_turns(state: &CombatState) -> Vec<Turn> {
    build_turns_from_order(&global_item_order(state))
}

/// Merges a pre-sorted `item_order` with [`shared_turns`] in linear time.
pub(crate) fn build_turns_from_order(item_order: &[ItemRef]) -> Vec<Turn> {
    let shared = shared_turns();
    let mut turns = Vec::with_capacity(item_order.len() + shared.len());
    let (mut i, mut j) = (0, 0);
    while i < item_order.len() && j < shared.len() {
        let item = item_order[i];
        // Items come before shared turns of equal rank, preserving `items.chain(shared)` order.
        if item.key.turn_rank <= shared[j].rank {
            turns.push(Turn {
                rank: item.key.turn_rank,
                actor: TurnActor::Item(item),
            });
            i += 1;
        } else {
            turns.push(shared[j]);
            j += 1;
        }
    }
    for &item in &item_order[i..] {
        turns.push(Turn {
            rank: item.key.turn_rank,
            actor: TurnActor::Item(item),
        });
    }
    turns.extend_from_slice(&shared[j..]);
    turns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_unique_and_every_projectile_kind_is_listed() {
        let mut sorted = entries().to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), entries().len());
        let last = entries().len() as u32;
        for kind in ProjectileKind::ALL {
            assert!(projectile_rank(kind) < last, "{}", kind.slug());
        }
        let kinds = entries().iter().filter(|e| e.starts_with('>')).count();
        assert_eq!(kinds, ProjectileKind::ALL.len());
        assert_eq!(entries().iter().filter(|e| e.starts_with('#')).count(), 5);
    }

    #[test]
    fn unknown_items_act_last() {
        assert_eq!(item_rank("synthetic_blade"), entries().len() as u32);
        assert!(item_rank("wrench") < item_rank("synthetic_blade"));
    }

    #[test]
    fn every_catalog_item_has_an_explicit_turn_order_entry() {
        let data_dir = oakentower_catalog::resolve_data_dir()
            .expect("failed to resolve catalog directory")
            .expect("catalog data directory not found");
        let catalog = oakentower_catalog::Catalog::load(&data_dir).expect("load catalog");
        let items = catalog.collection("items").expect("items collection");
        let last = entries().len() as u32;

        let missing: Vec<&str> = items
            .keys()
            .map(String::as_str)
            .filter(|id| item_rank(id) >= last)
            .collect();
        assert!(
            missing.is_empty(),
            "catalog items missing from timeline::turns::ORDER: {missing:?}"
        );
    }
}
