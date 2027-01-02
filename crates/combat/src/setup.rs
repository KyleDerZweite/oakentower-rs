//! Builds [`CombatState`] strictly from [`oakentower_records::InitialState`].
//!
//! Never inspects `FightRecord::events` or `FightRecord::outcome`.

use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

use oakentower_catalog::TypedItemCatalog;
use oakentower_model::{
    BoardSlot, ItemDef, SLOT_COUNT, SlotKind, Team, slot_position as model_slot_pos, tower_position,
};
use oakentower_records::{
    BoardSnapshot, EventKind, EventPhase, InitialState, ItemSnapshot, Observed, PrngSnapshot, Side,
};
use oakentower_rng::Well512;

use crate::accounting::{ItemTotals, PermanentStats};
use crate::config::SimConfig;
use crate::mechanics::activation::{
    SlotBuffKind, opening_result_guard_frames, setup_item_for_combat,
};
use crate::mechanics::cooldown::FreezeState;
use crate::mechanics::flight::{FlightProfile, drawn_outline, flight_profile};
use crate::mechanics::multicast::CastQueue;
use crate::mechanics::overtime::SuddenDeathState;
use crate::mechanics::projectile::{Point, ProjectileKind};
use crate::mechanics::targeting::ItemOrderKey;
use crate::quirks::GameQuirk;
use crate::state::{
    CombatItem, CombatItemProfile, CombatState, ProjectileProfile, TowerCombatState,
};
use crate::status::BASE_SHOCK_DAMAGE;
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
    /// Slots count from 0 (top left) to 5 (bottom right) on each side.
    InvalidSlot(u16),
    /// Each tower has at most 6 item slots.
    TooManyItems(usize),
    UnknownPack(String),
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
            Self::InvalidSlot(v) => write!(f, "invalid slot index: {v} (expected 0 to 5)"),
            Self::TooManyItems(n) => {
                write!(f, "too many items on one tower: {n} (expected at most 6)")
            }
            Self::UnknownPack(pack) => write!(f, "unknown pack '{pack}'"),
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
    let clock = Clock {
        room_speed,
        speed,
        quirks: config.quirks,
    };
    let rng = restore_prng(&initial.prng, config.strict_unavailable)?;
    let day = initial.day.unwrap_or(1);

    check_slots(&initial.player)?;
    check_slots(&initial.opponent)?;
    let (player_order, opponent_order) = creation_orders(&initial.player, &initial.opponent);
    let mut player = build_tower(
        Side::Player,
        &initial.player,
        day,
        clock,
        catalog,
        config.strict_unavailable,
        &player_order,
    )?;
    let mut opponent = build_tower(
        Side::Opponent,
        &initial.opponent,
        day,
        clock,
        catalog,
        config.strict_unavailable,
        &opponent_order,
    )?;

    // Each tower takes the Shock damage of its enemy.
    opponent.shock_damage = starting_shock_damage(&initial.player, day);
    player.shock_damage = starting_shock_damage(&initial.opponent, day);

    let mut state = CombatState {
        clock,
        rng: rng.into(),
        tick: 0,
        order: 0,
        result_check_delay: opening_result_guard_frames(clock),
        in_combat: true,
        exact_visuals: config.exact_visuals,
        freeze_combat_timer: None,
        player,
        opponent,
        run_packs: initial
            .packs
            .as_ref()
            .into_option()
            .cloned()
            .unwrap_or_default()
            .into(),
        transform_pools: None,
        day,
        next_creation_order: (initial.player.items.len() + initial.opponent.items.len()) as u64,
        order_changed: false,
        projectiles: Vec::new(),
        next_projectile_id: 1,
        sudden_death: SuddenDeathState::started(clock),
        sudden_death_tick_count: 0,
        winner: None,
        tie_breaker_used: false,
        events: Vec::new(),
    };

    let recorder = if config.record_events {
        let mut recorder = EventRecorder::new();
        recorder.set_tick(0);
        let (words, cursor) = state.rng.snapshot();
        let vitals = state.vital_snapshot();
        recorder.push(
            EventPhase::StartOfCombat,
            Side::Both,
            || EventKind::PrngCheckpoint {
                words: Observed::Observed(words),
                cursor: Observed::Observed(cursor as u8),
            },
            vitals,
            vitals,
            cursor as u8,
        );
        state.order = recorder.next_order();
        recorder
    } else {
        EventRecorder::disabled()
    };

    Ok((state, recorder))
}

