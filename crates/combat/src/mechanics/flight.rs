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

/// Box around the drawn projectile, in unscaled pixels.
const fn drawn_box(kind: ProjectileKind) -> SpriteBBox {
    use ProjectileKind::*;
    let (width, height, left, top, right, bottom, origin_x, origin_y) = match kind {
        Arrow => (96, 96, 14, 38, 69, 54, 61, 46),
        BatShot => (96, 96, 11, 11, 69, 80, 61, 46),
        DragonShot => (96, 96, 0, 36, 70, 54, 61, 46),
        ArcingArrow => (130, 50, 9, 8, 93, 19, 88, 24),
        HeavyArrow => (64, 24, 20, 7, 61, 16, 56, 12),
        StormShot => (96, 96, 0, 38, 69, 54, 61, 46),
        ArsonBomb => (96, 96, 0, 0, 95, 95, 49, 49),
        Artillery => (40, 30, 1, 2, 39, 23, 32, 15),
        Banana => (96, 96, 0, 0, 95, 95, 48, 48),
        BioBomb => (96, 96, 0, 0, 95, 95, 49, 52),
        Bite => (64, 48, 14, 3, 46, 36, 33, 20),
        HomingOrb => (48, 48, 3, 5, 44, 42, 24, 24),
        Bomb => (96, 96, 0, 0, 95, 95, 49, 49),
        SpinningBomb => (96, 96, 0, 0, 95, 95, 49, 49),
        FlutteringShot => (67, 90, 40, 30, 51, 41, 47, 34),
        Card => (96, 96, 0, 0, 95, 95, 48, 48),
        Dagger => (42, 16, 2, 4, 40, 11, 27, 8),
        ShadowOrb => (52, 34, 6, 13, 37, 22, 33, 18),
        AcceleratingShot => (64, 48, 9, 7, 50, 33, 32, 24),
        Hex => (48, 48, 3, 3, 44, 44, 24, 24),
        HomeBrew => (96, 96, 0, 0, 95, 95, 48, 48),
        Ice => (32, 32, 0, 9, 29, 19, 20, 15),
        GlowingOrb => (52, 34, 30, 15, 35, 20, 33, 18),
        FallingShot => (96, 64, 7, 0, 95, 63, 73, 32),
        ThrownBottle => (96, 96, 0, 0, 95, 95, 48, 48),
        Moon => (50, 50, 0, 0, 49, 49, 27, 25),
        BurstOrb => (70, 21, 21, 6, 46, 15, 35, 10),
        WaveOrb => (64, 64, 27, 24, 44, 42, 36, 33),
        Rainbow => (64, 32, 0, 0, 63, 31, 55, 16),
        Razorleaf => (40, 30, 1, 2, 39, 23, 32, 15),
        FlippingShot => (96, 48, 60, 15, 86, 36, 79, 26),
        Skybolt => (156, 68, 28, 25, 142, 40, 122, 32),
        StraightSkybolt => (156, 68, 28, 25, 142, 40, 122, 32),
        Snowflake => (32, 32, 2, 0, 27, 30, 16, 14),
        Star => (32, 32, 0, 0, 31, 31, 16, 16),
        Wasp => (64, 64, 32, 28, 49, 38, 54, 33),
        WickedStaff => (40, 30, 1, 2, 39, 23, 32, 15),
        Wind => (96, 48, 13, 1, 95, 46, 85, 20),
    };
    SpriteBBox {
        width,
        height,
        left,
        top,
        right,
        bottom,
        origin_x,
        origin_y,
    }
}

/// Outline of the projectile of `slug` as the game draws it.
///
/// [`flight_profile`] measures most projectiles from their center, which can be one tick off.
/// [`SimConfig::exact_visuals`](crate::SimConfig::exact_visuals) needs the exact tick and tests
/// this outline against [`ProjectileKind::collision_radius`] instead.
pub fn drawn_outline(slug: &str, kind: ProjectileKind) -> HitOutline {
    let scale = match slug {
        "ace_of_spades" | "jack_of_clubs" | "queen_of_hearts" | "six_of_clubs"
        | "two_of_diamonds" => 0.75,
        "amethyst_bow" | "bat_wing" | "butterflies" | "coldshot" | "crescentshot"
        | "dragons_call" | "harp" | "kings_bow" | "marrow" | "molten_bow" | "refined_bow"
        | "regular_bow" | "tempest" | "turnbound_ring" | "venomstrike" | "war_bow" => 1.2,
        "doom_guide" => 1.3,
        "moonveil" | "razorleaf" | "wand" => 1.5,
        "home_brew" => 1.0,
        "wasps" => 1.6,
        "wicked_staff" => 1.7,
        "air_blast" | "crimson_amulet" | "dread" | "frostbound" | "rainbow_rod" | "snowflakes"
        | "tome_of_blades" | "winters_embrace" => 2.0,
        "decay" | "mythic_rod" | "simple_curses" | "wild_magic" => 3.0,
        _ => 1.0,
    };
    HitOutline {
        bbox: drawn_box(kind),
        scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mechanics::projectile::{Point, world_bounds};

    #[test]
    fn an_arrow_hits_with_its_tip() {
        let HitOutline { bbox, scale } = drawn_outline("regular_bow", ProjectileKind::Arrow);
        let target = Point {
            x: 1005.0,
            y: 300.0,
        };
        let hits = |x| {
            let position = Point { x, y: 300.0 };
            let radius = ProjectileKind::Arrow.collision_radius();
            world_bounds(bbox, position, scale, scale, 0.0).intersects(target, radius)
        };
        // The tip is 9 px right of the center at scale 1.2.
        assert!(hits(1005.0 - 30.0 - 1.2 * 9.0));
        assert!(!hits(1005.0 - 30.0 - 1.2 * 9.0 - 0.01));
    }

    #[test]
    fn outlines_match_those_already_in_use() {
        for (slug, outline) in [
            ("snowflakes", SNOWFLAKES_OUTLINE),
            ("bio_bomb", BIO_BOMB_OUTLINE),
            ("launcher", LAUNCHER_OUTLINE),
            ("home_brew", HOME_BREW_OUTLINE),
        ] {
            let kind = flight_profile(slug).unwrap().kind;
            assert_eq!(drawn_outline(slug, kind), outline, "{slug}");
        }
    }
}
