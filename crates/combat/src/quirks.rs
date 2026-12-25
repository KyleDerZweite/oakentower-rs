//! Behavior of the current game that looks unintended, reproduced on purpose.
//!
//! Every affected place in the code checks its quirk with [`QuirkSet::has`]. Once the game fixes
//! one, delete its entry below, every branch that `rg GameQuirk::Name` finds, and its tests.

/// Describes a [`GameQuirk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuirkInfo {
    pub slug: &'static str,
    /// What the game does now.
    pub current: &'static str,
    /// What it is probably meant to do. The simulator does this if the quirk is off.
    pub intended: &'static str,
    /// Last game version in which the quirk was confirmed.
    pub confirmed_in: &'static str,
}

/// Declares the enum, the list of all quirks and their descriptions from one entry per quirk.
macro_rules! game_quirks {
    ($($name:ident { $($field:ident: $value:literal,)* })*) => {
        /// A behavior of the current game that looks unintended.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum GameQuirk {
            $($name,)*
        }

        impl GameQuirk {
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            pub const fn info(self) -> QuirkInfo {
                match self {
                    $(Self::$name => QuirkInfo { $($field: $value,)* },)*
                }
            }
        }
    };
}

game_quirks! {
    ProjectileSpeedIgnores2x {
        slug: "projectile_speed_ignores_2x",
        current: "Projectiles take the same number of frames at 1x and 2x speed, so at 2x they fly twice as long in game time.",
        intended: "Projectiles fly twice as fast at 2x speed.",
        confirmed_in: "0.6.5.6",
    }
    TimersTruncateToFrames {
        slug: "timers_truncate_to_frames",
        current: "Timers lose their partial frame on every change. Values are halved first at 2x speed, so cooldowns differ from 1x.",
        intended: "Timers keep partial frames, so cooldowns take the same game time at both speeds.",
        confirmed_in: "0.6.5.6",
    }
    FirstBurnIntervalUsesTargetStaff {
        slug: "first_burn_interval_uses_target_staff",
        current: "If the target has no Burn yet, its own Staffs of Zeus set the first Burn interval. Later intervals follow the attacker's Staffs.",
        intended: "The attacker's Staffs of Zeus set every Burn interval.",
        confirmed_in: "0.6.5.6",
    }
}

impl GameQuirk {
    pub fn from_slug(slug: &str) -> Option<Self> {
        let mut all = Self::ALL.iter().copied();
        all.find(|quirk| quirk.info().slug == slug)
    }

    const fn bit(self) -> u64 {
        1 << self as u32
    }
}

/// The quirks a simulation reproduces. All of them by default, as in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuirkSet(u64);

impl QuirkSet {
    pub const NONE: Self = Self(0);

    pub fn all() -> Self {
        Self(GameQuirk::ALL.iter().fold(0, |bits, q| bits | q.bit()))
    }

    pub const fn has(self, quirk: GameQuirk) -> bool {
        self.0 & quirk.bit() != 0
    }

    #[must_use]
    pub const fn without(self, quirk: GameQuirk) -> Self {
        Self(self.0 & !quirk.bit())
    }
}

impl Default for QuirkSet {
    fn default() -> Self {
        Self::all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_unique_and_every_quirk_can_be_turned_off_alone() {
        for &quirk in GameQuirk::ALL {
            assert_eq!(GameQuirk::from_slug(quirk.info().slug), Some(quirk));
            assert!(QuirkSet::default().has(quirk));
            assert!(!QuirkSet::NONE.has(quirk));
            let rest = QuirkSet::default().without(quirk);
            for &other in GameQuirk::ALL {
                assert_eq!(rest.has(other), other != quirk);
            }
        }
        assert_eq!(GameQuirk::from_slug("unknown"), None);
    }
}
