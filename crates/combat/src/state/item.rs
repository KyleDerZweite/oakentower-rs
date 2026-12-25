//! Per-item combat runtime state.

use crate::accounting::PermanentStats;
use crate::mechanics::cooldown::FreezeState;
use crate::mechanics::multicast::CastQueue;
use crate::mechanics::projectile::{Point, ProjectileKind};
use crate::mechanics::targeting::ItemOrderKey;
use oakentower_model::{Rotation, SlotKind};
use oakentower_otfr::Side;

/// Runtime state of a single equipped item during combat.
#[derive(Debug, Clone)]
pub struct CombatItem {
    pub instance_id: u64,
    pub slug: String,
    pub order_key: ItemOrderKey,
    pub side: Side,
    pub slot_index: u16,
    pub slot_kind: SlotKind,
    pub tier: u8,
    pub position: Point,
    /// Direction the item faces. Directional abilities target the slot it points at.
    pub rotation: Rotation,
    /// Catalog type tags, e.g. `Sword`. Empty without a catalog.
    pub tags: Vec<String>,
    /// Catalog packs, e.g. `Dark`. Empty without a catalog.
    pub packs: Vec<String>,
    pub active: bool,
    pub is_ranged: bool,
    pub has_magic_tag: bool,
    pub has_bow_tag: bool,
    pub has_dagger_tag: bool,
    pub is_goblin: bool,
    pub intrinsic_lifesteal: bool,
    pub has_start_of_combat: bool,
    pub is_astral_hammer: bool,
    pub projectile_kind: Option<ProjectileKind>,
    pub projectile_base_speed: f64,
    pub projectile_scale: f64,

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
    /// Permanent stats at the start of combat.
    pub starting_stats: PermanentStats,
}

impl CombatItem {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    pub fn in_pack(&self, pack: &str) -> bool {
        self.packs.iter().any(|p| p.eq_ignore_ascii_case(pack))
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

    pub fn effective_bleed(&self) -> f64 {
        self.base_bleed + self.bleed_bonus
    }

    pub fn effective_burn(&self) -> f64 {
        self.base_burn + self.burn_bonus
    }

    pub fn effective_poison(&self) -> f64 {
        self.base_poison + self.poison_bonus
    }

    pub fn effective_shock(&self) -> f64 {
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
