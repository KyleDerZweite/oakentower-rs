//! Projectile kind, launch speed and hit distance of each ranged item.

use crate::mechanics::projectile::{ProjectileKind, SpriteBBox};
use crate::quirks::{GameQuirk, QuirkSet};

/// Rotated sprite outline used for hit checks when [`GameQuirk::SpinChangesHitDistance`] is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitOutline {
    pub bbox: SpriteBBox,
    pub scale: f64,
}

/// How the projectile of an item flies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightProfile {
    pub kind: ProjectileKind,
    /// Launch speed. Curved kinds count progress along the curve, all others pixels per 1/120 s.
    pub speed: f64,
    /// Distance in pixels from the center of the projectile to its target at which it hits.
    pub hit_distance: f64,
    /// Half the side of a square that spins in flight, in pixels. It hits when its outline comes
    /// within `hit_distance`. 0 for projectiles measured from their center.
    pub half_size: f64,
    /// Rotated sprite box and scale used instead of `hit_distance` when the spin quirk is on.
    pub outline: Option<HitOutline>,
}

impl FlightProfile {
    /// Default values of a kind, for items without a calibration.
    pub const fn of_kind(kind: ProjectileKind) -> Self {
        Self {
            kind,
            speed: kind.default_speed(),
            hit_distance: kind.collision_radius(),
            half_size: 0.0,
            outline: None,
        }
    }

    /// Active rotated outline under `quirks`, if this profile has one.
    pub const fn active_outline(&self, quirks: QuirkSet) -> Option<HitOutline> {
        if quirks.has(GameQuirk::SpinChangesHitDistance) {
            self.outline
        } else {
            None
        }
    }
}

const SNOWFLAKES_OUTLINE: HitOutline = HitOutline {
    bbox: SpriteBBox {
        width: 32,
        height: 32,
        left: 2,
        top: 0,
        right: 27,
        bottom: 30,
        origin_x: 16,
        origin_y: 14,
    },
    scale: 2.0,
};

const BIO_BOMB_OUTLINE: HitOutline = HitOutline {
    bbox: SpriteBBox {
        width: 96,
        height: 96,
        left: 0,
        top: 0,
        right: 95,
        bottom: 95,
        origin_x: 49,
        origin_y: 52,
    },
    scale: 1.0,
};

const LAUNCHER_OUTLINE: HitOutline = HitOutline {
    bbox: SpriteBBox {
        width: 130,
        height: 50,
        left: 9,
        top: 8,
        right: 93,
        bottom: 19,
        origin_x: 88,
        origin_y: 24,
    },
    scale: 1.0,
};

const HOME_BREW_OUTLINE: HitOutline = HitOutline {
    bbox: SpriteBBox {
        width: 96,
        height: 96,
        left: 0,
        top: 0,
        right: 95,
        bottom: 95,
        origin_x: 48,
        origin_y: 48,
    },
    scale: 1.0,
};

/// Flight of the ranged items, calibrated with flight times measured in recorded fights.
///
/// `launcher` and `skybolt` use their speed only on the launch tick. The launch speed of
/// `razorleaf` also depends on the tick rate, see
/// [`ActiveProjectile::spawn_razorleaf`](crate::mechanics::projectile::ActiveProjectile::spawn_razorleaf).
pub fn flight_profile(slug: &str) -> Option<FlightProfile> {
    use ProjectileKind::*;
    let (kind, speed, hit_distance) = match slug {
        "ace_of_spades" | "jack_of_clubs" | "queen_of_hearts" | "six_of_clubs"
        | "two_of_diamonds" => (Card, 22.0, 73.0),
        "air_blast" => (Wind, 20.0, 58.0),
        "amethyst_bow" | "coldshot" | "crescentshot" | "kings_bow" | "marrow" | "molten_bow"
        | "refined_bow" | "regular_bow" | "venomstrike" => (Arrow, 22.0, 48.0),
        "war_bow" => (Arrow, 20.0, 48.0),
        "arson_bomb" => (ArsonBomb, 0.008, 89.0),
        "bio_bomb" => (BioBomb, 0.008, 89.0),
        "heavy_bomb" => (Bomb, 0.008, 89.0),
        "banana" => (Banana, 18.0, 85.0),
        "bat_wing" => (BatShot, 18.0, 48.0),
        "butterflies" => (FlutteringShot, 5.0, 43.0),
        "cannon" => (SpinningBomb, 17.0, 64.0),
        "crimson_amulet" => (Bite, 20.0, 64.0),
        "decay" => (AcceleratingShot, 1.0, 92.0),
        "doom_guide" => (FallingShot, 20.0, 67.0),
        "dragons_call" => (DragonShot, 23.0, 47.0),
        "dread" => (FlippingShot, 17.0, 48.0),
        "frostbound" => (GlowingOrb, 23.0, 42.0),
        "harp" => (WaveOrb, 4.0, 84.0),
        "home_brew" => (HomeBrew, 0.012, 65.0),
        "launcher" => (ArcingArrow, 0.1, 43.0),
        "skybolt" => (Skybolt, 0.04, 58.0),
        "lunar_codex" => (Moon, 18.0, 30.0),
        "moonveil" => (Moon, 25.0, 30.0),
        "mythic_rod" => (BurstOrb, 22.0, 71.0),
        "rainbow_rod" => (Rainbow, 20.0, 54.0),
        "razorleaf" => (Razorleaf, 0.015, 48.0),
        "simple_curses" | "wild_magic" => (ShadowOrb, 25.0, 50.0),
        "snowflakes" => (Snowflake, 18.0, 72.0),
        "tempest" => (StormShot, 22.0, 48.0),
        "tome_of_blades" => (Dagger, 20.0, 64.0),
        "turnbound_ring" => (Hex, 18.0, 62.0),
        "wand" => (Star, 20.0, 60.0),
        "wasps" => (Wasp, 12.0, 50.0),
        "wicked_staff" => (WickedStaff, 0.026, 48.0),
        "winters_embrace" => (Ice, 22.0, 56.0),
        _ => return None,
    };
    // Calibrated with the recorded hits of both items.
    let half_size = match slug {
        "lunar_codex" => 26.0,
        "moonveil" => 39.0,
        _ => 0.0,
    };
    let outline = match slug {
        "snowflakes" => Some(SNOWFLAKES_OUTLINE),
        "bio_bomb" => Some(BIO_BOMB_OUTLINE),
        "launcher" => Some(LAUNCHER_OUTLINE),
        "home_brew" => Some(HOME_BREW_OUTLINE),
        _ => None,
    };
    Some(FlightProfile {
        kind,
        speed,
        hit_distance,
        half_size,
        outline,
    })
}
