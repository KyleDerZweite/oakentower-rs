//! All projectile kinds and their fixed values.

use super::curve::CurveKind;
use crate::timeline::tick::Clock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileFamily {
    Curve,
    Linear,
    Wave,
    Lerp,
    DragAccel,
}

/// Projectile kinds, grouped by motion family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectileKind {
    // Curved
    ArcingArrow,
    Skybolt,
    Artillery,
    Razorleaf,
    WickedStaff,
    Bomb,
    ArsonBomb,
    BioBomb,
    HomeBrew,
    ThrownBottle,
    // Linear
    Arrow,
    BatShot,
    DragonShot,
    HeavyArrow,
    StormShot,
    Dagger,
    ShadowOrb,
    Ice,
    GlowingOrb,
    FallingShot,
    BurstOrb,
    Rainbow,
    StraightSkybolt,
    SpinningBomb,
    // Wavy
    WaveOrb,
    Wasp,
    // Easing toward a target speed
    Bite,
    HomingOrb,
    FlutteringShot,
    FlippingShot,
    Wind,
    // Acceleration or drag
    Banana,
    Card,
    Hex,
    Moon,
    Snowflake,
    Star,
    AcceleratingShot,
}

impl ProjectileKind {
    pub const ALL: [Self; 38] = [
        Self::ArcingArrow,
        Self::Skybolt,
        Self::Artillery,
        Self::Razorleaf,
        Self::WickedStaff,
        Self::Bomb,
        Self::ArsonBomb,
        Self::BioBomb,
        Self::HomeBrew,
        Self::ThrownBottle,
        Self::Arrow,
        Self::BatShot,
        Self::DragonShot,
        Self::HeavyArrow,
        Self::StormShot,
        Self::Dagger,
        Self::ShadowOrb,
        Self::Ice,
        Self::GlowingOrb,
        Self::FallingShot,
        Self::BurstOrb,
        Self::Rainbow,
        Self::StraightSkybolt,
        Self::SpinningBomb,
        Self::WaveOrb,
        Self::Wasp,
        Self::Bite,
        Self::HomingOrb,
        Self::FlutteringShot,
        Self::FlippingShot,
        Self::Wind,
        Self::Banana,
        Self::Card,
        Self::Hex,
        Self::Moon,
        Self::Snowflake,
        Self::Star,
        Self::AcceleratingShot,
    ];

    pub const fn family(self) -> ProjectileFamily {
        match self {
            Self::ArcingArrow
            | Self::Skybolt
            | Self::Artillery
            | Self::Razorleaf
            | Self::WickedStaff
            | Self::Bomb
            | Self::ArsonBomb
            | Self::BioBomb
            | Self::HomeBrew
            | Self::ThrownBottle => ProjectileFamily::Curve,
            Self::Arrow
            | Self::BatShot
            | Self::DragonShot
            | Self::HeavyArrow
            | Self::StormShot
            | Self::Dagger
            | Self::ShadowOrb
            | Self::Ice
            | Self::GlowingOrb
            | Self::FallingShot
            | Self::BurstOrb
            | Self::Rainbow
            | Self::StraightSkybolt
            | Self::SpinningBomb => ProjectileFamily::Linear,
            Self::WaveOrb | Self::Wasp => ProjectileFamily::Wave,
            Self::Bite
            | Self::HomingOrb
            | Self::FlutteringShot
            | Self::FlippingShot
            | Self::Wind => ProjectileFamily::Lerp,
            Self::Banana
            | Self::Card
            | Self::Hex
            | Self::Moon
            | Self::Snowflake
            | Self::Star
            | Self::AcceleratingShot => ProjectileFamily::DragAccel,
        }
    }

    pub const fn curve_kind(self) -> Option<CurveKind> {
        match self {
            Self::ArcingArrow => Some(CurveKind::ArcingArrow),
            Self::Skybolt => Some(CurveKind::Skybolt),
            Self::Artillery => Some(CurveKind::Artillery),
            Self::Razorleaf => Some(CurveKind::Razorleaf),
            Self::WickedStaff => Some(CurveKind::WickedStaff),
            Self::Bomb => Some(CurveKind::Bomb),
            Self::ArsonBomb => Some(CurveKind::ArsonBomb),
            Self::BioBomb => Some(CurveKind::BioBomb),
            Self::HomeBrew => Some(CurveKind::HomeBrew),
            Self::ThrownBottle => Some(CurveKind::ThrownBottle),
            _ => None,
        }
    }

    /// Launch speed of a kind when an item does not set its own.
    ///
    /// Curved kinds count progress along the curve, all others pixels per 1/120 s.
    pub const fn default_speed(self) -> f64 {
        match self.curve_kind() {
            Some(curve) => curve.base_increment(),
            None => 22.0,
        }
    }

