//! Stat changes that item abilities hand out during a fight.

use oakentower_records::Side;
use oakentower_rng::draws;

use crate::state::{CombatItem, CombatState};
use crate::status::StatusKind;

use super::trigger;

/// Stats one ability gives to an item or its tower.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct StatGain {
    /// `true` changes base stats, `false` lasts for the fight.
    pub permanent: bool,
    pub damage: f64,
    pub crit: f64,
    pub shield: f64,
    pub heal: f64,
    pub bleed: f64,
    pub burn: f64,
    pub poison: f64,
    pub shock: f64,
    pub multicast: u32,
    /// Multicast that lasts for the fight even if the other stats are permanent.
    pub bonus_multicast: u32,
    /// Damage that lasts for the fight even if the other stats are permanent.
    pub bonus_damage: f64,
    /// Damage added to every Shock trigger on the enemy.
    pub shock_damage: f64,
    pub max_hp: f64,
    pub gold: f64,
}

pub(super) const BONUS: StatGain = StatGain {
    permanent: false,
    damage: 0.0,
    crit: 0.0,
    shield: 0.0,
    heal: 0.0,
    bleed: 0.0,
    burn: 0.0,
    poison: 0.0,
    shock: 0.0,
    multicast: 0,
    bonus_multicast: 0,
    bonus_damage: 0.0,
    shock_damage: 0.0,
    max_hp: 0.0,
    gold: 0.0,
};
pub(super) const PERMANENT: StatGain = StatGain {
    permanent: true,
    ..BONUS
};

/// Permanent at star 3, for the fight below.
pub(super) fn lasting(star: u8) -> StatGain {
    if star >= 3 { PERMANENT } else { BONUS }
}

pub(super) fn by_star<T: Copy>(star: u8, values: [T; 4]) -> T {
    values[usize::from(star.min(3))]
}

impl StatGain {
    /// Changes every stat with `f`. Multicast is not affected.
    pub fn map(self, f: impl Fn(f64) -> f64) -> Self {
        Self {
            damage: f(self.damage),
            crit: f(self.crit),
            shield: f(self.shield),
            heal: f(self.heal),
            bleed: f(self.bleed),
            burn: f(self.burn),
            poison: f(self.poison),
            shock: f(self.shock),
            bonus_damage: f(self.bonus_damage),
            shock_damage: f(self.shock_damage),
            max_hp: f(self.max_hp),
            gold: f(self.gold),
            ..self
        }
    }

    /// Adds the item stats of this gain to `it`.
    pub fn give(&self, it: &mut CombatItem) {
        if self.permanent {
            it.base_damage += self.damage;
            it.base_crit += self.crit;
            it.base_shield += self.shield;
            it.base_heal += self.heal;
            it.base_bleed += self.bleed;
            it.base_burn += self.burn;
            it.base_poison += self.poison;
            it.base_shock += self.shock;
            it.base_multicast = it.base_multicast.saturating_add(self.multicast);
        } else {
            it.damage_bonus += self.damage;
            it.crit_bonus += self.crit;
            it.shield_bonus += self.shield;
            it.heal_bonus += self.heal;
            it.bleed_bonus += self.bleed;
            it.burn_bonus += self.burn;
            it.poison_bonus += self.poison;
            it.shock_bonus += self.shock;
            it.multicast_bonus = it.multicast_bonus.saturating_add(self.multicast);
        }
        it.multicast_bonus = it.multicast_bonus.saturating_add(self.bonus_multicast);
        it.damage_bonus += self.bonus_damage;
    }

    /// Adds the tower stats of this gain.
    pub fn give_tower(&self, state: &mut CombatState, owner: Side) {
        if self.shock_damage > 0.0 {
            trigger::raise_shock_damage(state, owner, self.shock_damage);
        }
        if self.max_hp > 0.0 {
            // The current HP stay as they are. Only later heals use the new space.
            state.tower_mut(owner).max_hp += self.max_hp;
        }
        trigger::grant_combat_gold(state, owner, self.gold);
    }
}

/// Every debuff in the order random picks use.
pub(super) const ANY_DEBUFF: &[Option<StatusKind>] = &[
    Some(StatusKind::Poison),
    Some(StatusKind::Burn),
    Some(StatusKind::Bleed),
    Some(StatusKind::Shock),
];

/// Permanently gives an item one stack of a random debuff, `count` times.
pub(super) fn give_random_debuffs(state: &mut CombatState, owner: Side, idx: usize, count: u32) {
    give_debuffs_from(state, owner, idx, ANY_DEBUFF, count);
}

/// Like [`give_random_debuffs`] with its own set of outcomes. `None` gives nothing.
pub(super) fn give_debuffs_from(
    state: &mut CombatState,
    owner: Side,
    idx: usize,
    outcomes: &[Option<StatusKind>],
    count: u32,
) {
    for _ in 0..count {
        let pick =
            draws::int_up_to(state.rng.pick(outcomes.len()), outcomes.len() as i64 - 1) as usize;
        let it = &mut state.tower_mut(owner).items[idx];
        match outcomes[pick] {
            Some(StatusKind::Burn) => it.base_burn += 1.0,
            Some(StatusKind::Poison) => it.base_poison += 1.0,
            Some(StatusKind::Bleed) => it.base_bleed += 1.0,
            Some(StatusKind::Shock) => it.base_shock += 1.0,
            None => {}
        }
    }
}
