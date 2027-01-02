//! On-trigger item effect dispatcher and unit tests.

use oakentower_records::Side;
use oakentower_rng::draws;

use crate::mechanics::critical::scale_crit_value;
use crate::quirks::GameQuirk;
use crate::state::CombatState;
use crate::status::StatusKind;

use super::gain::{ANY_DEBUFF, by_star, give_debuffs_from, give_random_debuffs};
use super::{cleanse, gift, self_gain, start_of_combat, trigger, type_buffs};

/// Results of an on-trigger ability that the engine applies and records.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TriggerOutcome {
    /// Bleed stacks for the enemy.
    pub bleed: f64,
    /// Poison stacks for the item's own tower.
    pub self_poison: f64,
    /// Extra Poison damage ticks on the enemy.
    pub poison_triggers: u32,
    /// Fixed damage of a separate hit after the normal one.
    pub bonus_damage: f64,
    /// Separate hits for the Bleed on the enemy.
    pub bleed_hits: u32,
    /// Extra Shield for the item's own tower.
    pub shield: f64,
    /// Debuffs the item applies again, each with its current stat.
    pub repeated_debuffs: &'static [StatusKind],
    /// Lifesteals after the one of the hit.
    pub extra_lifesteals: u32,
    /// Damage each of them counts with.
    pub lifesteal_damage: f64,
}

/// Shock events each hit of an item causes on the enemy.
pub fn shock_events_on_hit(slug: &str, star: u8) -> u32 {
    if slug == "tempest" {
        by_star(star, [1, 2, 3, 4])
    } else {
        0
    }
}

/// Pre-resolved custom on-trigger dispatch tag, derived strictly from item slug.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub(crate) enum TriggerEffect {
    #[default]
    None,
    Anvil,
    BrassKnife,
    BrewToday,
    Cauldron,
    Coffin,
    ConjureSpear,
    MimicRod,
    SimpleCurses,
    MidasDiary,
    BombWagon,
    Multitool,
    Launcher,
    Warhorn,
    TimePendant,
    DreamCatcher,
    LostFragment,
    NaturesCall,
    ModernArchery,
    FireOrb,
    Wrench,
    HowToGrow,
    ElvishOrb,
    BloodPact,
    Chopper,
    Dread,
    AmethystBow,
    ArcaneCleaver,
    ArcaneMace,
    ArcaneOrb,
    FairyOrb,
    Dragonbone,
    DuskShield,
    GlassKnife,
    Icicle,
    IcyAxe,
    LightningToGo,
    Log,
    MoonKnife,
    MugOfBock,
    NoviceBlade,
    OpalKnife,
    PetalStaff,
    PoisonDagger,
    FrogIdol,
    RainbowRod,
    RechargeRod,
    RunicShield,
    SanguineBlade,
    SilverLance,
    Snowflakes,
    Stake,
    Toxins,
    Trident,
    VenomRing,
    Whetstone,
}

impl TriggerEffect {
    pub(crate) fn from_slug(slug: &str) -> Self {
        match slug {
            "anvil" => Self::Anvil,
            "brass_knife" => Self::BrassKnife,
            "brew_today" => Self::BrewToday,
            "cauldron" => Self::Cauldron,
            "coffin" => Self::Coffin,
            "conjure_spear" => Self::ConjureSpear,
            "mimic_rod" => Self::MimicRod,
            "simple_curses" => Self::SimpleCurses,
            "midas_diary" => Self::MidasDiary,
            "bomb_wagon" => Self::BombWagon,
            "multitool" => Self::Multitool,
            "launcher" => Self::Launcher,
            "warhorn" => Self::Warhorn,
            "time_pendant" => Self::TimePendant,
            "dream_catcher" => Self::DreamCatcher,
            "lost_fragment" => Self::LostFragment,
            "natures_call" => Self::NaturesCall,
            "modern_archery" => Self::ModernArchery,
            "fire_orb" => Self::FireOrb,
            "wrench" => Self::Wrench,
            "how_to_grow" => Self::HowToGrow,
            "elvish_orb" => Self::ElvishOrb,
            "blood_pact" => Self::BloodPact,
            "chopper" => Self::Chopper,
            "dread" => Self::Dread,
            "amethyst_bow" => Self::AmethystBow,
            "arcane_cleaver" => Self::ArcaneCleaver,
            "arcane_mace" => Self::ArcaneMace,
            "arcane_orb" => Self::ArcaneOrb,
            "fairy_orb" => Self::FairyOrb,
            "dragonbone" => Self::Dragonbone,
            "dusk_shield" => Self::DuskShield,
            "glass_knife" => Self::GlassKnife,
            "icicle" => Self::Icicle,
            "icy_axe" => Self::IcyAxe,
            "lightning_to_go" => Self::LightningToGo,
            "log" => Self::Log,
            "moon_knife" => Self::MoonKnife,
            "mug_of_bock" => Self::MugOfBock,
            "novice_blade" => Self::NoviceBlade,
            "opal_knife" => Self::OpalKnife,
            "petal_staff" => Self::PetalStaff,
            "poison_dagger" => Self::PoisonDagger,
            "frog_idol" => Self::FrogIdol,
            "rainbow_rod" => Self::RainbowRod,
            "recharge_rod" => Self::RechargeRod,
            "runic_shield" => Self::RunicShield,
            "sanguine_blade" => Self::SanguineBlade,
            "silver_lance" => Self::SilverLance,
            "snowflakes" => Self::Snowflakes,
            "stake" => Self::Stake,
            "toxins" => Self::Toxins,
            "trident" => Self::Trident,
            "venom_ring" => Self::VenomRing,
            "whetstone" => Self::Whetstone,
            _ => Self::None,
        }
    }
}

