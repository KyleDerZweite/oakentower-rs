//! Per-item combat runtime state.

use std::fmt;
use std::sync::Arc;

use crate::accounting::{ItemTotals, PermanentStats};
use crate::effects::{EFFECT_ELVISH_ORB, EFFECT_SHARDFANG, EFFECT_SKYBOLT, TriggerEffect};
use crate::mechanics::activation::check_charge_gate;
use crate::mechanics::cooldown::{FreezeState, restart_cooldown_timer};
use crate::mechanics::multicast::CastQueue;
use crate::mechanics::projectile::{Point, ProjectileKind, SpriteBBox};
use crate::mechanics::targeting::ItemOrderKey;
use crate::timeline::tick::Clock;
use oakentower_model::{Rotation, SlotKind};
use oakentower_records::Side;

const PACK_CUSTOM_BIT: u16 = 1 << 15;
const TAG_CUSTOM_BIT: u16 = 1 << 15;

#[inline]
pub(crate) fn pack_bit(pack: &str) -> Option<u16> {
    let shift = match pack.as_bytes() {
        b"Arcane" | b"arcane" => 0,
        b"Crystal" | b"crystal" => 1,
        b"Dark" | b"dark" => 2,
        b"Elven" | b"elven" => 3,
        b"Flame" | b"flame" => 4,
        b"Frosty" | b"frosty" => 5,
        b"Holy" | b"holy" => 6,
        b"Moon" | b"moon" => 7,
        b"Witch" | b"witch" => 8,
        b"Storm" | b"storm" => 9,
        b"Dragon" | b"dragon" => 10,
        b"Goblin" | b"goblin" => 11,
        b"Fairy" | b"fairy" => 12,
        b"Vampire" | b"vampire" => 13,
        b"Neutral" | b"neutral" => 14,
        _ => {
            if pack.eq_ignore_ascii_case("Arcane") {
                0
            } else if pack.eq_ignore_ascii_case("Crystal") {
                1
            } else if pack.eq_ignore_ascii_case("Dark") {
                2
            } else if pack.eq_ignore_ascii_case("Elven") {
                3
            } else if pack.eq_ignore_ascii_case("Flame") {
                4
            } else if pack.eq_ignore_ascii_case("Frosty") {
                5
            } else if pack.eq_ignore_ascii_case("Holy") {
                6
            } else if pack.eq_ignore_ascii_case("Moon") {
                7
            } else if pack.eq_ignore_ascii_case("Witch") {
                8
            } else if pack.eq_ignore_ascii_case("Storm") {
                9
            } else if pack.eq_ignore_ascii_case("Dragon") {
                10
            } else if pack.eq_ignore_ascii_case("Goblin") {
                11
            } else if pack.eq_ignore_ascii_case("Fairy") {
                12
            } else if pack.eq_ignore_ascii_case("Vampire") {
                13
            } else if pack.eq_ignore_ascii_case("Neutral") {
                14
            } else {
                return None;
            }
        }
    };
    Some(1u16 << shift)
}

#[inline]
fn tag_bit(tag: &str) -> Option<u16> {
    let shift = match tag.as_bytes() {
        b"Sword" | b"sword" => 0,
        b"Card" | b"card" => 1,
        b"Spell" | b"spell" => 2,
        b"Shield" | b"shield" => 3,
        b"Mace" | b"mace" => 4,
        b"Axe" | b"axe" => 5,
        b"Spear" | b"spear" => 6,
        b"Bow" | b"bow" => 7,
        b"Dagger" | b"dagger" => 8,
        b"Magic" | b"magic" => 9,
        _ => {
            if tag.eq_ignore_ascii_case("Sword") {
                0
            } else if tag.eq_ignore_ascii_case("Card") {
                1
            } else if tag.eq_ignore_ascii_case("Spell") {
                2
            } else if tag.eq_ignore_ascii_case("Shield") {
                3
            } else if tag.eq_ignore_ascii_case("Mace") {
                4
            } else if tag.eq_ignore_ascii_case("Axe") {
                5
            } else if tag.eq_ignore_ascii_case("Spear") {
                6
            } else if tag.eq_ignore_ascii_case("Bow") {
                7
            } else if tag.eq_ignore_ascii_case("Dagger") {
                8
            } else if tag.eq_ignore_ascii_case("Magic") {
                9
            } else {
                return None;
            }
        }
    };
    Some(1u16 << shift)
}