/// Damage of each Shock trigger `board` causes. Without a recorded value, the Electric perk
/// (`perk12`) adds 5 from day 3.
fn starting_shock_damage(board: &BoardSnapshot, day: u16) -> f64 {
    let electric = board.has_encounter("perk12") && day >= 3;
    let bonus = if electric { 5.0 } else { 0.0 };
    board.shock_damage.unwrap_or(BASE_SHOCK_DAMAGE + bonus)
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

/// Rejects boards with more than 6 items or slot indices outside of `0..=5`.
fn check_slots(board: &BoardSnapshot) -> Result<(), SetupError> {
    if board.items.len() > usize::from(SLOT_COUNT) {
        return Err(SetupError::TooManyItems(board.items.len()));
    }
    let items = board.items.iter().map(|item| item.slot_index);
    let mut indices = items.chain(board.slots.iter().map(|slot| slot.index));
    match indices.find(|&index| index >= SLOT_COUNT) {
        Some(index) => Err(SetupError::InvalidSlot(index)),
        None => Ok(()),
    }
}

/// Creation order of the items of both boards.
///
/// It follows the lists, but copies of an item swap places so that the lowest instance ID, which
/// is the oldest copy, comes first. Copies with a missing (0) or shared ID keep their places.
fn creation_orders(player: &BoardSnapshot, opponent: &BoardSnapshot) -> (Vec<u64>, Vec<u64>) {
    let p_len = player.items.len();
    let total = p_len + opponent.items.len();
    let mut order: Vec<u64> = (0..total as u64).collect();
    let item_at = |i: usize| -> &ItemSnapshot {
        if i < p_len {
            &player.items[i]
        } else {
            &opponent.items[i - p_len]
        }
    };
    let mut places = Vec::new();
    let mut by_age = Vec::new();
    for first in 0..total {
        let first_item = item_at(first);
        // Skip if we already handled this slug, or if no later item shares it.
        if (0..first).any(|i| item_at(i).slug == first_item.slug)
            || !((first + 1)..total).any(|i| item_at(i).slug == first_item.slug)
        {
            continue;
        }
        places.clear();
        let mut has_zero = false;
        for i in first..total {
            let candidate = item_at(i);
            if candidate.slug == first_item.slug {
                if candidate.instance_id == 0 {
                    has_zero = true;
                    break;
                }
                places.push(i);
            }
        }
        if has_zero {
            continue;
        }
        by_age.clear();
        by_age.extend_from_slice(&places);
        by_age.sort_by_key(|&i| item_at(i).instance_id);
        for (&copy, &place) in by_age.iter().zip(&places) {
            order[copy] = place as u64;
        }
    }
    let opponent_order = order.split_off(p_len);
    (order, opponent_order)
}

/// Effective day used to scale a slot's default stat bonus.
///
/// The player's Toxic perk (`perk3`) shifts default Poison slot scaling ahead by one day from day
/// 7 onward.
pub fn effective_slot_day(kind: &SlotKind, day: u16, has_toxic: bool) -> u16 {
    if *kind == SlotKind::Poison && has_toxic && day >= 7 {
        day.saturating_add(1)
    } else {
        day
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
    creation_order: &[u64],
) -> Result<TowerCombatState, SetupError> {
    let team = match side {
        Side::Player => Team::Player,
        Side::Opponent => Team::Enemy,
        _ => Team::Player,
    };

    let mut tower = TowerCombatState::new(side, board.hp, board.max_hp, board.shield);

    for slot in &board.slots {
        let kind = match &slot.slot_kind {
            Observed::Observed(kind) => SlotKind::parse(kind),
            Observed::Unavailable => SlotKind::Normal,
        };
        let pos = match slot.position {
            Observed::Observed(p) => p,
            Observed::Unavailable => {
                model_slot_pos(team, slot.index).unwrap_or_else(|| tower_position(team))
            }
        };
        tower.slots.push(BoardSlot {
            index: slot.index,
            kind,
            position: pos,
        });
    }

    tower.level = board.level.map(f64::from).into_option();
    tower.heal_can_crit = board.has_encounter("perk4");
    tower.shield_can_crit = board.has_encounter("perk6");
    let toxic_player = side == Side::Player && board.has_encounter("perk3");

    for (item, &order) in board.items.iter().zip(creation_order) {
        let def = catalog.and_then(|c| c.get(&item.slug));
        if catalog.is_some() && def.is_none() && strict_unavailable {
            return Err(SetupError::UnknownItem(item.slug.clone()));
        }
        let slot_stat = board
            .slots
            .iter()
            .find(|slot| slot.index == item.slot_index)
            .and_then(|slot| slot.stat.into_option());
        let slot_entry = tower.slots.iter().find(|s| s.index == item.slot_index);
        let slot_day = slot_entry.map_or(day, |s| effective_slot_day(&s.kind, day, toxic_player));
        let combat_item = build_item(
            side,
            team,
            item,
            slot_stat,
            &tower.slots,
            slot_day,
            clock,
            def,
            order,
        );
        tower
            .damage_ledger
            .register(combat_item.instance_id, Arc::clone(&combat_item.slug));
        tower.items.push(combat_item);
    }

    sort_tower_items(&mut tower.items);
    crate::effects::share_types_with_turnbound_rings(&mut tower.items);
    tower.refresh_item_caches();
    Ok(tower)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_item(
    side: Side,
    team: Team,
    snap: &ItemSnapshot,
    slot_stat: Option<f64>,
    slots: &[BoardSlot],
    day: u16,
    clock: Clock,
    def: Option<&ItemDef>,
    creation_order: u64,
) -> CombatItem {
    let slot_entry = slots.iter().find(|s| s.index == snap.slot_index);
    let slot_kind = slot_entry
        .map(|s| s.kind.clone())
        .unwrap_or(SlotKind::Normal);

    let position = match snap.position {
        Observed::Observed((x, y)) => Point { x, y },
        Observed::Unavailable => {
            let (x, y) = slot_entry
                .map(|s| s.position)
                .or_else(|| model_slot_pos(team, snap.slot_index))
                .unwrap_or_else(|| tower_position(team));
            Point { x, y }
        }
    };

    let extra = |key: &str| -> Option<f64> {
        if snap.extra_tags.is_empty() {
            return None;
        }
        snap.extra_tags
            .iter()
            .find(|t| t.key == key)
            .map(|t| t.value)
    };
    let stats = &snap.stats;

    // ItemSnapshot::tier is 1-based (1..=4 => stars 0..=3); clamp 0 safely to 0.
    let tier = snap.tier.saturating_sub(1).min(3);
    let star_stats = def.map(|d| &d.star_stats[usize::from(tier)]);

    let activation_priority = extra("activation_priority")
        .map(|v| v.max(0.0) as u32)
        .or_else(|| def.and_then(|d| d.activation_priority.map(|idx| idx.get())))
        .unwrap_or(u32::MAX);

    let is_ranged = stats
        .ranged
        .into_option()
        .map(|v| v > 0.0)
        .or_else(|| def.map(|d| d.is_ranged()))
        .unwrap_or(false);

    let mut tags = def.map(|d| d.tags.clone()).unwrap_or_default();
    let mut packs = match def {
        Some(def) => def.packs.clone(),
        None => crate::effects::known_pack(&snap.slug)
            .map(|pack| vec![pack.to_owned()])
            .unwrap_or_default(),
    };
    // Thematic Types are kept with the packs, classes with the tags.
    let granted = snap.granted_tags.as_ref().into_option();
    for tag in granted.into_iter().flatten() {
        if let Some(theme) = crate::effects::theme(tag) {
            if !packs.iter().any(|pack| pack == theme) {
                packs.push(theme.to_owned());
            }
        } else if !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            tags.push(tag.clone());
        }
    }
    let has_type = |tag: &str| tags.iter().any(|t| t.eq_ignore_ascii_case(tag));
    let has_magic_tag = has_type("Magic") || has_type("Spell");
    let has_bow_tag = has_type("Bow");
    let has_dagger_tag = has_type("Dagger");

    // An observed value wins, because an item can have lost the Lifesteal of its catalog entry.
    let intrinsic_lifesteal = match stats.lifesteal.into_option() {
        Some(observed) => observed >= 1.0,
        None => def.is_some_and(|d| d.intrinsic_lifesteal),
    };

    let has_start_of_combat = crate::effects::has_start_of_combat_effect(&snap.slug, tier)
        || def.is_some_and(|d| d.has_start_of_combat)
        || extra("has_start_of_combat").is_some_and(|v| v > 0.0);

    let projectile = if is_ranged {
        let metadata = def.and_then(|d| d.projectile.as_ref());
        let calibrated = flight_profile(&snap.slug);
        let kind = metadata
            .and_then(|p| ProjectileKind::from_slug(&p.kind))
            .or(calibrated.map(|p| p.kind))
            .unwrap_or(ProjectileKind::Arrow);
        // The calibration only holds for its own kind of projectile.
        let profile = calibrated
            .filter(|p| p.kind == kind)
            .unwrap_or_else(|| FlightProfile::of_kind(kind));
        let base_speed = extra("projectile_speed")
            .or_else(|| metadata.map(|p| p.base_speed))
            .unwrap_or(profile.speed);
        let mut scale = extra("projectile_scale")
            .or_else(|| metadata.map(|p| p.scale))
            .unwrap_or(DEFAULT_RANGED_SCALE);
        let mut hit_distance = profile.hit_distance;
        let half_size = profile.half_size;
        let mut bbox = None;
        if clock.quirks.has(GameQuirk::SpinChangesHitDistance) {
            let outline = drawn_outline(&snap.slug, kind);
            scale = outline.scale;
            hit_distance = kind.outline_radius();
            bbox = Some(outline.bbox);
        }
        Some(ProjectileProfile {
            kind,
            base_speed,
            scale,
            hit_distance,
            half_size,
            bbox,
        })
    } else {
        None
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
    let base_shield = stats
        .shield
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.shield));
    let base_heal = stats
        .heal
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.heal));
    let base_bleed = stats
        .bleed
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.bleed));
    let base_burn = stats
        .burn
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.burn));
    let base_poison = stats
        .poison
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.poison));
    let base_shock = stats
        .shock
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.shock));
    let base_multicast = stats
        .multicast
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.multicast))
        .max(0.0) as u32;
    let max_charges = stats.max_charges.into_option();
    let catalog_charges = star_stats.and_then(|s| s.charges);
    let charges_left = stats
        .charges
        .into_option()
        .or(max_charges)
        .or(catalog_charges);
    // A used item can start below its capacity, one with gained capacity above the catalog.
    let max_charges =
        max_charges.or_else(|| charges_left.map(|left| left.max(catalog_charges.unwrap_or(left))));
    let lifesteal = stats
        .lifesteal
        .into_option()
        .unwrap_or_else(|| star_stats.map_or(0.0, |s| s.lifesteal));

    let slot_buff = slot_kind_to_buff(&slot_kind, day, slot_stat);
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

    let rotation = match snap.rotation {
        Observed::Observed(rotation) => rotation,
        Observed::Unavailable => crate::effects::default_rotation(&snap.slug),
    };

    let stone_stacks = stats
        .stacks
        .into_option()
        .filter(|_| snap.slug == "whetstone");
    let vitality_charges = if slot_kind == SlotKind::Vitality {
        4
    } else {
        0
    };

    let pack_mask = crate::state::item::compute_pack_mask(&packs);
    let tag_mask = crate::state::item::compute_tag_mask(&tags);
    let profile = Arc::new(CombatItemProfile {
        slot_stat,
        tags,
        rarity: def.map(|d| d.rarity.clone()).unwrap_or_default(),
        projectile,
        created_tick: None,
        buy_price: stats.price.into_option(),
        starting_stats: PermanentStats::default(),
    });
    let mut item = CombatItem {
        instance_id: snap.instance_id,
        slug: Arc::from(snap.slug.as_str()),
        order_key: ItemOrderKey {
            turn_rank: item_rank(&snap.slug),
            activation_priority,
            creation_order,
        },
        side,
        slot_index: snap.slot_index,
        slot_kind,
        tier,
        position,
        rotation,
        packs: Arc::new(packs),
        profile,
        active: true,
        is_ranged,
        has_magic_tag,
        has_bow_tag,
        has_dagger_tag,
        intrinsic_lifesteal,
        has_start_of_combat,
        acts_every_turn: crate::effects::acts_every_turn(&snap.slug),
        trigger_effect: crate::effects::TriggerEffect::from_slug(&snap.slug),
        effect_flags: crate::effects::item_effect_flags(&snap.slug),
        reaction_mask: crate::effects::item_reaction_mask(&snap.slug),
        pack_mask,
        tag_mask,
        keeps_short_cooldown: false,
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
        max_charges,
        lifesteal,
        cooldown_timer,
        soc_timer: Some(setup.soc_timer + crate::effects::start_of_combat_delay(&snap.slug, clock)),
        cast_queue: CastQueue::new(),
        freeze: FreezeState::new(),
        multicast_cast_index: 0,
        brass_knife_gold: None,
        trigger_count: stone_stacks.unwrap_or(0.0) as u32,
        casts: 0,
        shots_since_turn: 0,
        seen_casts: 0,
        vitality_charges,
        totals: ItemTotals::default(),
    };
    Arc::make_mut(&mut item.profile).starting_stats = PermanentStats::of(&item);
    item
}

/// An observed `stat` replaces the usual bonus of the slot.
fn slot_kind_to_buff(kind: &SlotKind, day: u16, stat: Option<f64>) -> SlotBuffKind {
    let bonus = stat.or_else(|| kind.stat_value(day)).unwrap_or(0.0);
    match kind {
        SlotKind::Bleed => SlotBuffKind::Bleed(bonus),
        SlotKind::Crit => SlotBuffKind::Crit(bonus),
        SlotKind::Burn => SlotBuffKind::Burn(bonus),
        SlotKind::Poison => SlotBuffKind::Poison(bonus),
        SlotKind::Heal => SlotBuffKind::Heal(bonus),
        SlotKind::Shield => SlotBuffKind::Shield(bonus),
        SlotKind::Shock => SlotBuffKind::Shock(bonus),
        SlotKind::Damage => SlotBuffKind::Damage(bonus),
        SlotKind::Multicast => SlotBuffKind::Multicast,
        SlotKind::Melee => SlotBuffKind::Melee,
        SlotKind::Magic => SlotBuffKind::Magic,
        SlotKind::Night => SlotBuffKind::Night,
        SlotKind::Time => SlotBuffKind::Time,
        _ => SlotBuffKind::None,
    }
}