/// Slug-only bitflags for hot-path dispatch without string comparisons.
pub(crate) const EFFECT_SELF_GAIN: u16 = 1 << 0;
pub(crate) const EFFECT_GIFT: u16 = 1 << 1;
pub(crate) const EFFECT_CLEANSE: u16 = 1 << 2;
pub(crate) const EFFECT_REPEATS_SOC: u16 = 1 << 3;
pub(crate) const EFFECT_DARK_NECKLACE: u16 = 1 << 4;
pub(crate) const EFFECT_ON_CRIT: u16 = 1 << 5;
pub(crate) const EFFECT_SHARDFANG: u16 = 1 << 6;
pub(crate) const EFFECT_SKYBOLT: u16 = 1 << 7;
pub(crate) const EFFECT_ELVISH_ORB: u16 = 1 << 8;
pub(crate) const EFFECT_DIAMOND_AXE: u16 = 1 << 9;

/// Precomputes slug-only effect flags once when an item is constructed.
pub(crate) fn item_effect_flags(slug: &str) -> u16 {
    let mut flags = 0u16;
    if (0..=3).any(|star| self_gain::has_self_gain(slug, star)) {
        flags |= EFFECT_SELF_GAIN;
    }
    if (0..=3).any(|star| gift::has_gift(slug, star)) {
        flags |= EFFECT_GIFT;
    }
    if (0..=3).any(|star| cleanse::has_cleanse(slug, star)) {
        flags |= EFFECT_CLEANSE;
    }
    if (0..=3).any(|star| start_of_combat::repeats_on_trigger(slug, star)) {
        flags |= EFFECT_REPEATS_SOC;
    }
    if slug == "dark_necklace" {
        flags |= EFFECT_DARK_NECKLACE;
    }
    if matches!(slug, "hook" | "crook" | "sharpsteel" | "draconic_spear") {
        flags |= EFFECT_ON_CRIT;
    }
    match slug {
        "shardfang" => flags |= EFFECT_SHARDFANG,
        "skybolt" => flags |= EFFECT_SKYBOLT,
        "elvish_orb" => flags |= EFFECT_ELVISH_ORB,
        "diamond_axe" => flags |= EFFECT_DIAMOND_AXE,
        _ => {}
    }
    flags
}

#[derive(Clone, Copy)]
enum OnCritKind {
    Hook,
    Crook,
    Sharpsteel,
    DraconicSpear,
}

/// Applies item-specific on-crit effects (e.g. Hook gold payout).
pub fn apply_on_crit_effect(state: &mut CombatState, owner: Side, source_instance_id: u64) {
    let found = state
        .tower(owner)
        .items
        .iter()
        .enumerate()
        .find(|(_, it)| it.active && it.instance_id == source_instance_id)
        .and_then(|(idx, it)| {
            if it.effect_flags & EFFECT_ON_CRIT == 0 {
                return None;
            }
            let kind = match &*it.slug {
                "hook" => OnCritKind::Hook,
                "crook" => OnCritKind::Crook,
                "sharpsteel" => OnCritKind::Sharpsteel,
                "draconic_spear" => OnCritKind::DraconicSpear,
                _ => return None,
            };
            Some((idx, kind, it.tier))
        });
    let Some((idx, kind, tier)) = found else {
        return;
    };
    match kind {
        OnCritKind::Hook => trigger::trigger_hook_crit(state, owner, tier),
        OnCritKind::Crook => queue_crook_rewards(state, owner, tier),
        OnCritKind::Sharpsteel => trigger::trigger_sharpsteel_crit(state, owner, idx, tier),
        OnCritKind::DraconicSpear => trigger::trigger_draconic_spear_crit(state, owner, idx, tier),
    }
}

fn queue_potion_reward(
    state: &mut CombatState,
    owner: Side,
    pool: crate::accounting::PotionRewardPool,
    count: u32,
) {
    if count > 0 {
        state
            .tower_mut(owner)
            .rewards
            .push(crate::accounting::FightReward::Potion { pool, count });
    }
}

fn queue_crook_rewards(state: &mut CombatState, owner: Side, tier: u8) {
    use crate::accounting::PotionRewardPool;
    match tier {
        0 => queue_potion_reward(state, owner, PotionRewardPool::Lesser, 1),
        1 => queue_potion_reward(state, owner, PotionRewardPool::Lesser, 2),
        2 => {
            queue_potion_reward(state, owner, PotionRewardPool::Lesser, 2);
            queue_potion_reward(state, owner, PotionRewardPool::Vial, 1);
        }
        _ => queue_potion_reward(state, owner, PotionRewardPool::Any, 2),
    }
}

fn queue_simple_curses_rewards(state: &mut CombatState, owner: Side, source_idx: usize, tier: u8) {
    use crate::accounting::PotionRewardPool;
    let item = &state.tower(owner).items[source_idx];
    let types = [
        item.effective_poison() > 0.0,
        item.effective_burn() > 0.0,
        item.effective_bleed() > 0.0,
        item.effective_shock() > 0.0,
    ]
    .into_iter()
    .filter(|present| *present)
    .count() as u32;
    if types == 0 {
        return;
    }
    match tier {
        0 => queue_potion_reward(state, owner, PotionRewardPool::Lesser, types),
        1 => queue_potion_reward(state, owner, PotionRewardPool::Lesser, types * 2),
        2 => {
            queue_potion_reward(state, owner, PotionRewardPool::Vial, types);
            queue_potion_reward(state, owner, PotionRewardPool::Lesser, types * 2);
        }
        _ => queue_potion_reward(state, owner, PotionRewardPool::Any, types),
    }
}