pub(crate) fn compute_pack_mask(packs: &[String]) -> u16 {
    let mut mask = 0u16;
    for pack in packs {
        mask |= pack_bit(pack).unwrap_or(PACK_CUSTOM_BIT);
    }
    mask
}

pub(crate) fn compute_tag_mask(tags: &[String]) -> u16 {
    let mut mask = 0u16;
    for tag in tags {
        mask |= tag_bit(tag).unwrap_or(TAG_CUSTOM_BIT);
    }
    mask
}

/// Runtime state of a single equipped item during combat.
#[derive(Clone)]
pub struct CombatItem {
    pub instance_id: u64,
    pub slug: Arc<str>,
    pub order_key: ItemOrderKey,
    pub side: Side,
    pub slot_index: u16,
    pub slot_kind: SlotKind,
    /// Observed bonus of the slot. `None` for the usual one of the day.
    pub slot_stat: Option<f64>,
    pub tier: u8,
    pub position: Point,
    /// Direction the item faces. Directional abilities target the slot it points at.
    pub rotation: Rotation,
    /// Catalog type tags, e.g. `Sword`. Empty without a catalog.
    pub tags: Arc<Vec<String>>,
    /// Catalog packs, e.g. `Dark`. Empty without a catalog.
    pub packs: Arc<Vec<String>>,
    /// Catalog rarity, e.g. `Common`. Empty without a catalog.
    pub rarity: Arc<str>,
    pub active: bool,
    pub is_ranged: bool,
    pub has_magic_tag: bool,
    pub has_bow_tag: bool,
    pub has_dagger_tag: bool,
    pub intrinsic_lifesteal: bool,
    pub has_start_of_combat: bool,
    /// Whether the ability also acts on turns without a cast.
    pub acts_every_turn: bool,
    /// Pre-resolved custom trigger dispatch tag (derived strictly from `slug`).
    pub(crate) trigger_effect: TriggerEffect,
    /// Pre-resolved slug-only effect flags.
    pub(crate) effect_flags: u16,
    /// Pre-resolved signal mask of reactions this slug can respond to.
    pub(crate) reaction_mask: u8,
    /// Precomputed bitmask of known `packs` (with `PACK_CUSTOM_BIT` for unknown names).
    pub(crate) pack_mask: u16,
    /// Precomputed bitmask of known `tags` (with `TAG_CUSTOM_BIT` for unknown names).
    pub(crate) tag_mask: u16,
    /// Astral Hammer keeps a cooldown of 0.5 s for the rest of the fight.
    pub keeps_short_cooldown: bool,
    pub projectile_kind: Option<ProjectileKind>,
    pub projectile_base_speed: f64,
    pub projectile_scale: f64,
    pub projectile_hit_distance: f64,
    pub projectile_half_size: f64,
    pub projectile_bbox: Option<SpriteBBox>,

    // Base + per-combat temp stats
    pub base_cooldown: f64,
    pub active_cooldown: f64,
    pub base_damage: f64,
    pub damage_bonus: f64,
    pub base_crit: f64,
    pub crit_bonus: f64,
    pub base_shield: f64,
    pub shield_bonus: f64,
    pub base_heal: f64,
    pub heal_bonus: f64,
    pub base_bleed: f64,
    pub bleed_bonus: f64,
    pub base_burn: f64,
    pub burn_bonus: f64,
    pub base_poison: f64,
    pub poison_bonus: f64,
    pub base_shock: f64,
    pub shock_bonus: f64,
    pub base_multicast: u32,
    pub multicast_bonus: u32,
    pub charges_left: Option<f64>,
    /// Charge capacity. `None` for items without Charges.
    pub max_charges: Option<f64>,
    pub lifesteal: f64,

    // Runtime timers & queues
    /// Cooldown countdown (`None` for passive items or after combat ends).
    pub cooldown_timer: Option<f64>,
    /// Start-of-combat trigger countdown.
    pub soc_timer: Option<f64>,
    /// Multicast beat timer, queued casts, and activation state.
    pub cast_queue: CastQueue,
    /// Active freeze countdown.
    pub freeze: FreezeState,
    /// Index of the current multicast cast.
    pub multicast_cast_index: u16,
    /// Remaining per-trigger gold payout for Brass Knife (lazily initialized on first trigger).
    pub brass_knife_gold: Option<u32>,
    /// Casts counted by "every N triggers" abilities.
    pub trigger_count: u32,
    /// Casts in this fight.
    pub casts: u32,
    /// Projectiles fired since the item's last turn.
    pub shots_since_turn: u32,
    /// Casts of the faced item that Goobert already reacted to.
    pub seen_casts: u32,
    /// Tick on which Wild Magic created the item. `None` for items from the start of the fight.
    pub created_tick: Option<u32>,
    /// Price the item is bought for. `None` if unknown.
    pub buy_price: Option<f64>,
    /// Heals of this item that still raise max HP. Only a Vitality Slot gives any.
    pub vitality_charges: u32,
    /// Permanent stats at the start of combat.
    pub starting_stats: PermanentStats,
    /// Totals for the result screen.
    pub totals: ItemTotals,
}

