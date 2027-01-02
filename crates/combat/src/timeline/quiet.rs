//! Ticks on which timers only count down and projectiles only fly.
//!
//! [`skip_quiet_ticks`] leaves the exact state that full ticks would leave, in much less time. It
//! stops before every tick on which something can happen, and when in doubt it skips nothing.

use crate::effects::waits_for_change;
use crate::mechanics::cooldown::{SHORT_COOLDOWN, clamp_active_cooldown, clamp_base_cooldown};
use crate::state::{CombatItem, CombatProjectile, CombatState, TowerCombatState};
use crate::timeline::tick::Clock;
use oakentower_records::Side;

/// Moves `state` past the quiet ticks after `state.tick`, but not past the tick `last`.
///
/// `projectile_blocks_quiet` reports whether a projectile can act on the next tick.
/// `move_projectiles` advances all projectiles for the current tick.
pub(crate) fn skip_quiet_ticks(
    state: &mut CombatState,
    last: u32,
    mut projectile_blocks_quiet: impl FnMut(&CombatProjectile, u32) -> bool,
    mut move_projectiles: impl FnMut(&mut CombatState),
) {
    let limit = quiet_ticks(state).min(last.saturating_sub(state.tick));
    let count = if state.projectiles.is_empty() {
        let skipped = state.sudden_death.skip_waiting(state.clock, limit);
        state.tick += skipped;
        skipped
    } else {
        let mut count = 0;
        while count < limit && state.sudden_death.waits() {
            let next_tick = state.tick + 1;
            if state
                .projectiles
                .iter()
                .any(|proj| projectile_blocks_quiet(proj, next_tick))
            {
                break;
            }
            state.tick = next_tick;
            count += 1;
            let clock = state.clock;
            let (enemy, player) = (&mut state.opponent.health, &mut state.player.health);
            let hit = state.sudden_death.step(clock, enemy, player);
            debug_assert!(hit.is_none(), "Sudden Death hit on a quiet tick");
            move_projectiles(state);
        }
        count
    };
    if count == 0 {
        return;
    }
    let ticks = f64::from(count);
    state.result_check_delay -= ticks;
    let clock = state.clock;
    for tower in [&mut state.player, &mut state.opponent] {
        let timers = &mut tower.status_timers;
        for timer in [
            &mut timers.burn_timer,
            &mut timers.poison_timer,
            &mut timers.shock_timer,
        ] {
            count_down(timer, ticks);
        }
        for item in &mut tower.items {
            pass_ticks(item, ticks, clock);
        }
    }
}

/// How many of the next ticks change nothing except timers and projectiles.
fn quiet_ticks(state: &CombatState) -> u32 {
    if !state.in_combat
        || state.winner.is_some()
        || state.freeze_combat_timer.is_some()
        || state.order_changed
        || !is_half_whole(state.result_check_delay)
    {
        return 0;
    }
    let towers = [
        (Side::Player, &state.player),
        (Side::Opponent, &state.opponent),
    ];
    let mut quiet = u32::MAX;
    for (side, tower) in towers {
        quiet = quiet.min(quiet_tower_ticks(tower));
        for (index, item) in tower.items.iter().enumerate() {
            if quiet == 0 {
                return 0;
            }
            if item.acts_every_turn && !waits_for_change(state, side, index) {
                return 0;
            }
            quiet = quiet.min(quiet_item_ticks(item));
        }
    }
    quiet
}

fn quiet_tower_ticks(tower: &TowerCombatState) -> u32 {
    // The result check and the limit of max HP would act.
    if tower.frozen || tower.health.hp < 1.0 || tower.health.hp > tower.max_hp {
        return 0;
    }
    let timers = &tower.status_timers;
    [timers.burn_timer, timers.poison_timer, timers.shock_timer]
        .into_iter()
        .map(ticks_before_end)
        .fold(u32::MAX, u32::min)
}

fn quiet_item_ticks(item: &CombatItem) -> u32 {
    if item.soc_timer.is_some() {
        return 0;
    }
    if !item.active {
        return ticks_before_end(item.freeze.remaining_frames);
    }
    let mut quiet = ticks_before_end(item.cast_queue.multicast_timer)
        .min(ticks_before_end(item.freeze.remaining_frames));
    if item.cooldown_timer.is_some() {
        let cooldown = ticks_before_end(item.cooldown_timer);
        match (item.has_charge(), item.freeze.is_frozen()) {
            (true, false) => quiet = quiet.min(cooldown),
            // Freeze gives back every tick, unless the item is about to be cast.
            (true, true) if cooldown > 0 => {}
            // Without Charges, the cooldown stays at its full length.
            (false, false) => {}
            _ => return 0,
        }
    }
    quiet
}

/// Applies `ticks` quiet turns to an item.
fn pass_ticks(item: &mut CombatItem, ticks: f64, clock: Clock) {
    item.shots_since_turn = 0;
    if item.active {
        count_down(&mut item.cast_queue.multicast_timer, ticks);
        if item.cooldown_timer.is_some() {
            item.base_cooldown = clamp_base_cooldown(item.base_cooldown);
            item.active_cooldown = turn_cooldown(item, clock);
            if !item.has_charge() {
                item.hold_cooldown(clock);
            } else if !item.freeze.is_frozen() {
                count_down(&mut item.cooldown_timer, ticks);
            }
        }
    }
    count_down(&mut item.freeze.remaining_frames, ticks);
}

/// Active cooldown of an item after its turn.
pub(crate) fn turn_cooldown(item: &CombatItem, clock: Clock) -> f64 {
    if item.keeps_short_cooldown {
        SHORT_COOLDOWN / clock.speedup()
    } else {
        clamp_active_cooldown(item.active_cooldown, clock.speed, false)
    }
}

/// Whether subtracting ticks one by one or all at once gives the same number.
fn is_whole(timer: f64) -> bool {
    timer.abs() < 1e9 && timer.trunc() == timer
}

/// Exact integer or half-integer (such as `7.5` frames at 2x speed), where bulk subtraction is exact.
fn is_half_whole(timer: f64) -> bool {
    let doubled = timer * 2.0;
    timer.abs() < 1e9 && doubled.trunc() == doubled
}

/// Full ticks for which `timer` only counts down.
fn ticks_before_end(timer: Option<f64>) -> u32 {
    match timer {
        None => u32::MAX,
        Some(timer) if timer > 1.0 && is_whole(timer) => timer as u32 - 1,
        Some(_) => 0,
    }
}

fn count_down(timer: &mut Option<f64>, ticks: f64) {
    if let Some(timer) = timer {
        *timer -= ticks;
    }
}
