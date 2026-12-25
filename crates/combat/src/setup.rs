//! Builds [`CombatState`] strictly from [`oakentower_otfr::InitialState`].
//!
//! Never inspects `CombatFixture::events` or `CombatFixture::outcome`.

use std::fmt;
use std::num::NonZeroU32;

use oakentower_catalog::TypedItemCatalog;
use oakentower_model::{
    BoardSlot, SlotKind, Team, slot_position as model_slot_pos, tower_position,
};
use oakentower_otfr::{
    BoardSnapshot, EventKind, EventPhase, InitialState, ItemSnapshot, Observed, PrngSnapshot, Side,
};
use oakentower_rng::Well512;

use crate::accounting::PermanentStats;
use crate::config::SimConfig;
use crate::mechanics::activation::{
    SlotBuffKind, day_scaled_slot_stat, opening_result_guard_frames, setup_item_for_combat,
};
use crate::mechanics::cooldown::FreezeState;
use crate::mechanics::multicast::CastQueue;
use crate::mechanics::overtime::SuddenDeathState;
use crate::mechanics::projectile::{Point, ProjectileKind};
use crate::mechanics::targeting::ItemOrderKey;
use crate::state::{CombatItem, CombatState, TowerCombatState};
use crate::timeline::ordering::sort_tower_items;
use crate::timeline::tick::{Clock, Speed};
use crate::timeline::turns::item_rank;
use crate::trace::EventRecorder;

/// Default projectile scale when not specified by catalog metadata or `extra_tags`.
const DEFAULT_RANGED_SCALE: f64 = 1.0;

/// Errors returned when constructing [`CombatState`] from an [`InitialState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupError {
    InvalidRoomSpeed(u32),
    InvalidSpeedup(u8),
    InvalidPrngCursor(u8),
    MissingPrngState,
    UnknownItem(String),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRoomSpeed(v) => write!(f, "invalid room_speed: {v}"),
            Self::InvalidSpeedup(v) => write!(f, "invalid speedup: {v} (expected 1 or 2)"),
            Self::InvalidPrngCursor(c) => write!(f, "invalid PRNG cursor: {c} (expected < 16)"),
            Self::MissingPrngState => {
                f.write_str("PRNG state and saved_seed are both Unavailable in strict mode")
            }
            Self::UnknownItem(slug) => write!(f, "unknown item slug '{slug}' in catalog"),
        }
    }
}

impl std::error::Error for SetupError {}

/// Constructs a fresh [`CombatState`] and [`EventRecorder`] strictly from `initial`.
pub fn build_combat_state(
    initial: &InitialState,
    catalog: Option<&TypedItemCatalog>,
    config: &SimConfig,
) -> Result<(CombatState, EventRecorder), SetupError> {
    let room_speed = NonZeroU32::new(initial.room_speed)
        .ok_or(SetupError::InvalidRoomSpeed(initial.room_speed))?;
    let speed = match initial.speedup {
        1 => Speed::Normal,
        2 => Speed::Double,
        other => return Err(SetupError::InvalidSpeedup(other)),
    };
    let clock = Clock { room_speed, speed };
    let rng = restore_prng(&initial.prng, config.strict_unavailable)?;
    let day = initial.day.unwrap_or(1);

    let uses_one_based_indices = initial.opponent.items.iter().any(|i| i.slot_index >= 7)
        || initial.opponent.slots.iter().any(|s| s.index >= 7)
        || initial.player.items.iter().any(|i| i.slot_index == 6)
        || initial.player.slots.iter().any(|s| s.index == 6);

    let mut creation_seq = 0u64;
    let player = build_tower(
        Side::Player,
        &initial.player,
        day,
        clock,
        catalog,
        config.strict_unavailable,
        uses_one_based_indices,
        &mut creation_seq,
    )?;
    let opponent = build_tower(
        Side::Opponent,
        &initial.opponent,
        day,
        clock,
        catalog,
        config.strict_unavailable,
        uses_one_based_indices,
        &mut creation_seq,
    )?;

    let mut state = CombatState {
        clock,
        rng,
        tick: 0,
        order: 0,
        result_check_delay: opening_result_guard_frames(clock),
        in_combat: true,
        freeze_combat_timer: None,
        player,
        opponent,
        projectiles: Vec::new(),
        next_projectile_id: 1,
        sudden_death: SuddenDeathState::started(clock),
        sudden_death_tick_count: 0,
        winner: None,
        tie_breaker_used: false,
        events: Vec::new(),
    };

    let mut recorder = if config.record_events {
        EventRecorder::new()
    } else {
        EventRecorder::disabled()
    };
    recorder.set_tick(0);

    let (words, cursor) = state.rng.snapshot();
    let vitals = state.vital_snapshot();
    recorder.push(
        EventPhase::StartOfCombat,
        Side::Both,
        EventKind::PrngCheckpoint {
            words: Observed::Observed(words),
            cursor: Observed::Observed(cursor as u8),
        },
        vitals,
        vitals,
        cursor as u8,
    );
    state.order = recorder.next_order();

    Ok((state, recorder))
}

