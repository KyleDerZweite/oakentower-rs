//! Item combat setup, start-of-combat dispatch, result guard, and charge gating.

use crate::mechanics::cooldown::initial_cooldown_setup;
use crate::quirks::GameQuirk;
use crate::timeline::tick::Clock;

/// Slot buff applied to an item during combat setup.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlotBuffKind {
    None,
    Bleed(f64),
    Crit(f64),
    Burn(f64),
    Heal(f64),
    Multicast,
    Shield(f64),
    Shock(f64),
    Poison(f64),
    Damage(f64),
    Melee,
    Magic,
    Night,
    Time,
}

/// Day-scaled slot stat bonus.
pub fn day_scaled_slot_stat(day: u16) -> f64 {
    1.0 + 2.0 * f64::from(day / 4)
}

/// Temporary per-combat item modifiers computed at combat setup.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ItemCombatSetup {
    pub damage_bonus: f64,
    pub crit_bonus: f64,
    pub shield_bonus: f64,
    pub heal_bonus: f64,
    pub bleed_bonus: f64,
    pub burn_bonus: f64,
    pub poison_bonus: f64,
    pub shock_bonus: f64,
    pub multicast_bonus: f64,
    pub active_cooldown: f64,
    pub cooldown_timer: f64,
    pub soc_timer: f64,
}

/// Evaluates combat setup slot buffs and initial cooldown for one slotted item.
pub fn setup_item_for_combat(
    base_cooldown: f64,
    base_damage: f64,
    is_ranged: bool,
    has_magic_tag: bool,
    slot_buff: SlotBuffKind,
    clock: Clock,
) -> ItemCombatSetup {
    let mut out = ItemCombatSetup {
        active_cooldown: base_cooldown,
        soc_timer: 1.0,
        ..ItemCombatSetup::default()
    };

    match slot_buff {
        SlotBuffKind::Bleed(v) => out.bleed_bonus = v,
        SlotBuffKind::Crit(v) => out.crit_bonus = v,
        SlotBuffKind::Burn(v) => out.burn_bonus = v,
        SlotBuffKind::Heal(v) => out.heal_bonus = v,
        SlotBuffKind::Multicast => out.multicast_bonus = 1.0,
        SlotBuffKind::Shield(v) => out.shield_bonus = v,
        SlotBuffKind::Shock(v) => out.shock_bonus = v,
        SlotBuffKind::Poison(v) => out.poison_bonus = v,
        SlotBuffKind::Damage(v) => out.damage_bonus = v,
        SlotBuffKind::Melee => {
            if !is_ranged {
                out.damage_bonus = (base_damage * 0.25).ceil();
            }
        }
        SlotBuffKind::Magic => {
            if has_magic_tag {
                out.active_cooldown = base_cooldown * 0.75;
            }
        }
        SlotBuffKind::None | SlotBuffKind::Night | SlotBuffKind::Time => {}
    }

    let (cooldown_timer, active) = initial_cooldown_setup(out.active_cooldown, clock);
    out.cooldown_timer = cooldown_timer;
    out.active_cooldown = active;
    out
}

/// Start-of-combat trigger count.
pub const fn soc_execution_count(on_night_slot: bool) -> u32 {
    if on_night_slot { 2 } else { 1 }
}

/// Result-check guard duration in frames.
pub fn opening_result_guard_frames(clock: Clock) -> f64 {
    let speedup = if clock.quirks.has(GameQuirk::ResultGuardIgnores2x) {
        1.0
    } else {
        clock.speedup()
    };
    clock.timer_frames(clock.rate() / 4.0 / speedup)
}

/// Returns whether an item passes its charge gate.
pub fn check_charge_gate(charges_left: Option<f64>) -> bool {
    charges_left.is_none_or(|c| c > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quirks::QuirkSet;
    use crate::timeline::tick::Speed;
    use std::num::NonZeroU32;

    fn clock(speed: Speed) -> Clock {
        Clock {
            room_speed: NonZeroU32::new(60).unwrap(),
            speed,
            quirks: QuirkSet::default(),
        }
    }

    #[test]
    fn day_scaled_burn_and_poison_slots() {
        assert_eq!(day_scaled_slot_stat(1), 1.0);
        assert_eq!(day_scaled_slot_stat(3), 1.0);
        assert_eq!(day_scaled_slot_stat(4), 3.0);
        assert_eq!(day_scaled_slot_stat(8), 5.0);
        assert_eq!(day_scaled_slot_stat(12), 7.0);
    }

    #[test]
    fn combat_setup_applies_melee_magic_and_2x_halving() {
        let melee = setup_item_for_combat(
            4.0,
            15.0,
            false,
            false,
            SlotBuffKind::Melee,
            clock(Speed::Normal),
        );
        assert_eq!(melee.damage_bonus, 4.0); // ceil(15 * 0.25)
        assert_eq!(melee.cooldown_timer, 240.0);
        assert_eq!(melee.soc_timer, 1.0);

        let ranged_in_melee = setup_item_for_combat(
            4.0,
            15.0,
            true,
            false,
            SlotBuffKind::Melee,
            clock(Speed::Normal),
        );
        assert_eq!(ranged_in_melee.damage_bonus, 0.0);

        let magic_2x = setup_item_for_combat(
            4.0,
            0.0,
            true,
            true,
            SlotBuffKind::Magic,
            clock(Speed::Double),
        );
        assert_eq!(magic_2x.active_cooldown, 1.5); // 4.0 * 0.75 / 2.0
        assert_eq!(magic_2x.cooldown_timer, 90.0); // 3.0 * 60 / 2.0
    }

    #[test]
    fn night_slot_guard_and_charges() {
        assert_eq!(soc_execution_count(false), 1);
        assert_eq!(soc_execution_count(true), 2);
        assert_eq!(opening_result_guard_frames(clock(Speed::Normal)), 15.0);
        assert_eq!(opening_result_guard_frames(clock(Speed::Double)), 15.0);
        assert!(check_charge_gate(None));
        assert!(check_charge_gate(Some(1.0)));
        assert!(!check_charge_gate(Some(0.0)));
    }
}
