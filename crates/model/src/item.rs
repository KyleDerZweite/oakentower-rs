use crate::identifiers::ActivationPriority;
use crate::stats::ItemStats;

/// Primary attack category of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DamageType {
    Melee,
    Ranged,
}

/// Outline of a projectile image, used for hit checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteBBox {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub origin_x: i32,
    pub origin_y: i32,
}

/// Projectile spawn and collision metadata for ranged/projectile items.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectileDescriptor {
    pub kind: String,
    pub base_speed: f64,
    pub scale: f64,
    pub quadratic_tick_scale: bool,
    pub collision_radius: f64,
    pub bbox: SpriteBBox,
}

/// What a passed item gives the teammate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassStat {
    /// Discounted rerolls.
    CheapRerolls,
    /// Damage for each owned item.
    ItemDamage,
    /// Max HP, followed by a full heal.
    MaxHp,
    Gold,
    Xp,
}

/// Effect of a colored Shard, which is used up when it is passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassEffect {
    pub stat: PassStat,
    /// Amount without any Shard potency.
    pub base: u32,
    /// Added for each point of Shard potency of the teammate who receives it.
    pub per_potency: u32,
}

impl PassEffect {
    /// Amount for a teammate with this Shard potency. Max HP still has to respect the HP cap.
    pub fn amount(&self, potency: u32) -> u64 {
        u64::from(self.base) + u64::from(self.per_potency) * u64::from(potency)
    }
}

/// Typed definition of an Oaken Tower item.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDef {
    pub id: String,
    pub display_name: String,
    pub activation_priority: Option<ActivationPriority>,
    pub damage_type: Option<DamageType>,
    pub tags: Vec<String>,
    /// Packs the item belongs to, e.g. `Dark` or `Moon`.
    pub packs: Vec<String>,
    /// Shop rarity, e.g. `Common`. Empty if the record names none.
    pub rarity: String,
    pub intrinsic_lifesteal: bool,
    pub has_start_of_combat: bool,
    pub projectile: Option<ProjectileDescriptor>,
    pub star_stats: [ItemStats; 4],
    /// Ability text per star level. `None` when the item has no ability at that level.
    pub abilities: [Option<String>; 4],
    /// Only colored Shards have one.
    pub pass_effect: Option<PassEffect>,
}

impl ItemDef {
    /// Retrieve the base stats for star tier `0..=3`.
    pub fn stats_for_star(&self, star: u8) -> Option<&ItemStats> {
        self.star_stats.get(usize::from(star))
    }

    /// Whether copies combine into a higher star level. Colored Shards never do.
    pub fn can_merge(&self) -> bool {
        self.pass_effect.is_none()
    }

    /// Case-insensitive tag membership check.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    /// Whether the item qualifies for Magic slots (`Magic` or `Spell` tag).
    pub fn is_magic(&self) -> bool {
        self.has_tag("Magic") || self.has_tag("Spell")
    }

    pub fn is_ranged(&self) -> bool {
        matches!(self.damage_type, Some(DamageType::Ranged))
    }

    pub fn is_melee(&self) -> bool {
        matches!(self.damage_type, Some(DamageType::Melee))
    }
}
