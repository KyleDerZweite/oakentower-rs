//! Launch, flight and impact of projectiles.

use oakentower_records::{EventKind, EventPhase, Observed, Side};

use super::{CombatEngine, frame_timing, kind_bit, projectile_team};
use crate::effects::shock_events_on_hit;
use crate::mechanics::critical::{crit_roll, crit_vfx_rng_burn, scale_crit_value};
use crate::mechanics::damage::apply_direct_damage;
use crate::mechanics::flight::{HitOutline, drawn_outline};
use crate::mechanics::projectile::{ActiveProjectile, Point, ProjectileKind, StepResult, Team};
use crate::mechanics::targeting::draw_projectile_y_target;
use crate::quirks::GameQuirk;
use crate::state::{CombatProjectile, CombatState};
use crate::visuals::impact_words;

/// Launch speed of Warrior Shield's orb in pixels per 1/120 s.
const ORB_SPEED: f64 = 15.0;

/// Size of Warrior Shield's orb, the same as Frostbound's.
const ORB_SCALE: f64 = 2.0;

/// Hit distance of Warrior Shield's orb, calibrated with Frostbound's orb.
const ORB_HIT_DISTANCE: f64 = 42.0;

/// Target X of Warrior Shield's orb. It lies closer than that of items that shoot.
const fn orb_target_x(team: Team) -> f64 {
    match team {
        Team::Player => 975.0,
        Team::Enemy => 420.0,
    }
}

impl CombatEngine {
    /// Launches a projectile with fixed damage that carries none of the item's own stats.
    pub(super) fn launch_orb(&mut self, owner: Side, source_instance_id: u64, damage: f64) {
        let items = &self.state.tower(owner).items;
        let Some(item) = items.iter().find(|it| it.instance_id == source_instance_id) else {
            return;
        };
        let origin = item.position;
        let team = projectile_team(owner);
        let target = Point {
            x: orb_target_x(team),
            y: draw_projectile_y_target(
                self.state
                    .rng
                    .decision(crate::state::random::Cause::Projectile),
            ) as f64,
        };
        let kind = ProjectileKind::GlowingOrb;
        let mut orb = ActiveProjectile::spawn(
            kind,
            team,
            origin,
            target,
            ORB_SPEED,
            ORB_SCALE,
            self.state.clock,
            &mut self.state.rng,
        );
        orb.hit_distance = ORB_HIT_DISTANCE;
        if self
            .state
            .clock
            .quirks
            .has(GameQuirk::SpinChangesHitDistance)
        {
            orb.set_outline(HitOutline {
                scale: ORB_SCALE,
                ..drawn_outline("", kind)
            });
        }
        self.launch_fixed_projectile(owner, source_instance_id, origin, orb, damage);
    }

