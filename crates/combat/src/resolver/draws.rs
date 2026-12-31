//! Random draws of effects on screen, which share the stream of the fight.

use oakentower_records::{Side, VitalSnapshot};
use oakentower_rng::Random;

use super::{CombatEngine, frame_timing};
use crate::effects::CombatSignal;
use crate::state::CombatState;
use crate::status::ShockTickResult;
use crate::visuals::{
    EffectDraws, NUMBER_WORDS, PARTICLE_WORDS, SHOCK_FLASH_WORDS, enemy_crit_words, reaction_draws,
    tower_piece_words, trail_phase, trail_words,
};

impl CombatEngine {
    /// Whether to consume the approximate draws of Crits and debuffs.
    pub(super) fn draws_estimated_visuals(&self) -> bool {
        self.config.model_vfx_rng && !self.config.exact_visuals
    }

    /// Consumes the draws of a visual effect if the replay needs them.
    pub(super) fn draw_visual(&mut self, words: u32) {
        if self.config.exact_visuals {
            for _ in 0..words {
                self.state.rng.cosmetic().next_u32();
            }
        }
    }

    /// Consumes the draws of the effects of one hit on a tower that had `shield` before it.
    pub(super) fn draw_hit(&mut self, target_side: Side, damage: f64, shield: f64) {
        if !self.config.exact_visuals {
            return;
        }
        let tower = self.state.tower(target_side);
        // The Oak loses no pieces.
        let pieces = if self.is_oak && target_side == Side::Opponent {
            0
        } else {
            tower_piece_words(damage, tower.max_hp, shield)
        };
        self.draw_visual(pieces + NUMBER_WORDS);
    }

    /// Consumes the draws of Shock damage on the tower of `side`.
    pub(super) fn draw_discharge(
        &mut self,
        side: Side,
        event: ShockTickResult,
        before: VitalSnapshot,
    ) {
        let shield = match side {
            Side::Player => before.player_shield,
            _ => before.opponent_shield,
        };
        let mut shield = shield.unwrap_or(0.0);
        let one = event.trigger_damage_total / f64::from(event.triggers_fired.max(1));
        for _ in 0..event.triggers_fired {
            self.draw_hit(side, one, shield);
            self.draw_visual(SHOCK_FLASH_WORDS);
            shield = (shield - one).max(0.0);
        }
        if event.detonation_damage > 0.0 {
            self.draw_hit(side, event.detonation_damage, shield);
        }
    }

    /// Consumes the draws of an item hit, which shows the Bleed damage with its own number.
    pub(super) fn draw_attack(&mut self, target_side: Side, damage: f64) {
        let tower = self.state.tower(target_side);
        let (bleeds, shield) = (tower.statuses.bleed > 0.0, tower.health.shield);
        self.draw_hit(target_side, damage, shield);
        self.draw_visual(u32::from(bleeds) * NUMBER_WORDS);
    }

    /// Consumes the draws with which the items of a tower answer a signal.
    pub(super) fn draw_reactions(&mut self, owner: Side, signal: CombatSignal) {
        if self.config.exact_visuals {
            let enemy = self.state.tower(CombatState::opposing_side(owner));
            if matches!(signal, CombatSignal::Crit) {
                self.draw_visual(enemy_crit_words(enemy));
            }
            self.draw_effect(owner, reaction_draws(self.state.tower(owner), signal));
        }
    }

    /// Consumes the draws of an effect whose texts settle on the next tick.
    pub(super) fn draw_effect(&mut self, owner: Side, effect: EffectDraws) {
        if self.config.exact_visuals {
            self.draw_visual(effect.words());
            self.settling_words += effect.settling_words(owner);
        }
    }

    /// Consumes the draws of the projectile trails that belong to the `phase`-th kind of timer.
    pub(super) fn step_trails(&mut self, phase: u8) {
        if !self.config.exact_visuals {
            return;
        }
        let tick = self.state.tick;
        let projectiles = self.state.projectiles.iter();
        let trails = projectiles.filter(|proj| trail_phase(proj.active.kind) == phase);
        let trails = trails.map(|proj| {
            // One launched on its turn takes its first step on the next tick.
            trail_words(proj.active.kind, tick.saturating_sub(proj.launch_tick))
        });
        let words = trails.sum();
        self.draw_visual(words);
    }

    pub(super) fn step_flames(&mut self) {
        if self.config.exact_visuals {
            let room_speed = self.state.clock.rate();
            self.flames.advance(self.state.rng.cosmetic(), room_speed);
            let settling = std::mem::take(&mut self.settling_words);
            self.draw_visual(settling);
        }
    }

    pub(super) fn step_ambient_particles(&mut self) {
        if let Some(ambient) = &mut self.ambient {
            let timing = frame_timing(
                &self.frame_times,
                self.state.tick,
                self.config,
                self.state.clock,
            );
            let particles = ambient.advance(timing.delta_time_us);
            self.draw_visual(particles * PARTICLE_WORDS);
        }
    }
}