fn restore_prng(prng: &PrngSnapshot, strict_unavailable: bool) -> Result<Well512, SetupError> {
    match (prng.words, prng.cursor) {
        (Observed::Observed(words), Observed::Observed(cursor)) => {
            Well512::restore(words, usize::from(cursor))
                .ok_or(SetupError::InvalidPrngCursor(cursor))
        }
        _ => match prng.saved_seed {
            Observed::Observed(seed) => Ok(Well512::seeded(seed)),
            Observed::Unavailable => {
                if strict_unavailable {
                    Err(SetupError::MissingPrngState)
                } else {
                    Ok(Well512::seeded(0))
                }
            }
        },
    }
}

fn normalize_slot_index(side: Side, index: u16, uses_one_based_indices: bool) -> u16 {
    if !uses_one_based_indices {
        return index;
    }
    match side {
        Side::Opponent if (7..=12).contains(&index) => index - 7,
        Side::Player if (1..=6).contains(&index) => index - 1,
        _ => index,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_tower(
    side: Side,
    board: &BoardSnapshot,
    day: u16,
    clock: Clock,
    catalog: Option<&TypedItemCatalog>,
    strict_unavailable: bool,
    uses_one_based_indices: bool,
    creation_seq: &mut u64,
) -> Result<TowerCombatState, SetupError> {
    let team = match side {
        Side::Player => Team::Player,
        Side::Opponent => Team::Enemy,
        _ => Team::Player,
    };

    let mut tower = TowerCombatState::new(side, board.hp, board.max_hp, board.shield);

    for slot in &board.slots {
        let slot_index = normalize_slot_index(side, slot.index, uses_one_based_indices);
        let kind = SlotKind::parse(&slot.slot_kind);
        let pos = match slot.position {
            Observed::Observed(p) => p,
            Observed::Unavailable => {
                model_slot_pos(team, slot_index).unwrap_or_else(|| tower_position(team))
            }
        };
        tower.slots.push(BoardSlot {
            index: slot_index,
            kind,
            position: pos,
        });
    }

    let has_perk = |id: &str| {
        board
            .perks
            .iter()
            .any(|p| p.trim().eq_ignore_ascii_case(id))
    };
    tower.heal_can_crit = has_perk("perk4");
    tower.shield_can_crit = has_perk("perk6");

    // Turnbound Ring has every Type of the items in its tower.
    let tower_types: Vec<String> = board
        .items
        .iter()
        .filter_map(|item| catalog?.item_def(&item.slug))
        .flat_map(|def| def.tags.clone())
        .collect();

    for item in &board.items {
        let seq = *creation_seq;
        *creation_seq = creation_seq.saturating_add(1);
        let slot_index = normalize_slot_index(side, item.slot_index, uses_one_based_indices);
        let combat_item = build_item(
            side,
            team,
            item,
            slot_index,
            &tower.slots,
            day,
            clock,
            catalog,
            strict_unavailable,
            seq,
            &tower_types,
        )?;
        tower
            .damage_ledger
            .register(combat_item.instance_id, &combat_item.slug);
        tower.items.push(combat_item);
    }

    sort_tower_items(&mut tower.items);
    Ok(tower)
}

#[allow(clippy::too_many_arguments)]
fn build_item(
    side: Side,
    team: Team,
    snap: &ItemSnapshot,
    slot_index: u16,
    slots: &[BoardSlot],
    day: u16,
    clock: Clock,
    catalog: Option<&TypedItemCatalog>,
    strict_unavailable: bool,
    creation_order: u64,
    tower_types: &[String],
) -> Result<CombatItem, SetupError> {
    let def = catalog.and_then(|c| c.item_def(&snap.slug));
    if catalog.is_some() && def.is_none() && strict_unavailable {
        return Err(SetupError::UnknownItem(snap.slug.clone()));
    }

    let slot_entry = slots.iter().find(|s| s.index == slot_index);
    let slot_kind = slot_entry
        .map(|s| s.kind.clone())
        .unwrap_or(SlotKind::Normal);

    let position = match snap.position {
        Observed::Observed((x, y)) => Point { x, y },
        Observed::Unavailable => {
            let (x, y) = slot_entry
                .map(|s| s.position)
                .or_else(|| model_slot_pos(team, slot_index))
                .unwrap_or_else(|| tower_position(team));
            Point { x, y }
        }
    };

    let tag_val = |key: &str| -> Option<f64> {
        snap.extra_tags
            .iter()
            .find(|t| t.key == key)
            .map(|t| t.value)
    };

    // ItemSnapshot::tier is 1-based (1..=4 => stars 0..=3); clamp 0 safely to 0.
    let tier = snap.tier.saturating_sub(1).min(3);
    let star_stats = def.map(|d| &d.star_stats[usize::from(tier)]);

    let activation_priority = tag_val("activation_priority")
        .map(|v| v.max(0.0) as u32)
        .or_else(|| def.and_then(|d| d.activation_priority.map(|idx| idx.get())))
        .unwrap_or(u32::MAX);

    let is_ranged = tag_val("ranged")
        .map(|v| v > 0.0)
        .or_else(|| def.map(|d| d.is_ranged()))
        .unwrap_or(false);

    let mut tags = def.map(|d| d.tags.clone()).unwrap_or_default();
    if snap.slug == "turnbound_ring" {
        for tag in tower_types {
            if !tags.contains(tag) {
                tags.push(tag.clone());
            }
        }
    }
    let has_type = |tag: &str| tags.iter().any(|t| t.eq_ignore_ascii_case(tag));
    let has_magic_tag = has_type("Magic") || has_type("Spell");
    let has_bow_tag = has_type("Bow");
    let has_dagger_tag = has_type("Dagger");
    let is_goblin = crate::effects::is_goblin_item(&snap.slug);

    let intrinsic_lifesteal =
        def.is_some_and(|d| d.intrinsic_lifesteal) || tag_val("lifesteal").is_some_and(|v| v > 0.0);

    let has_start_of_combat = crate::effects::has_start_of_combat_effect(&snap.slug, tier)
        || def.is_some_and(|d| d.has_start_of_combat)
        || tag_val("has_start_of_combat").is_some_and(|v| v > 0.0);

    let is_astral_hammer = snap.slug == "astral_hammer";

    let (projectile_kind, projectile_base_speed, projectile_scale) = if is_ranged {
        let cat_proj = def.and_then(|d| d.projectile.as_ref());
        let kind = cat_proj
            .and_then(|p| ProjectileKind::from_slug(&p.kind))
            .unwrap_or_else(|| infer_projectile_kind(&snap.slug));
        let speed = tag_val("projectile_speed")
            .or_else(|| cat_proj.map(|p| p.base_speed))
            .unwrap_or_else(|| infer_projectile_speed(&snap.slug, kind));
        let scale = tag_val("projectile_scale")
            .or_else(|| cat_proj.map(|p| p.scale))
            .unwrap_or_else(|| infer_projectile_scale(&snap.slug));
        (Some(kind), speed, scale)
    } else {
        (None, 0.0, 1.0)
    };

    let base_cooldown = if snap.base_cooldown > 0.0 {
        snap.base_cooldown
    } else if snap.cooldown > 0.0 {
        snap.cooldown
    } else {
        star_stats.map_or(0.0, |s| s.cooldown)
    };
    let starting_cooldown = if snap.cooldown > 0.0 {
        snap.cooldown
    } else {
        base_cooldown
    };

    let base_damage = snap.damage;
    let base_crit = snap.crit_percent;
    let base_shield = tag_val("shield").unwrap_or_else(|| star_stats.map_or(0.0, |s| s.shield));
    let base_heal = tag_val("heal").unwrap_or_else(|| star_stats.map_or(0.0, |s| s.heal));
    let base_bleed = tag_val("bleed").unwrap_or_else(|| star_stats.map_or(0.0, |s| s.bleed));
    let base_burn = tag_val("burn").unwrap_or_else(|| star_stats.map_or(0.0, |s| s.burn));
    let base_poison = tag_val("poison")
        .or_else(|| tag_val("poison_stacks"))
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.poison));
    let base_shock = tag_val("shock").unwrap_or_else(|| star_stats.map_or(0.0, |s| s.shock));
    let base_multicast = tag_val("multicast")
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.multicast))
        .max(0.0) as u32;
    let charges_left = tag_val("charges").or_else(|| star_stats.and_then(|s| s.charges));
    let lifesteal = tag_val("lifesteal").unwrap_or_else(|| star_stats.map_or(0.0, |s| s.lifesteal));

    let slot_buff = slot_kind_to_buff(&slot_kind, day);
    let setup = setup_item_for_combat(
        starting_cooldown,
        base_damage,
        is_ranged,
        has_magic_tag,
        slot_buff,
        clock,
    );

    let cooldown_timer = if starting_cooldown > 0.0 {
        Some(setup.cooldown_timer)
    } else {
        None
    };

    let rotation = match snap.rotation() {
        Observed::Observed(rotation) => rotation,
        Observed::Unavailable => crate::effects::default_rotation(&snap.slug),
    };

    let mut item = CombatItem {
        instance_id: snap.instance_id,
        slug: snap.slug.clone(),
        order_key: ItemOrderKey {
            turn_rank: item_rank(&snap.slug),
            activation_priority,
            creation_order,
        },
        side,
        slot_index,
        slot_kind,
        tier,
        position,
        rotation,
        tags,
        packs: def.map(|d| d.packs.clone()).unwrap_or_default(),
        rarity: def.map(|d| d.rarity.clone()).unwrap_or_default(),
        active: true,
        is_ranged,
        has_magic_tag,
        has_bow_tag,
        has_dagger_tag,
        is_goblin,
        intrinsic_lifesteal,
        has_start_of_combat,
        is_astral_hammer,
        projectile_kind,
        projectile_base_speed,
        projectile_scale,
        base_cooldown,
        active_cooldown: setup.active_cooldown,
        base_damage,
        damage_bonus: setup.damage_bonus,
        base_crit,
        crit_bonus: setup.crit_bonus,
        base_shield,
        shield_bonus: setup.shield_bonus,
        base_heal,
        heal_bonus: setup.heal_bonus,
        base_bleed,
        bleed_bonus: setup.bleed_bonus,
        base_burn,
        burn_bonus: setup.burn_bonus,
        base_poison,
        poison_bonus: setup.poison_bonus,
        base_shock,
        shock_bonus: setup.shock_bonus,
        base_multicast,
        multicast_bonus: setup.multicast_bonus.max(0.0) as u32,
        charges_left,
        unlimited_charges: false,
        lifesteal,
        cooldown_timer,
        soc_timer: Some(setup.soc_timer),
        cast_queue: CastQueue::new(),
        freeze: FreezeState::new(),
        multicast_cast_index: 0,
        brass_knife_gold: None,
        trigger_count: 0,
        starting_stats: PermanentStats::default(),
    };
    item.starting_stats = PermanentStats::of(&item);
    Ok(item)
}

