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
        current: "Projectiles take the same number of frames at 1x and 2x speed, so at 2x they fly twice as long in game time. Not yet measured in a fight at 1x.",
        intended: "Projectiles fly twice as fast at 2x speed.",
        confirmed_in: "0.6.5.6",
    }
    TimersTruncateToFrames {
        slug: "timers_truncate_to_frames",
        current: "Timers lose their partial frame on every change. Values are halved first at 2x speed, so cooldowns differ from 1x.",
        intended: "Timers keep partial frames, so cooldowns take the same game time at both speeds.",
        confirmed_in: "0.6.5.6",
    }
    FirstBurnIntervalUsesOpponentStaff {
        slug: "first_burn_interval_uses_opponent_staff",
        current: "The first Burn interval follows the opponent's Staffs of Zeus, whoever applied the Burn. Later intervals follow the Staffs of the side that applied it.",
        intended: "The Staffs of the side that applied the Burn set every interval.",
        confirmed_in: "0.6.5.6",
    }
    FreshFreezeIgnores2x {
        slug: "fresh_freeze_ignores_2x",
        current: "Freeze on an unfrozen item lasts 120 frames at both speeds. Only a refresh is shorter at 2x, at 60 frames.",
        intended: "A new Freeze also lasts 60 frames at 2x speed.",
        confirmed_in: "0.6.5.6",
    }
    RangedCastRollsTwoCrits {
        slug: "ranged_cast_rolls_two_crits",
        current: "A ranged item rolls for a Crit when it casts, which counts for reactions, Heal and Shield. Its projectile rolls again on impact, which only counts for damage.",
        intended: "One roll per cast decides everything.",
        confirmed_in: "0.6.5.6",
    }
    MulticastRearmsAfterCast {
        slug: "multicast_rearms_after_cast",
        current: "A Multicast beat restarts its timer after the cast. If the cast triggers its own item while more casts are queued, one of them is lost.",
        intended: "The timer restarts before the cast, so no cast is lost.",
        confirmed_in: "0.6.5.6",
    }
    EarlyStatusTimersHalveTwice {
        slug: "early_status_timers_halve_twice",
        current: "Burn, Poison and Shock timers that run before tick 2 are halved twice at 2x speed. Decay's opening Poison first deals damage after 15 ticks instead of 30. Not yet seen in a recorded fight.",
        intended: "The first interval is as long as the later ones.",
        confirmed_in: "0.6.5.6",
    }
    NightquillDelayIgnores2x {
        slug: "nightquill_delay_ignores_2x",
        current: "Nightquill's Start of Combat runs 6 frames after all others at both speeds.",
        intended: "It runs 3 frames later at 2x speed.",
        confirmed_in: "0.6.5.6",
    }
    HighBladeIgnores2x {
        slug: "high_blade_ignores_2x",
        current: "At stars 0 and 1, High Blade takes its whole reduction off the running cooldown at 2x speed, so it counts twice.",
        intended: "The reduction is halved at 2x speed, like the cooldown.",
        confirmed_in: "0.6.5.6",
    }
    SnowflakesCountDouble2x {
        slug: "snowflakes_count_double_2x",
        current: "At 2x speed, Snowflakes with 2 or more stars takes 0.4 s instead of 0.1 s off its running cooldown length. The first cooldown of the fight is shortened only if the running length stays above 1 s.",
        intended: "The 0.2 s are halved at 2x speed, like the cooldown, and also shorten the first cooldown.",
        confirmed_in: "0.6.5.6",
    }
    FirstMulticastBeatIgnores2x {
        slug: "first_multicast_beat_ignores_2x",
        current: "The first beat of a Multicast chain or of a trigger by another item takes 6 frames at both speeds. Later beats take 3 frames at 2x.",
        intended: "The first beat also takes 3 frames at 2x speed.",
        confirmed_in: "0.6.5.6",
    }
    SuddenDeathStartIgnores2x {
        slug: "sudden_death_start_ignores_2x",
        current: "Once the Sudden Death bar is empty, the first damage takes 61 frames at both speeds.",
        intended: "The wait is half as long at 2x speed.",
        confirmed_in: "0.6.5.6",
    }
    SuddenDeathTickOverhead {
        slug: "sudden_death_tick_overhead",
        current: "Sudden Death deals damage every 31 frames at 1x and every 16 at 2x.",
        intended: "It deals damage every 30 and 15 frames.",
        confirmed_in: "0.6.5.6",
    }
    ResultGuardIgnores2x {
        slug: "result_guard_ignores_2x",
        current: "No tower can win during the first 15 frames at both speeds.",
        intended: "This time is half as long at 2x speed.",
        confirmed_in: "0.6.5.6",
    }
    ArcaneMaceCanGiveNothing {
        slug: "arcane_mace_can_give_nothing",
        current: "At star 2, Arcane Mace gains Poison, Burn, Bleed or nothing.",
        intended: "It gains Shock instead of nothing.",
        confirmed_in: "0.6.5.6",
    }
    StakeMultipliesWithoutCrit {
        slug: "stake_multiplies_without_crit",
        current: "The extra Lifesteals of Stake use the Crit multiplier even without a Crit.",
        intended: "They use the Crit multiplier only on a Crit.",
        confirmed_in: "0.6.5.6",
    }
    SilverLanceDeals15 {
        slug: "silver_lance_deals_15",
        current: "The separate hit of a star 2 Silver Lance deals 15 damage.",
        intended: "It deals 10 damage, as the item text says.",
        confirmed_in: "0.6.5.6",
    }
    SpyglassFavorsOpponent {
        slug: "spyglass_favors_opponent",
        current: "A star 3 Spyglass gives 20 damage to the opponent's items, but only 10 to the player's.",
        intended: "It gives 10 damage on both sides.",
        confirmed_in: "0.6.5.6",
    }
    GoobertBatchesTriggers {
        slug: "goobert_batches_triggers",
        current: "Goobert checks the item it faces once per tick and reacts once, even if that item triggered several times.",
        intended: "It reacts to every trigger.",
        confirmed_in: "0.6.5.6",
    }
    GlassKnifeIgnoresOpponent {
        slug: "glass_knife_ignores_opponent",
        current: "A star 3 Glass Knife runs pass effects for the player only.",
        intended: "It runs them on both sides.",
        confirmed_in: "0.6.5.6",
    }
    KingsBowUsesUnscaledCooldown {
        slug: "kings_bow_uses_unscaled_cooldown",
        current: "The pass effect of King's Bow sets its cooldown for the rest of the fight to the 1x value, even at 2x speed.",
        intended: "At 2x speed, it sets half of that value.",
        confirmed_in: "0.6.5.6",
    }
    KingslayerOpeningMultiplier {
        slug: "kingslayer_opening_multiplier",
        current: "With Frozen Jaw, a critical Start of Combat of Kingslayer is multiplied by 3, 4, 5 or 6, depending on the star level.",
        intended: "It uses the normal Crit multipliers of 2.5, 3, 3.5 and 6.",
        confirmed_in: "0.6.5.6",
    }
    DuskShieldOpeningAdds100 {
        slug: "dusk_shield_opening_adds_100",
        current: "From star 2 onward, Dusk Shield's Start of Combat gives 100 Shield on top of 20% of max HP.",
        intended: "It gives 20% of max HP, as the item text says.",
        confirmed_in: "0.6.5.6",
    }
    MoonKnifeUsesPlayerLevel {
        slug: "moon_knife_uses_player_level",
        current: "An opponent's star 3 Moon Knife gains damage from the player's level.",
        intended: "It gains damage from the opponent's level.",
        confirmed_in: "0.6.5.6",
    }
    RedRoseSharesAreHigher {
        slug: "red_rose_shares_are_higher",
        current: "Red Rose turns 20, 40, 60 or 80% of each Lifesteal into max HP, depending on the star level.",
        intended: "It turns 20, 30, 40 or 80% into max HP, as the item text says.",
        confirmed_in: "0.6.5.6",
    }
    FieryWarAxeGainsBonusDamage {
        slug: "fiery_war_axe_gains_bonus_damage",
        current: "A star 3 Fiery War Axe also gains the applied Burn as damage for the fight, on top of twice the Burn as permanent damage.",
        intended: "It only gains the permanent damage, as the item text says.",
        confirmed_in: "0.6.5.6",
    }
    MugOfBockCountsAsEnemyPoison {
        slug: "mug_of_bock_counts_as_enemy_poison",
        current: "The Poison that Mug of Bock inflicts on its own tower counts as applied by the enemy, so enemy items react to it.",
        intended: "Enemy items do not react to it.",
        confirmed_in: "0.6.5.6",
    }
    DiamondAxeSkipsTriggers {
        slug: "diamond_axe_skips_triggers",
        current: "Diamond Axe checks the trigger count of the item it faces once per tick. If the count skips a multiple of 7, that gain is lost. At star 3, several triggers in one tick give one gain.",
        intended: "Every seventh trigger gives its gain, and at star 3 every trigger does.",
        confirmed_in: "0.6.5.6",
    }
    LilyPadCharmHealIsTemporary {
        slug: "lily_pad_charm_heal_is_temporary",
        current: "The 10 Heal of a star 2 Lily Pad Charm lasts only for the fight.",
        intended: "The Heal is permanent, as the item text says.",
        confirmed_in: "0.6.5.6",
    }
    MarrowStar2Gives3 {
        slug: "marrow_star_2_gives_3",
        current: "A star 2 Marrow gains 3 bonus Multicast per 50% Crit chance.",
        intended: "It gains 2 bonus Multicast, as the item text says.",
        confirmed_in: "0.6.5.6",
    }
    QueenOfHeartsStar3Gains16 {
        slug: "queen_of_hearts_star_3_gains_16",
        current: "A star 3 Queen of Hearts that touches Jack of Clubs gains 16 Heal per trigger.",
        intended: "It gains 8 Heal, as the item text says.",
        confirmed_in: "0.6.5.6",
    }
    SecondShotAimsFurther {
        slug: "second_shot_aims_further",
        current: "If a Multicast beat and the regular cast of a ranged item fall on the same tick, the second projectile aims 70 px further away and hits later.",
        intended: "Both projectiles aim at the same distance.",
        confirmed_in: "0.6.5.6",
    }
    WildMagicHalvesCooldownTwice {
        slug: "wild_magic_halves_cooldown_twice",
        current: "At 2x speed, the first cooldown of an item that Wild Magic creates is halved twice, and all later ones are not halved at all. It attacks early once and then half as often as it should.",
        intended: "Every cooldown is halved once, like that of every other item.",
        confirmed_in: "0.6.5.6",
    }
    SpinChangesHitDistance {
        slug: "spin_changes_hit_distance",
        current: "Ranged projectiles hit when the box around their rotated sprite touches the target, so a hit can land a frame earlier or later depending on their rotation.",
        intended: "They hit at a fixed distance from their center.",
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

    pub const fn all() -> Self {
        const { assert!(GameQuirk::ALL.len() < 64) };
        Self((1u64 << GameQuirk::ALL.len()) - 1)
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