fn queue_brew_today_rewards(state: &mut CombatState, owner: Side, tier: u8) {
    use crate::accounting::PotionRewardPool;
    match tier {
        0 => queue_potion_reward(state, owner, PotionRewardPool::Vial, 1),
        1 => queue_potion_reward(state, owner, PotionRewardPool::Vial, 2),
        2 => queue_potion_reward(state, owner, PotionRewardPool::Regular, 2),
        _ => queue_potion_reward(state, owner, PotionRewardPool::Any, 4),
    }
}

fn queue_cauldron_rewards(state: &mut CombatState, owner: Side, tier: u8) {
    if tier < 3 {
        return;
    }
    let witches = state
        .tower(owner)
        .items
        .iter()
        .filter(|it| it.active && it.in_pack("Witch"))
        .count() as u32;
    queue_potion_reward(
        state,
        owner,
        crate::accounting::PotionRewardPool::Any,
        witches,
    );
}

fn queue_item_reward(state: &mut CombatState, owner: Side, slug: &str, count: u32) {
    if count > 0 {
        state
            .tower_mut(owner)
            .rewards
            .push(crate::accounting::FightReward::Item {
                slug: slug.to_owned(),
                count,
            });
    }
}

fn queue_conjure_spear_rewards(state: &mut CombatState, owner: Side, source_idx: usize, tier: u8) {
    let Some(target_idx) = super::modifier::find_facing_item(state, owner, source_idx) else {
        return;
    };
    let target = &state.tower(owner).items[target_idx];
    if !target.has_tag("Spear") {
        return;
    }
    let slug = target.slug.clone();
    queue_item_reward(state, owner, &slug, by_star(tier, [1, 2, 3, 6]));
}

fn queue_mimic_rod_rewards(state: &mut CombatState, owner: Side, source_idx: usize, tier: u8) {
    let Some(target_idx) = super::modifier::find_facing_item(state, owner, source_idx) else {
        return;
    };
    let slug = state.tower(owner).items[target_idx].slug.clone();
    queue_item_reward(state, owner, &slug, by_star(tier, [1, 2, 3, 4]));
}

fn queue_anvil_rewards(state: &mut CombatState, owner: Side, tier: u8) {
    if tier < 3 {
        return;
    }
    state
        .tower_mut(owner)
        .rewards
        .push(crate::accounting::FightReward::RandomItem {
            pool: crate::accounting::ItemRewardPool::ForgeBlade,
            count: 1,
        });
}

fn queue_coffin_rewards(state: &mut CombatState, owner: Side, tier: u8) {
    // The 3-star text says 4 Dreads, but the game queues 6.
    queue_item_reward(state, owner, "dread", by_star(tier, [1, 2, 3, 6]));
}

/// Runs the payout of friendly Midas Diaries when a Dagger is cast, before its hit.
pub fn apply_cast_listeners(state: &mut CombatState, owner: Side, source_idx: usize) {
    let tower = state.tower(owner);
    if !tower.has_midas_diary {
        return;
    }
    let source = &tower.items[source_idx];
    if !source.active || !source.has_dagger_tag {
        return;
    }
    let mut diary_tiers = [0u8; 6];
    let mut count = 0usize;
    for it in &tower.items {
        if it.active && &*it.slug == "midas_diary" && count < diary_tiers.len() {
            diary_tiers[count] = it.tier;
            count += 1;
        }
    }
    for &tier in &diary_tiers[..count] {
        trigger::trigger_midas_diary(state, owner, tier);
    }
}