impl fmt::Debug for CombatItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Exhaustive destructuring ensures any new field must be listed here.
        let Self {
            instance_id,
            slug,
            order_key,
            side,
            slot_index,
            slot_kind,
            slot_stat,
            tier,
            position,
            rotation,
            tags,
            packs,
            rarity,
            active,
            is_ranged,
            has_magic_tag,
            has_bow_tag,
            has_dagger_tag,
            intrinsic_lifesteal,
            has_start_of_combat,
            acts_every_turn,
            keeps_short_cooldown,
            projectile_kind,
            projectile_base_speed,
            projectile_scale,
            projectile_hit_distance,
            projectile_half_size,
            projectile_bbox,
            base_cooldown,
            active_cooldown,
            base_damage,
            damage_bonus,
            base_crit,
            crit_bonus,
            base_shield,
            shield_bonus,
            base_heal,
            heal_bonus,
            base_bleed,
            bleed_bonus,
            base_burn,
            burn_bonus,
            base_poison,
            poison_bonus,
            base_shock,
            shock_bonus,
            base_multicast,
            multicast_bonus,
            charges_left,
            max_charges,
            lifesteal,
            cooldown_timer,
            soc_timer,
            cast_queue,
            freeze,
            multicast_cast_index,
            brass_knife_gold,
            trigger_count,
            casts,
            shots_since_turn,
            seen_casts,
            created_tick,
            buy_price,
            vitality_charges,
            starting_stats,
            totals,
            // Derived caches omitted so Debug reflects pure simulation state.
            trigger_effect: _,
            effect_flags: _,
            reaction_mask: _,
            pack_mask: _,
            tag_mask: _,
        } = self;
        f.debug_struct("CombatItem")
            .field("instance_id", instance_id)
            .field("slug", slug)
            .field("order_key", order_key)
            .field("side", side)
            .field("slot_index", slot_index)
            .field("slot_kind", slot_kind)
            .field("slot_stat", slot_stat)
            .field("tier", tier)
            .field("position", position)
            .field("rotation", rotation)
            .field("tags", tags)
            .field("packs", packs)
            .field("rarity", rarity)
            .field("active", active)
            .field("is_ranged", is_ranged)
            .field("has_magic_tag", has_magic_tag)
            .field("has_bow_tag", has_bow_tag)
            .field("has_dagger_tag", has_dagger_tag)
            .field("intrinsic_lifesteal", intrinsic_lifesteal)
            .field("has_start_of_combat", has_start_of_combat)
            .field("acts_every_turn", acts_every_turn)
            .field("keeps_short_cooldown", keeps_short_cooldown)
            .field("projectile_kind", projectile_kind)
            .field("projectile_base_speed", projectile_base_speed)
            .field("projectile_scale", projectile_scale)
            .field("projectile_hit_distance", projectile_hit_distance)
            .field("projectile_half_size", projectile_half_size)
            .field("projectile_bbox", projectile_bbox)
            .field("base_cooldown", base_cooldown)
            .field("active_cooldown", active_cooldown)
            .field("base_damage", base_damage)
            .field("damage_bonus", damage_bonus)
            .field("base_crit", base_crit)
            .field("crit_bonus", crit_bonus)
            .field("base_shield", base_shield)
            .field("shield_bonus", shield_bonus)
            .field("base_heal", base_heal)
            .field("heal_bonus", heal_bonus)
            .field("base_bleed", base_bleed)
            .field("bleed_bonus", bleed_bonus)
            .field("base_burn", base_burn)
            .field("burn_bonus", burn_bonus)
            .field("base_poison", base_poison)
            .field("poison_bonus", poison_bonus)
            .field("base_shock", base_shock)
            .field("shock_bonus", shock_bonus)
            .field("base_multicast", base_multicast)
            .field("multicast_bonus", multicast_bonus)
            .field("charges_left", charges_left)
            .field("max_charges", max_charges)
            .field("lifesteal", lifesteal)
            .field("cooldown_timer", cooldown_timer)
            .field("soc_timer", soc_timer)
            .field("cast_queue", cast_queue)
            .field("freeze", freeze)
            .field("multicast_cast_index", multicast_cast_index)
            .field("brass_knife_gold", brass_knife_gold)
            .field("trigger_count", trigger_count)
            .field("casts", casts)
            .field("shots_since_turn", shots_since_turn)
            .field("seen_casts", seen_casts)
            .field("created_tick", created_tick)
            .field("buy_price", buy_price)
            .field("vitality_charges", vitality_charges)
            .field("starting_stats", starting_stats)
            .field("totals", totals)
            .finish()
    }
}