fn slot_kind_to_buff(kind: &SlotKind, day: u16) -> SlotBuffKind {
    match kind {
        SlotKind::Bleed => SlotBuffKind::Bleed(2.0),
        SlotKind::Crit => SlotBuffKind::Crit(25.0),
        SlotKind::Burn => SlotBuffKind::Burn(day_scaled_slot_stat(day)),
        SlotKind::Poison => SlotBuffKind::Poison(day_scaled_slot_stat(day)),
        SlotKind::Heal => SlotBuffKind::Heal(kind.stat_value(day).unwrap_or(10.0)),
        SlotKind::Shield => SlotBuffKind::Shield(kind.stat_value(day).unwrap_or(10.0)),
        SlotKind::Shock => SlotBuffKind::Shock(2.0),
        SlotKind::Damage => SlotBuffKind::Damage(kind.stat_value(day).unwrap_or(8.0)),
        SlotKind::Multicast => SlotBuffKind::Multicast,
        SlotKind::Melee => SlotBuffKind::Melee,
        SlotKind::Magic => SlotBuffKind::Magic,
        SlotKind::Night => SlotBuffKind::Night,
        SlotKind::Time => SlotBuffKind::Time,
        _ => SlotBuffKind::None,
    }
}

fn infer_projectile_kind(slug: &str) -> ProjectileKind {
    match slug {
        "razorleaf" => ProjectileKind::Razorleaf,
        "skybolt" => ProjectileKind::Skybolt,
        "wicked_staff" => ProjectileKind::WickedStaff,
        "launcher" => ProjectileKind::ArcingArrow,
        "heavy_bomb" => ProjectileKind::Bomb,
        "arson_bomb" => ProjectileKind::ArsonBomb,
        "bio_bomb" => ProjectileKind::BioBomb,
        "home_brew" => ProjectileKind::HomeBrew,
        "dread" => ProjectileKind::FlippingShot,
        "bat_wing" => ProjectileKind::BatShot,
        _ => ProjectileKind::Arrow,
    }
}