/// Applies item-specific on-trigger effects after the item's primary cast executes.
///
/// `crit_mult` is the cast's Crit multiplier, or `1.0` without a Crit.
pub fn apply_on_trigger_effect(
    state: &mut CombatState,
    owner: Side,
    source_idx: usize,
    crit_mult: f64,
) -> TriggerOutcome {
    let mut outcome = TriggerOutcome::default();
    let (effect, flags, tier, slot_index) = {
        let it = &state.tower(owner).items[source_idx];
        if !it.active {
            return outcome;
        }
        (it.trigger_effect, it.effect_flags, it.tier, it.slot_index)
    };

    if flags & EFFECT_SELF_GAIN != 0 {
        self_gain::apply_self_gain(state, owner, source_idx, crit_mult);
    }
    if flags & EFFECT_GIFT != 0 {
        gift::apply_gift(state, owner, source_idx, crit_mult);
    }
    if flags & EFFECT_CLEANSE != 0 {
        cleanse::apply_cleanse(state, owner, source_idx);
    }
    if effect == TriggerEffect::None {
        return outcome;
    }
    let quirks = state.clock.quirks;
    let damage = |state: &CombatState| state.tower(owner).items[source_idx].effective_damage();
    match effect {
        TriggerEffect::None => {}
        TriggerEffect::Anvil => queue_anvil_rewards(state, owner, tier),
        TriggerEffect::BrassKnife => trigger::trigger_brass_knife(state, owner, source_idx, tier),
        TriggerEffect::BrewToday => queue_brew_today_rewards(state, owner, tier),
        TriggerEffect::Cauldron => queue_cauldron_rewards(state, owner, tier),
        TriggerEffect::Coffin => queue_coffin_rewards(state, owner, tier),
        TriggerEffect::ConjureSpear => {
            queue_conjure_spear_rewards(state, owner, source_idx, tier);
        }
        TriggerEffect::MimicRod => queue_mimic_rod_rewards(state, owner, source_idx, tier),
        TriggerEffect::SimpleCurses => {
            queue_simple_curses_rewards(state, owner, source_idx, tier);
        }
        TriggerEffect::MidasDiary => trigger::trigger_midas_diary(state, owner, tier),
        TriggerEffect::BombWagon => trigger::trigger_bomb_wagon(state, owner, tier),
        TriggerEffect::Multitool => trigger::trigger_multitool(state, owner, tier),
        TriggerEffect::Launcher => trigger::trigger_launcher(state, owner, tier),
        TriggerEffect::Warhorn => trigger::trigger_warhorn(state, owner, tier, slot_index),
        TriggerEffect::TimePendant => trigger::trigger_time_pendant(state, owner, source_idx, tier),
        TriggerEffect::DreamCatcher => {
            trigger::trigger_dream_catcher(state, owner, source_idx, tier);
        }
        TriggerEffect::LostFragment => {
            trigger::trigger_lost_fragment(state, owner, source_idx, tier);
        }
        TriggerEffect::NaturesCall => trigger::trigger_natures_call(state, owner, source_idx, tier),
        TriggerEffect::ModernArchery => {
            trigger::trigger_modern_archery(state, owner, source_idx, tier);
        }
        TriggerEffect::FireOrb => trigger::trigger_fire_orb(state, owner, source_idx, tier),
        TriggerEffect::Wrench => trigger::trigger_wrench(state, owner, source_idx, tier),
        TriggerEffect::HowToGrow => trigger::trigger_how_to_grow(state, owner, source_idx, tier),
        TriggerEffect::ElvishOrb => trigger::trigger_elvish_orb(state, owner, source_idx, tier),
        TriggerEffect::BloodPact => trigger::trigger_blood_pact(state, owner, tier),
        TriggerEffect::Chopper if tier >= 3 => trigger::give_axes(state, owner, 16.0, 10.0),
        TriggerEffect::Dread => trigger::trigger_dread(state, owner, source_idx, tier),
        TriggerEffect::AmethystBow if tier >= 2 => {
            let roll = draws::int_range(
                state.rng.decision(crate::state::random::Cause::Effect),
                1,
                10,
            );
            outcome.bleed = if roll == 10 { 12.0 } else { 0.0 };
        }
        TriggerEffect::ArcaneCleaver => {
            // Star 2 never gives Shock.
            let outcomes = &ANY_DEBUFF[..by_star(tier, [3, 3, 3, 4])];
            let count = by_star(tier, [0, 0, 2, 4]);
            give_debuffs_from(state, owner, source_idx, outcomes, count);
        }
        TriggerEffect::ArcaneMace => {
            // Star 2 rolls among four outcomes. The last one is Shock, or nothing.
            let last = if quirks.has(GameQuirk::ArcaneMaceCanGiveNothing) {
                None
            } else {
                ANY_DEBUFF[3]
            };
            let outcomes = [ANY_DEBUFF[0], ANY_DEBUFF[1], ANY_DEBUFF[2], last];
            match tier {
                0 | 1 => {}
                2 => give_debuffs_from(state, owner, source_idx, &outcomes, 1),
                _ => give_random_debuffs(state, owner, source_idx, 2),
            }
        }
        TriggerEffect::ArcaneOrb => trigger::trigger_arcane_orb(state, owner, source_idx, tier),
        TriggerEffect::FairyOrb => trigger::trigger_fairy_orb(state, owner, source_idx, tier),
        TriggerEffect::Dragonbone => {
            let crit = state.tower(owner).items[source_idx].effective_crit();
            outcome.bonus_damage = crit * by_star(tier, [1.0, 2.0, 3.0, 5.0]);
        }
        TriggerEffect::DuskShield if tier >= 3 => {
            outcome.shield = start_of_combat::max_hp_share(state, owner);
        }
        TriggerEffect::GlassKnife if tier >= 3 => {
            let player_only = quirks.has(GameQuirk::GlassKnifeIgnoresOpponent);
            if owner == Side::Player || !player_only {
                trigger::trigger_pass_effects(state, owner);
            }
        }
        TriggerEffect::Icicle => trigger::trigger_icicle(state, owner, tier),
        TriggerEffect::IcyAxe => {
            let casts = by_star(tier, [0, 0, 1, 2]);
            trigger::trigger_first_cast_again(state, owner, source_idx, casts);
        }
        TriggerEffect::LightningToGo => {
            outcome.repeated_debuffs = match tier {
                0 | 1 => &[],
                2 => &[StatusKind::Shock; 1],
                _ => &[StatusKind::Shock; 3],
            };
        }
        TriggerEffect::Log if tier >= 3 => outcome.bonus_damage = 1000.0,
        TriggerEffect::MoonKnife if tier >= 3 => {
            let level_of = if quirks.has(GameQuirk::MoonKnifeUsesPlayerLevel) {
                Side::Player
            } else {
                owner
            };
            // Nothing without a known level.
            let level = state.tower(level_of).level.unwrap_or(0.0);
            state.tower_mut(owner).items[source_idx].base_damage += 2.0 * level;
        }
        TriggerEffect::MugOfBock => {
            outcome.self_poison = by_star(tier, [150.0, 175.0, 200.0, 200.0])
        }
        TriggerEffect::NoviceBlade => trigger::trigger_novice_blade(state, owner, tier),
        TriggerEffect::OpalKnife => {
            let casts = by_star(tier, [0, 0, 1, 4]);
            trigger::trigger_first_cast_again(state, owner, source_idx, casts);
        }
        TriggerEffect::PetalStaff if tier >= 3 => outcome.poison_triggers = 1,
        TriggerEffect::PoisonDagger if tier >= 3 => {
            outcome.repeated_debuffs = &[
                StatusKind::Poison,
                StatusKind::Bleed,
                StatusKind::Burn,
                StatusKind::Shock,
            ];
        }
        TriggerEffect::FrogIdol => type_buffs::trigger_frog_idol(state, owner, tier),
        TriggerEffect::RainbowRod if tier >= 3 => {
            type_buffs::trigger_rainbow_rod(state, owner, source_idx);
        }
        TriggerEffect::RechargeRod => trigger::trigger_recharge_rod(state, owner, source_idx, tier),
        TriggerEffect::RunicShield => trigger::trigger_runic_shield(state, owner, source_idx, tier),
        TriggerEffect::SanguineBlade if crit_mult > 1.0 => {
            let hit = scale_crit_value(damage(state), crit_mult);
            let bleed = if hit > 0.0 {
                state
                    .tower(CombatState::opposing_side(owner))
                    .statuses
                    .bleed
            } else {
                0.0
            };
            outcome.extra_lifesteals = by_star(tier, [1, 2, 3, 5]);
            outcome.lifesteal_damage = hit + bleed;
        }
        TriggerEffect::SilverLance => {
            let deals_15 = quirks.has(GameQuirk::SilverLanceDeals15);
            let star_two = if deals_15 { 15.0 } else { 10.0 };
            outcome.bonus_damage = by_star(tier, [0.0, 0.0, star_two, 30.0]);
        }
        TriggerEffect::Snowflakes if tier >= 3 => outcome.repeated_debuffs = &[StatusKind::Bleed],
        TriggerEffect::Stake => {
            let always = quirks.has(GameQuirk::StakeMultipliesWithoutCrit);
            let mult = if always {
                state.tower(owner).crit_multiplier()
            } else {
                crit_mult
            };
            outcome.extra_lifesteals = by_star(tier, [0, 0, 1, 4]);
            outcome.lifesteal_damage = scale_crit_value(damage(state), mult);
        }
        TriggerEffect::Toxins => outcome.poison_triggers = by_star(tier, [1, 2, 3, 4]),
        TriggerEffect::Trident => outcome.bleed_hits = by_star(tier, [0, 0, 1, 3]),
        TriggerEffect::VenomRing if tier >= 3 => outcome.repeated_debuffs = &[StatusKind::Poison],
        TriggerEffect::Whetstone => {
            let stones = by_star(tier, [1, 2, 3, 0]);
            state.tower_mut(owner).items[source_idx].trigger_count += stones;
        }
        _ => {}
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CombatEngine;
    use crate::config::SimConfig;
    use crate::effects::modifier::slot_grid_pos;
    use oakentower_records::{
        BoardSnapshot, InitialState, ItemSnapshot, Observed, PrngSnapshot, SlotSnapshot,
    };
    use oakentower_rng::Well512;

    fn prng(seed: u32) -> PrngSnapshot {
        let (words, cursor) = Well512::seeded(seed).snapshot();
        PrngSnapshot {
            words: Observed::Observed(words),
            cursor: Observed::Observed(cursor as u8),
            saved_seed: Observed::Observed(seed),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn item(
        id: u64,
        slug: &str,
        slot: u16,
        tier_1based: u8,
        cd: f64,
        dmg: f64,
        crit: f64,
        tags: Vec<(&str, f64)>,
    ) -> ItemSnapshot {
        ItemSnapshot {
            instance_id: id,
            slug: slug.to_owned(),
            slot_index: slot,
            tier: tier_1based,
            cooldown: cd,
            base_cooldown: cd,
            damage: dmg,
            crit_percent: crit,
            ..ItemSnapshot::default()
        }
        .with_stats(tags)
    }

    fn board(hp: f64, slots: &[u16], items: Vec<ItemSnapshot>) -> BoardSnapshot {
        BoardSnapshot {
            hp,
            max_hp: hp,
            slots: slots
                .iter()
                .map(|&index| SlotSnapshot {
                    index,
                    ..SlotSnapshot::default()
                })
                .collect(),
            items,
            ..BoardSnapshot::default()
        }
    }

    fn make_state(player: BoardSnapshot, opponent: BoardSnapshot) -> CombatState {
        let init = InitialState {
            room_speed: 60,
            speedup: 2,
            day: Observed::Unavailable,
            encounter_kind: Observed::Unavailable,
            packs: Observed::Unavailable,
            frame_times: Vec::new(),
            prng: prng(7),
            player,
            opponent,
            particle_carry: Observed::Unavailable,
        };
        CombatEngine::from_initial(&init, None, SimConfig::default())
            .expect("engine builds")
            .state
    }

    #[test]
    fn slot_grid_pos_maps_canonical_zero_based_indices() {
        assert_eq!(slot_grid_pos(Side::Player, 0), Some((0, 0)));
        assert_eq!(slot_grid_pos(Side::Player, 1), Some((0, 1)));
        assert_eq!(slot_grid_pos(Side::Player, 2), Some((1, 0)));
        assert_eq!(slot_grid_pos(Side::Player, 3), Some((1, 1)));
        assert_eq!(slot_grid_pos(Side::Player, 4), Some((2, 0)));
        assert_eq!(slot_grid_pos(Side::Player, 5), Some((2, 1)));
        assert_eq!(slot_grid_pos(Side::Opponent, 0), Some((0, 0)));
        assert_eq!(slot_grid_pos(Side::Opponent, 5), Some((2, 1)));
        assert_eq!(slot_grid_pos(Side::Player, 6), None);
        assert_eq!(slot_grid_pos(Side::Opponent, 7), None);
    }

    #[test]
    fn tier_is_decoded_one_based_to_zero_based_star() {
        let mut p = board(
            100.0,
            &[1, 2],
            vec![
                item(1, "wildfire", 1, 1, 3.0, 0.0, 0.0, vec![("burn", 4.0)]),
                item(2, "wildfire", 2, 4, 3.0, 0.0, 0.0, vec![("burn", 32.0)]),
            ],
        );
        p.items[0].slot_index = 1;
        let state = make_state(p, board(100.0, &[], vec![]));
        let star0 = state
            .player
            .items
            .iter()
            .find(|i| i.instance_id == 1)
            .unwrap();
        let star3 = state
            .player
            .items
            .iter()
            .find(|i| i.instance_id == 2)
            .unwrap();
        assert_eq!(star0.tier, 0);
        assert_eq!(star3.tier, 3);
    }

    #[test]
    fn bomb_wagon_refills_bombs_and_triggers_at_star_three() {
        let p = board(
            1000.0,
            &[0, 1, 2],
            vec![
                item(1, "bomb_wagon", 0, 3, 5.0, 0.0, 0.0, vec![("charges", 3.0)]),
                item(
                    2,
                    "heavy_bomb",
                    1,
                    3,
                    5.0,
                    100.0,
                    0.0,
                    vec![("charges", 0.0)],
                ),
                item(3, "cannon", 2, 1, 5.0, 10.0, 0.0, vec![("charges", 0.0)]),
            ],
        );
        let mut state = make_state(board(1000.0, &[], vec![]), p);
        let wagon_idx = state
            .opponent
            .items
            .iter()
            .position(|i| &*i.slug == "bomb_wagon")
            .unwrap();
        apply_on_trigger_effect(&mut state, Side::Opponent, wagon_idx, 1.0);
        let bomb = state
            .opponent
            .items
            .iter()
            .find(|i| &*i.slug == "heavy_bomb")
            .unwrap();
        let cannon = state
            .opponent
            .items
            .iter()
            .find(|i| &*i.slug == "cannon")
            .unwrap();
        assert_eq!(bomb.charges_left, Some(2.0));
        assert_eq!(cannon.charges_left, Some(0.0));
        assert!(!bomb.cast_queue.is_armed());

        state.opponent.items[wagon_idx].tier = 3;
        apply_on_trigger_effect(&mut state, Side::Opponent, wagon_idx, 1.0);
        let bomb = state
            .opponent
            .items
            .iter()
            .find(|i| &*i.slug == "heavy_bomb")
            .unwrap();
        assert_eq!(bomb.charges_left, Some(5.0));
        assert!(bomb.cast_queue.is_armed());
    }

    #[test]
    fn launcher_reaches_one_more_bow_per_star() {
        // (tier, triggered Bows, damage gain)
        for (tier, count, gain) in [(1, 1, 0.0), (2, 2, 0.0), (3, 3, 2.0), (4, 4, 10.0)] {
            let mut items = vec![item(1, "launcher", 0, tier, 6.0, 30.0, 0.0, vec![])];
            for slot in 1..6 {
                let id = u64::from(slot) + 1;
                items.push(item(id, "regular_bow", slot, 1, 3.0, 5.0, 0.0, vec![]));
            }
            let mut state = make_state(
                board(1000.0, &[0, 1, 2, 3, 4, 5], items),
                board(1000.0, &[], vec![]),
            );
            state
                .player
                .items
                .iter_mut()
                .for_each(|it| it.has_bow_tag = true);
            let launcher = state
                .player
                .items
                .iter()
                .position(|it| &*it.slug == "launcher");
            apply_on_trigger_effect(&mut state, Side::Player, launcher.unwrap(), 1.0);
            let hit: Vec<_> = (state.player.items.iter())
                .filter(|it| it.cast_queue.is_armed())
                .collect();
            assert_eq!(hit.len(), count, "tier {tier}");
            assert!(hit.iter().all(|it| &*it.slug != "launcher"));
            assert!(hit.iter().all(|it| it.base_damage == 5.0 + gain));
        }
    }

    #[test]
    fn launcher_samples_without_replacement_and_excludes_self() {
        let p = board(
            1000.0,
            &[1, 2],
            vec![
                item(1, "launcher", 1, 2, 6.0, 30.0, 0.0, vec![]),
                item(
                    2,
                    "molten_bow",
                    2,
                    1,
                    3.0,
                    5.0,
                    0.0,
                    vec![("multicast", 2.0)],
                ),
            ],
        );
        let mut state = make_state(p, board(1000.0, &[], vec![]));
        for it in &mut state.player.items {
            if &*it.slug == "molten_bow" || &*it.slug == "launcher" {
                it.has_bow_tag = true;
            }
        }
        let launcher_idx = state
            .player
            .items
            .iter()
            .position(|i| &*i.slug == "launcher")
            .unwrap();
        apply_on_trigger_effect(&mut state, Side::Player, launcher_idx, 1.0);
        let bow = state
            .player
            .items
            .iter()
            .find(|i| &*i.slug == "molten_bow")
            .unwrap();
        let launcher = state
            .player
            .items
            .iter()
            .find(|i| &*i.slug == "launcher")
            .unwrap();
        assert!(bow.cast_queue.is_armed());
        assert_eq!(bow.cast_queue.queued_casts, 2);
        assert!(!launcher.cast_queue.is_armed());
    }

    #[test]
    fn warhorn_scales_adjacent_items_by_crit_and_stacks() {
        let p = board(
            1000.0,
            &[2, 3],
            vec![
                item(1, "regular_bow", 2, 2, 2.5, 16.0, 80.0, vec![]),
                item(2, "warhorn", 3, 2, 8.0, 0.0, 0.0, vec![]),
            ],
        );
        let mut state = make_state(p, board(1000.0, &[], vec![]));
        let horn_idx = state
            .player
            .items
            .iter()
            .position(|i| &*i.slug == "warhorn")
            .unwrap();
        apply_on_trigger_effect(&mut state, Side::Player, horn_idx, 1.0);
        apply_on_trigger_effect(&mut state, Side::Player, horn_idx, 1.0);
        let bow = state
            .player
            .items
            .iter()
            .find(|i| &*i.slug == "regular_bow")
            .unwrap();
        assert_eq!(bow.damage_bonus, 320.0);
    }

    #[test]
    fn time_pendant_reduces_cooldown_below_on_opponent_slots() {
        let o = board(
            1000.0,
            &[1, 3],
            vec![
                item(1, "time_pendant", 1, 1, 2.0, 0.0, 0.0, vec![]),
                item(2, "staff_of_zeus", 3, 1, 5.0, 0.0, 0.0, vec![]),
            ],
        );
        let mut state = make_state(board(1000.0, &[], vec![]), o);
        let staff_before = state
            .opponent
            .items
            .iter()
            .find(|i| &*i.slug == "staff_of_zeus")
            .unwrap()
            .cooldown_timer
            .unwrap();
        let pendant_idx = state
            .opponent
            .items
            .iter()
            .position(|i| &*i.slug == "time_pendant")
            .unwrap();
        apply_on_trigger_effect(&mut state, Side::Opponent, pendant_idx, 1.0);
        let staff_after = state
            .opponent
            .items
            .iter()
            .find(|i| &*i.slug == "staff_of_zeus")
            .unwrap()
            .cooldown_timer
            .unwrap();
        assert!((staff_before - staff_after - 30.0).abs() < 1e-9);
    }

    #[test]
    fn dream_catcher_star_three_restarts_a_slower_item_at_one_second_of_game_time() {
        let p = board(
            1000.0,
            &[0, 2],
            vec![
                item(1, "staff_of_zeus", 0, 1, 5.0, 0.0, 0.0, vec![]),
                item(2, "dream_catcher", 2, 4, 3.0, 0.0, 0.0, vec![]),
            ],
        );
        let mut state = make_state(p, board(1000.0, &[], vec![]));
        let target_idx = state
            .player
            .items
            .iter()
            .position(|i| &*i.slug == "staff_of_zeus")
            .unwrap();
        state.player.items[target_idx].cooldown_timer = Some(2.0);
        let dc_idx = state
            .player
            .items
            .iter()
            .position(|i| &*i.slug == "dream_catcher")
            .unwrap();
        apply_on_trigger_effect(&mut state, Side::Player, dc_idx, 1.0);
        let staff = &state.player.items[target_idx];
        assert_eq!(staff.base_cooldown, 1.0);
        // One second of game time takes 30 ticks at 2x.
        assert_eq!(staff.active_cooldown, 0.5);
        assert_eq!(staff.cooldown_timer, Some(30.0));

        // An item that already has a one second cooldown is not restarted.
        state.player.items[target_idx].cooldown_timer = Some(2.0);
        apply_on_trigger_effect(&mut state, Side::Player, dc_idx, 1.0);
        assert_eq!(state.player.items[target_idx].cooldown_timer, Some(2.0));
    }

    #[test]
    fn lost_fragment_scales_slow_at_2x_and_increases_timer_immediately() {
        let p = board(
            1000.0,
            &[1, 3],
            vec![
                item(1, "regular_bow", 1, 1, 3.0, 10.0, 0.0, vec![]),
                item(2, "lost_fragment", 3, 1, 4.0, 0.0, 0.0, vec![]),
            ],
        );
        let mut state = make_state(p, board(1000.0, &[], vec![]));
        let lf_idx = state
            .player
            .items
            .iter()
            .position(|i| &*i.slug == "lost_fragment")
            .unwrap();
        let before_base = state.player.items[lf_idx].base_cooldown;
        let before_active = state.player.items[lf_idx].active_cooldown;
        let before_timer = state.player.items[lf_idx].cooldown_timer.unwrap();
        apply_on_trigger_effect(&mut state, Side::Player, lf_idx, 1.0);
        let lf = &state.player.items[lf_idx];
        assert_eq!(lf.base_cooldown, before_base);
        assert!((lf.active_cooldown - before_active - 2.0).abs() < 1e-9);
        assert!(
            (lf.cooldown_timer.unwrap() - before_timer - 2.0 * state.clock.rate()).abs() < 1e-9
        );
    }

    #[test]
    fn elvish_orb_below_star_three_clears_own_multicast() {
        let p = board(
            1000.0,
            &[3],
            vec![item(
                1,
                "elvish_orb",
                3,
                2,
                13.0,
                0.0,
                0.0,
                vec![("multicast", 3.0)],
            )],
        );
        let mut state = make_state(p, board(1000.0, &[], vec![]));
        let orb_idx = state
            .player
            .items
            .iter()
            .position(|i| &*i.slug == "elvish_orb")
            .unwrap();
        state.player.items[orb_idx].multicast_bonus = 2;
        apply_on_trigger_effect(&mut state, Side::Player, orb_idx, 1.0);
        assert_eq!(state.player.items[orb_idx].base_multicast, 0);
        assert_eq!(state.player.items[orb_idx].multicast_bonus, 0);
    }

    #[test]
    fn blazing_bull_converts_burn_to_own_shield_and_adds_tier_two_burn() {
        let p = board(
            1000.0,
            &[1, 2],
            vec![
                item(1, "wildfire", 1, 1, 1.0, 0.0, 0.0, vec![("burn", 4.0)]),
                item(
                    2,
                    "blazing_bull",
                    2,
                    3,
                    5.0,
                    0.0,
                    0.0,
                    vec![("shield", 10.0)],
                ),
            ],
        );
        let o = board(1000.0, &[], vec![]);
        let mut engine = CombatEngine::from_initial(
            &InitialState {
                room_speed: 60,
                speedup: 2,
                day: Observed::Unavailable,
                encounter_kind: Observed::Unavailable,
                packs: Observed::Unavailable,
                frame_times: Vec::new(),
                prng: prng(7),
                player: p,
                opponent: o,
                particle_carry: Observed::Unavailable,
            },
            None,
            SimConfig::default(),
        )
        .expect("engine builds");
        for tick in 1..=35 {
            engine.step_tick(tick);
        }
        assert_eq!(engine.state.player.health.shield, 0.0);
        assert_eq!(engine.state.opponent.statuses.burn, 9.0);
        let bull = engine
            .state
            .player
            .items
            .iter()
            .find(|i| &*i.slug == "blazing_bull")
            .unwrap();
        assert_eq!(bull.shield_bonus, 18.0);
        assert_eq!(bull.base_shield, 10.0);
    }

    #[test]
    fn cutlass_scales_from_hook_brass_knife_and_midas_diary() {
        let o = board(
            1000.0,
            &[0, 1, 2, 3],
            vec![
                item(1, "cutlass", 0, 2, 3.0, 100.0, 0.0, vec![]),
                item(2, "hook", 1, 1, 3.0, 10.0, 100.0, vec![]),
                item(3, "brass_knife", 2, 2, 3.0, 10.0, 0.0, vec![]),
                item(4, "midas_diary", 3, 2, 4.0, 0.0, 0.0, vec![]),
            ],
        );
        let p = board(1000.0, &[], vec![]);
        let mut state = CombatEngine::from_initial(
            &InitialState {
                room_speed: 60,
                speedup: 2,
                day: Observed::Unavailable,
                encounter_kind: Observed::Unavailable,
                packs: Observed::Unavailable,
                frame_times: Vec::new(),
                prng: prng(7),
                player: p,
                opponent: o,
                particle_carry: Observed::Unavailable,
            },
            None,
            SimConfig::default(),
        )
        .expect("engine builds")
        .state;
        for it in &mut state.opponent.items {
            it.has_dagger_tag = &*it.slug == "brass_knife";
        }

        let cutlass_idx = state
            .opponent
            .items
            .iter()
            .position(|i| &*i.slug == "cutlass")
            .unwrap();
        let hook_id = state
            .opponent
            .items
            .iter()
            .find(|i| &*i.slug == "hook")
            .unwrap()
            .instance_id;
        let bk_idx = state
            .opponent
            .items
            .iter()
            .position(|i| &*i.slug == "brass_knife")
            .unwrap();
        let md_idx = state
            .opponent
            .items
            .iter()
            .position(|i| &*i.slug == "midas_diary")
            .unwrap();

        // Hook (tier 1 / star 0) crit pays +2 gold -> Cutlass (tier 2 / star 1) gains 4 * 2 = +8.
        apply_on_crit_effect(&mut state, Side::Opponent, hook_id);
        assert_eq!(state.opponent.items[cutlass_idx].base_damage, 108.0);

        // Brass Knife (tier 2 / star 1) trigger pays +8 gold (and triggers Midas Diary +2 gold):
        // Cutlass gains 4 * (8 + 2) = +40 -> 148.
        apply_cast_listeners(&mut state, Side::Opponent, bk_idx);
        apply_on_trigger_effect(&mut state, Side::Opponent, bk_idx, 1.0);
        assert_eq!(state.opponent.items[cutlass_idx].base_damage, 148.0);

        // Second Brass Knife trigger pays +7 gold (and Midas Diary +2 gold):
        // Cutlass gains 4 * (7 + 2) = +36 -> 184.
        apply_cast_listeners(&mut state, Side::Opponent, bk_idx);
        apply_on_trigger_effect(&mut state, Side::Opponent, bk_idx, 1.0);
        assert_eq!(state.opponent.items[cutlass_idx].base_damage, 184.0);

        // Midas Diary own trigger pays +2 gold -> Cutlass gains 4 * 2 = +8 -> 192.
        apply_on_trigger_effect(&mut state, Side::Opponent, md_idx, 1.0);
        assert_eq!(state.opponent.items[cutlass_idx].base_damage, 192.0);
    }
}