impl CombatItem {
    #[inline]
    pub fn has_tag(&self, tag: &str) -> bool {
        if let Some(bit) = tag_bit(tag) {
            return self.tag_mask & bit != 0;
        }
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    #[inline]
    pub fn in_pack(&self, pack: &str) -> bool {
        if let Some(bit) = pack_bit(pack) {
            return self.pack_mask & bit != 0;
        }
        self.packs.iter().any(|p| p.eq_ignore_ascii_case(pack))
    }

    /// Thematic Types, i.e. every pack except `Neutral`.
    pub fn themes(&self) -> impl Iterator<Item = &str> {
        self.packs
            .iter()
            .map(String::as_str)
            .filter(|pack| !pack.eq_ignore_ascii_case("Neutral"))
    }

    /// Adds a thematic Type unless the item already has it.
    pub fn add_theme(&mut self, theme: &str) {
        if !self.in_pack(theme) {
            self.pack_mask |= pack_bit(theme).unwrap_or(PACK_CUSTOM_BIT);
            Arc::make_mut(&mut self.packs).push(theme.to_owned());
        }
    }

    pub(crate) fn refresh_pack_mask(&mut self) {
        self.pack_mask = compute_pack_mask(&self.packs);
    }

    /// Number of Types: the item's own class, such as `Bow`, and its thematic Types.
    pub fn type_count(&self) -> usize {
        let classes = self.tags.iter().filter(|tag| !self.in_pack(tag)).count();
        classes + self.themes().count()
    }

    /// Whether the item can be cast.
    pub fn has_charge(&self) -> bool {
        check_charge_gate(self.charges_left)
    }

    /// Puts a running cooldown back to its full length.
    pub fn hold_cooldown(&mut self, clock: Clock) {
        if self.cooldown_timer.is_some() {
            self.cooldown_timer = Some(restart_cooldown_timer(self.active_cooldown, clock));
        }
    }

    /// Permanently raises the Charge capacity and adds the new Charges.
    pub fn add_max_charges(&mut self, count: f64) {
        for charges in [&mut self.charges_left, &mut self.max_charges] {
            *charges = Some(charges.unwrap_or(0.0) + count);
        }
    }

    pub fn effective_damage(&self) -> f64 {
        self.base_damage + self.damage_bonus
    }

    pub fn effective_crit(&self) -> f64 {
        self.base_crit + self.crit_bonus
    }

    pub fn effective_shield(&self) -> f64 {
        self.base_shield + self.shield_bonus
    }

    pub fn effective_heal(&self) -> f64 {
        self.base_heal + self.heal_bonus
    }

    /// Shardfang cannot get Bleed below star 2.
    pub fn effective_bleed(&self) -> f64 {
        if self.effect_flags & EFFECT_SHARDFANG != 0 && self.tier < 2 {
            return 0.0;
        }
        self.base_bleed + self.bleed_bonus
    }

    pub fn effective_burn(&self) -> f64 {
        self.base_burn + self.burn_bonus
    }

    pub fn effective_poison(&self) -> f64 {
        self.base_poison + self.poison_bonus
    }

    /// Skybolt cannot gain Shock below star 2.
    pub fn effective_shock(&self) -> f64 {
        if self.effect_flags & EFFECT_SKYBOLT != 0 && self.tier < 2 {
            return 0.0;
        }
        self.base_shock + self.shock_bonus
    }

    /// Extra casts per activation. Elvish Orb cannot get any below star 3.
    pub fn bonus_multicast(&self) -> u32 {
        if self.effect_flags & EFFECT_ELVISH_ORB != 0 && self.tier < 3 {
            return 0;
        }
        self.base_multicast.saturating_add(self.multicast_bonus)
    }
}