    /// Hit distance of a kind when an item does not set its own.
    pub const fn collision_radius(self) -> f64 {
        match self {
            Self::HomeBrew | Self::ThrownBottle | Self::SpinningBomb => 10.0,
            Self::StraightSkybolt | Self::HomingOrb => 20.0,
            Self::HeavyArrow => 40.0,
            // Calibrated with the flight times of recorded bolts.
            Self::Artillery => 43.0,
            Self::Wasp => 50.0,
            Self::WaveOrb => 70.0,
            _ => 30.0,
        }
    }

    /// Hit distance of a kind that is tested with its drawn outline.
    pub const fn outline_radius(self) -> f64 {
        match self {
            // The calibrated distance of `Artillery` already includes its outline.
            Self::Artillery => 30.0,
            _ => self.collision_radius(),
        }
    }

    /// Launch speed and scale of the kinds that do not take them from their item.
    pub fn fixed_launch(self, clock: Clock) -> Option<(f64, f64)> {
        match self {
            // The launch speed grows with the square of the tick scale.
            Self::Razorleaf => Some((0.015 * clock.tick_scale(), 1.5)),
            Self::ThrownBottle => Some((0.012, 1.0)),
            _ => None,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::ArcingArrow => "arcing_arrow",
            Self::Skybolt => "skybolt",
            Self::Artillery => "artillery",
            Self::Razorleaf => "razorleaf",
            Self::WickedStaff => "wicked_staff",
            Self::Bomb => "bomb",
            Self::ArsonBomb => "arson_bomb",
            Self::BioBomb => "bio_bomb",
            Self::HomeBrew => "home_brew",
            Self::ThrownBottle => "thrown_bottle",
            Self::Arrow => "arrow",
            Self::BatShot => "bat_shot",
            Self::DragonShot => "dragon_shot",
            Self::HeavyArrow => "heavy_arrow",
            Self::StormShot => "storm_shot",
            Self::Dagger => "dagger",
            Self::ShadowOrb => "shadow_orb",
            Self::Ice => "ice",
            Self::GlowingOrb => "glowing_orb",
            Self::FallingShot => "falling_shot",
            Self::BurstOrb => "burst_orb",
            Self::Rainbow => "rainbow",
            Self::StraightSkybolt => "straight_skybolt",
            Self::SpinningBomb => "spinning_bomb",
            Self::WaveOrb => "wave_orb",
            Self::Wasp => "wasp",
            Self::Bite => "bite",
            Self::HomingOrb => "homing_orb",
            Self::FlutteringShot => "fluttering_shot",
            Self::FlippingShot => "flipping_shot",
            Self::Wind => "wind",
            Self::Banana => "banana",
            Self::Card => "card",
            Self::Hex => "hex",
            Self::Moon => "moon",
            Self::Snowflake => "snowflake",
            Self::Star => "star",
            Self::AcceleratingShot => "accelerating_shot",
        }
    }

    pub fn from_slug(name: &str) -> Option<Self> {
        Some(match name {
            "arcing_arrow" => Self::ArcingArrow,
            "skybolt" => Self::Skybolt,
            "artillery" => Self::Artillery,
            "razorleaf" => Self::Razorleaf,
            "wicked_staff" => Self::WickedStaff,
            "bomb" => Self::Bomb,
            "arson_bomb" => Self::ArsonBomb,
            "bio_bomb" => Self::BioBomb,
            "home_brew" => Self::HomeBrew,
            "thrown_bottle" => Self::ThrownBottle,
            "arrow" => Self::Arrow,
            "bat_shot" => Self::BatShot,
            "dragon_shot" => Self::DragonShot,
            "heavy_arrow" => Self::HeavyArrow,
            "storm_shot" => Self::StormShot,
            "dagger" => Self::Dagger,
            "shadow_orb" => Self::ShadowOrb,
            "ice" => Self::Ice,
            "glowing_orb" => Self::GlowingOrb,
            "falling_shot" => Self::FallingShot,
            "burst_orb" => Self::BurstOrb,
            "rainbow" => Self::Rainbow,
            "straight_skybolt" => Self::StraightSkybolt,
            "spinning_bomb" => Self::SpinningBomb,
            "wave_orb" => Self::WaveOrb,
            "wasp" => Self::Wasp,
            "bite" => Self::Bite,
            "homing_orb" => Self::HomingOrb,
            "fluttering_shot" => Self::FlutteringShot,
            "flipping_shot" => Self::FlippingShot,
            "wind" => Self::Wind,
            "banana" => Self::Banana,
            "card" => Self::Card,
            "hex" => Self::Hex,
            "moon" => Self::Moon,
            "snowflake" => Self::Snowflake,
            "star" => Self::Star,
            "accelerating_shot" => Self::AcceleratingShot,
            _ => return None,
        })
    }

    /// True if collision impact selects a random hit effect variant.
    pub const fn chooses_hit_effect_on_collision(self) -> bool {
        matches!(
            self,
            Self::ArcingArrow
                | Self::Arrow
                | Self::BatShot
                | Self::DragonShot
                | Self::StormShot
                | Self::BurstOrb
                | Self::WaveOrb
                | Self::Wasp
                | Self::FlutteringShot
                | Self::Banana
                | Self::Card
                | Self::Hex
                | Self::Snowflake
        )
    }
}
