//! Per-item combat runtime state.

use crate::accounting::{ItemTotals, PermanentStats};
use crate::mechanics::activation::check_charge_gate;
use crate::mechanics::cooldown::{FreezeState, restart_cooldown_timer};
use crate::mechanics::multicast::CastQueue;
use crate::mechanics::projectile::{Point, ProjectileKind, SpriteBBox};
use crate::mechanics::targeting::ItemOrderKey;
use crate::timeline::tick::Clock;
use oakentower_model::{Rotation, SlotKind};
use oakentower_records::Side;

/// Runtime state of a single equipped item during combat.
#[derive(Debug, Clone)]
pub struct CombatItem {
    pub instance_id: u64,
    pub slug: String,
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
    pub tags: Vec<String>,
    /// Catalog packs, e.g. `Dark`. Empty without a catalog.
    pub packs: Vec<String>,
    /// Catalog rarity, e.g. `Common`. Empty without a catalog.
    pub rarity: String,
    pub active: bool,
    pub is_ranged: bool,
    pub has_magic_tag: bool,
    pub has_bow_tag: bool,
    pub has_dagger_tag: bool,
    pub intrinsic_lifesteal: bool,
    pub has_start_of_combat: bool,
    /// Whether the ability also acts on turns without a cast.
    pub acts_every_turn: bool,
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

impl CombatItem {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    pub fn in_pack(&self, pack: &str) -> bool {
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
            self.packs.push(theme.to_owned());
        }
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
        if self.tier < 2 && self.slug == "shardfang" {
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
        if self.tier < 2 && self.slug == "skybolt" {
            return 0.0;
        }
        self.base_shock + self.shock_bonus
    }

    /// Extra casts per activation. Elvish Orb cannot get any below star 3.
    pub fn bonus_multicast(&self) -> u32 {
        if self.tier < 3 && self.slug == "elvish_orb" {
            return 0;
        }
        self.base_multicast.saturating_add(self.multicast_bonus)
    }
}