fn infer_projectile_speed(slug: &str, kind: ProjectileKind) -> f64 {
    match slug {
        "war_bow" => 20.0,
        _ => kind.default_speed(),
    }
}

fn infer_projectile_scale(slug: &str) -> f64 {
    match slug {
        "war_bow" | "bat_wing" => 1.2,
        _ => DEFAULT_RANGED_SCALE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn war_bow_and_bat_wing_projectile_defaults() {
        let war_bow_kind = infer_projectile_kind("war_bow");
        assert_eq!(war_bow_kind, ProjectileKind::Arrow);
        assert_eq!(infer_projectile_speed("war_bow", war_bow_kind), 20.0);
        assert_eq!(infer_projectile_scale("war_bow"), 1.2);

        let bat_wing_kind = infer_projectile_kind("bat_wing");
        assert_eq!(bat_wing_kind, ProjectileKind::BatShot);
        assert_eq!(infer_projectile_speed("bat_wing", bat_wing_kind), 18.0);
        assert_eq!(infer_projectile_scale("bat_wing"), 1.2);

        let regular_bow_kind = infer_projectile_kind("regular_bow");
        assert_eq!(regular_bow_kind, ProjectileKind::Arrow);
        assert_eq!(
            infer_projectile_speed("regular_bow", regular_bow_kind),
            22.0
        );
        assert_eq!(infer_projectile_scale("regular_bow"), DEFAULT_RANGED_SCALE);
    }
}