    /// Adds a projectile that only deals `damage` and never crits.
    pub(super) fn launch_fixed_projectile(
        &mut self,
        owner: Side,
        source_instance_id: u64,
        origin: Point,
        mut active: ActiveProjectile,
        damage: f64,
    ) {
        let first_step = self.launch(&mut active);
        let id = self.state.next_projectile_id;
        self.state.next_projectile_id = id.saturating_add(1);
        let target_side = CombatState::opposing_side(owner);
        self.flying_kinds |= kind_bit(active.kind);
        self.state.projectiles.push(CombatProjectile {
            id,
            source_instance_id,
            owner,
            target_side,
            active,
            damage,
            crit_percent: 0.0,
            cast_is_crit: false,
            bleed: 0.0,
            burn: 0.0,
            poison: 0.0,
            shock: 0.0,
            shield: 0.0,
            has_lifesteal: false,
            parent_pos: Some(origin),
            first_step,
            launch_tick: self.state.tick,
        });
        if self.recorder.is_enabled() {
            let vitals = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                EventPhase::Trigger,
                owner,
                || EventKind::ProjectileSpawn {
                    projectile_id: Observed::Observed(id),
                    source_instance_id: Observed::Observed(source_instance_id),
                    target_side,
                    damage: Observed::Observed(damage),
                    is_crit: Observed::Observed(false),
                },
                vitals,
                vitals,
                cursor,
            );
        }
    }

    /// Moves all projectiles of one kind and resolves their hits.
    pub(super) fn step_projectiles(&mut self, kind: ProjectileKind) {
        let clock = self.state.clock;
        let timing = frame_timing(&self.frame_times, self.state.tick, self.default_timing);
        let steps = self.projectile_steps();
        let mut index = 0;
        // Projectiles launched by the hits go to the end of the list and wait for the next tick.
        let mut end = self.state.projectiles.len();
        while index < end {
            let proj = &mut self.state.projectiles[index];
            if proj.active.kind != kind || proj.first_step > self.state.tick {
                index += 1;
                continue;
            }
            let mut result = StepResult::Flying;
            for _ in 0..steps {
                result = proj
                    .active
                    .step(clock, timing, proj.parent_pos, &mut self.state.rng);
                if result != StepResult::Flying {
                    break;
                }
            }
            if result == StepResult::Flying {
                if self.config.emit_projectile_steps {
                    self.record_projectile_step(index);
                }
                index += 1;
                continue;
            }
            let proj = self.state.projectiles.remove(index);
            end -= 1;
            if let StepResult::Impact {
                deals_impact_damage: true,
                ..
            } = result
            {
                self.draw_visual(impact_words(proj.active.kind).0);
                self.resolve_projectile_impact(&proj);
            }
        }
    }

    fn record_projectile_step(&mut self, index: usize) {
        let vitals = self.state.vital_snapshot();
        let cursor = self.prng_cursor();
        let proj = &self.state.projectiles[index];
        self.recorder.push(
            EventPhase::ProjectileStep,
            proj.owner,
            || EventKind::Custom {
                name: "projectile_step".to_owned(),
                value: Observed::Observed(proj.active.position.x),
                note: format!("id={} y={:.3}", proj.id, proj.active.position.y),
            },
            vitals,
            vitals,
            cursor,
        );
    }

    /// Handles the launch tick and returns the first tick on which the projectile moves normally.
    ///
    /// A projectile launched during the turns of a tick drifts once at launch speed, even if its
    /// kind would still have a turn. One launched by a timer moves normally on the same tick, so a
    /// curve takes its first step at launch speed.
    pub(super) fn launch(&self, projectile: &mut ActiveProjectile) -> u32 {
        if self.current_rank.is_none() {
            return self.state.tick;
        }
        projectile.drift();
        self.state.tick + 1
    }

    /// Resolves projectile impact damage and secondary effects.
    pub(super) fn resolve_projectile_impact(&mut self, proj: &CombatProjectile) {
        let rolls_again = self
            .state
            .clock
            .quirks
            .has(GameQuirk::RangedCastRollsTwoCrits);
        let is_crit = if rolls_again {
            crit_roll(self.state.rng.crit(proj.crit_percent), proj.crit_percent).is_crit
        } else {
            proj.cast_is_crit
        };
        let mult = if is_crit {
            if self.draws_estimated_visuals() {
                let _ = crit_vfx_rng_burn(self.state.rng.cosmetic());
            }
            self.state.tower(proj.owner).crit_multiplier()
        } else {
            1.0
        };

        let eff_damage = if is_crit {
            scale_crit_value(proj.damage, mult)
        } else {
            proj.damage
        };
        let (owner, source) = (proj.owner, proj.source_instance_id);
        let phase = EventPhase::ProjectileImpact;

        // Bleed applies before the damage, which includes the Bleed on the target.
        if proj.bleed > 0.0 {
            self.apply_bleed(phase, owner, proj.target_side, source, proj.bleed);
        }

        let total_damage = if eff_damage > 0.0 {
            eff_damage + self.state.tower(proj.target_side).statuses.bleed
        } else {
            0.0
        };

        let before = self.snapshot_vitals();
        let dmg_res = if total_damage > 0.0 {
            self.draw_attack(proj.target_side, total_damage);
            let res = apply_direct_damage(
                &mut self.state.tower_mut(proj.target_side).health,
                total_damage,
                true,
            );
            self.state.tower_mut(proj.owner).total_damage_dealt += res.requested;
            self.credit_hit(
                proj.owner,
                proj.source_instance_id,
                eff_damage,
                total_damage - eff_damage,
            );
            res
        } else {
            crate::mechanics::damage::DamageResult {
                requested: 0.0,
                shield_absorbed: 0.0,
                hp_lost: 0.0,
                counts_toward_totals: true,
            }
        };
        if self.recorder.is_enabled() {
            let after = self.state.vital_snapshot();
            let cursor = self.prng_cursor();

            self.recorder.push(
                EventPhase::ProjectileImpact,
                proj.target_side,
                || EventKind::ProjectileImpact {
                    projectile_id: Observed::Observed(proj.id),
                    source_instance_id: Observed::Observed(proj.source_instance_id),
                    target_side: proj.target_side,
                    damage: Observed::Observed(dmg_res.requested),
                    is_crit: Observed::Observed(is_crit),
                    shield_absorbed: Observed::Observed(dmg_res.shield_absorbed),
                },
                before,
                after,
                cursor,
            );
        }

        if proj.has_lifesteal {
            self.apply_lifesteal(phase, owner, source, dmg_res.requested);
        }

        self.gain_shield(phase, owner, source, proj.shield);
        self.apply_burn(phase, owner, source, proj.burn);
        self.apply_poison(phase, owner, source, proj.poison);
        self.apply_shock(phase, owner, source, proj.shock);
        if proj.active.kind != ProjectileKind::Artillery && self.state.tower(owner).has_tempest {
            let events = {
                let mut items = self.state.tower(owner).items.iter();
                items
                    .find(|it| it.instance_id == source)
                    .map_or(0, |it| shock_events_on_hit(&it.slug, it.tier))
            };
            self.discharge_after_hit(proj.target_side, events);
        }
        self.draw_visual(impact_words(proj.active.kind).1);
    }
}
