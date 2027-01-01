//! The turn of an item: its cooldown, and what a melee or ranged cast does.

use oakentower_model::SlotKind;
use oakentower_records::{EventKind, EventPhase, Observed, Side};
use oakentower_rng::draws;

use super::{CastPayload, CombatEngine, extra_shot_offset, kind_bit, projectile_team};
use crate::effects::{CombatSignal, EFFECT_DARK_NECKLACE, EFFECT_DIAMOND_AXE, EFFECT_REPEATS_SOC};
use crate::mechanics::cooldown::{clamp_base_cooldown, restart_cooldown_timer};
use crate::mechanics::critical::{crit_roll, crit_vfx_rng_burn, scale_crit_value};
use crate::mechanics::damage::{apply_direct_damage, melee_hit_damage};
use crate::mechanics::flight::drawn_outline;
use crate::mechanics::projectile::{ActiveProjectile, Point, ProjectileKind, linear_target_x};
use crate::mechanics::targeting::draw_projectile_y_target;
use crate::quirks::GameQuirk;
use crate::state::{CombatProjectile, CombatState};
use crate::timeline::ordering::ItemRef;
use crate::timeline::quiet::turn_cooldown;
use crate::visuals::{DIAMOND_AXE_DRAWS, TARGET_HEIGHT_WORDS, cast_draws, cast_sound_words};

impl CombatEngine {
    /// Runs the turn of an item: its cast and the abilities that act on every turn.
    pub(super) fn step_item(&mut self, item_ref: ItemRef) {
        let item = &self.state.tower(item_ref.side).items[item_ref.index];
        let acts = item.acts_every_turn;
        // Diamond Axe checks the item it faces after its own cast, all others before.
        let acts_after_cast = acts && item.effect_flags & EFFECT_DIAMOND_AXE != 0;
        if acts && !acts_after_cast {
            self.step_every_turn(item_ref);
        }
        self.step_cooldown(item_ref);
        if acts_after_cast {
            self.step_every_turn(item_ref);
        }
    }

    /// Runs the ability of an item that [acts on every turn](crate::effects::acts_every_turn).
    fn step_every_turn(&mut self, item_ref: ItemRef) {
        self.step_executioner(item_ref);
        crate::effects::refill_faced_item(&mut self.state, item_ref.side, item_ref.index);
        let ItemRef { side, index, .. } = item_ref;
        if crate::effects::watch_faced_item(&mut self.state, side, index) {
            self.draw_effect(side, DIAMOND_AXE_DRAWS);
        }
    }

    /// Casts an item whose cooldown has run out.
    fn step_cooldown(&mut self, item_ref: ItemRef) {
        let clock = self.state.clock;
        let (should_fire_now, multicast_event) = {
            let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
            if !item.active {
                return;
            }
            // Items without a cooldown stay passive.
            let Some(rem) = item.cooldown_timer else {
                return;
            };
            item.base_cooldown = clamp_base_cooldown(item.base_cooldown);
            // The minimum only takes effect after a restart on this turn.
            let restart_length = item.active_cooldown;
            item.active_cooldown = turn_cooldown(item, clock);
            // An item without Charges stays at its full cooldown, so a refill starts a new one.
            if !item.has_charge() {
                item.hold_cooldown(clock);
                return;
            }
            if rem > 0.0 {
                return;
            }
            // The timer ends below 0 only if it keeps partial frames. The next cooldown is shorter
            // by that much.
            item.cooldown_timer = Some(restart_cooldown_timer(restart_length, clock) + rem);
            let bonus_mc = item.bonus_multicast();
            let fire_now = item.cast_queue.trigger_activation(bonus_mc, clock);
            if fire_now {
                item.multicast_cast_index = 0;
            }
            let mc_ev = if bonus_mc > 0 {
                Some((item.instance_id, (1u32.saturating_add(bonus_mc)) as u16))
            } else {
                None
            };
            (fire_now, mc_ev)
        };

        if let Some((source_instance_id, count)) = multicast_event
            && self.recorder.is_enabled()
        {
            let vitals = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                EventPhase::Trigger,
                item_ref.side,
                || EventKind::Multicast {
                    source_instance_id: Observed::Observed(source_instance_id),
                    count: Observed::Observed(count),
                },
                vitals,
                vitals,
                cursor,
            );
        }

        if should_fire_now {
            self.activate_item(item_ref.side, item_ref.index);
            let item = &mut self.state.tower_mut(item_ref.side).items[item_ref.index];
            if item.active && !item.has_charge() {
                item.hold_cooldown(clock);
            }
        }
    }

    /// Executes one item activation cast.
    pub(super) fn activate_item(&mut self, side: Side, index: usize) {
        let item = &mut self.state.tower_mut(side).items[index];
        if !item.active || !item.has_charge() {
            return;
        }
        if let Some(c) = item.charges_left.as_mut() {
            *c = (*c - 1.0).max(0.0);
        }
        item.casts = item.casts.saturating_add(1);
        item.totals.triggers = item.totals.triggers.saturating_add(1);
        item.cast_queue.activating = true;

        if self.recorder.is_enabled() {
            let vitals = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            let item = &self.state.tower(side).items[index];
            self.recorder.push(
                EventPhase::Trigger,
                side,
                || EventKind::Trigger {
                    source_instance_id: Observed::Observed(item.instance_id),
                    source_slug: Observed::Observed(item.slug.clone()),
                    multicast_index: Observed::Observed(item.multicast_cast_index),
                },
                vitals,
                vitals,
                cursor,
            );
        }

        let (mut payload, effect_flags) = {
            let item = &self.state.tower(side).items[index];
            (
                CastPayload {
                    instance_id: item.instance_id,
                    owner: side,
                    target_side: CombatState::opposing_side(side),
                    is_artillery_slot: item.slot_kind == SlotKind::Artillery,
                    tier: item.tier,
                    position: item.position,
                    is_ranged: item.is_ranged,
                    intrinsic_lifesteal: item.intrinsic_lifesteal,
                    projectile_kind: item.projectile_kind,
                    projectile_base_speed: item.projectile_base_speed,
                    projectile_scale: item.projectile_scale,
                    projectile_hit_distance: item.projectile_hit_distance,
                    projectile_half_size: item.projectile_half_size,
                    projectile_bbox: item.projectile_bbox,
                    damage: item.effective_damage(),
                    crit: item.effective_crit(),
                    shield: item.effective_shield(),
                    heal: item.effective_heal(),
                    bleed: item.effective_bleed(),
                    burn: item.effective_burn(),
                    poison: item.effective_poison(),
                    shock: item.effective_shock(),
                    lifesteal: item.lifesteal,
                },
                item.effect_flags,
            )
        };

        // Abilities that respond to a cast run before its hit. An item that strengthens itself
        // this way, such as Glacier, still hits with the stats it had before.
        crate::effects::apply_cast_listeners(&mut self.state, side, index);
        self.signal(
            EventPhase::Trigger,
            side,
            CombatSignal::Triggered { source_idx: index },
        );

        let crit_mult = if payload.is_ranged {
            self.execute_ranged_cast(&mut payload, index)
        } else {
            self.execute_melee_cast(&payload, index)
        };

        if self.config.exact_visuals {
            let effect = cast_draws(&self.state, side, index, crit_mult > 1.0);
            self.draw_effect(side, effect);
        }
        let before = self.snapshot_vitals();
        let outcome =
            crate::effects::apply_on_trigger_effect(&mut self.state, side, index, crit_mult);
        if self.recorder.is_enabled() {
            let slug = self.state.tower(side).items[index].slug.clone();
            self.record_vital_change(EventPhase::Trigger, side, &slug, before);
        }
        self.apply_trigger_outcome(&payload, index, outcome);
        if effect_flags & EFFECT_REPEATS_SOC != 0 {
            let slug = &self.state.tower(side).items[index].slug;
            if crate::effects::repeats_on_trigger(slug, payload.tier) {
                self.run_start_of_combat_effect(EventPhase::Trigger, side, index);
            }
        }
        if effect_flags & EFFECT_DARK_NECKLACE != 0 {
            let rounds = crate::effects::dark_necklace_rounds(payload.tier);
            self.repeat_start_of_combat(EventPhase::Trigger, side, rounds, true);
        }

        self.state.tower_mut(side).items[index]
            .cast_queue
            .activating = false;
    }

    /// Launches the projectiles of one cast and returns the cast's Crit multiplier.
    fn execute_ranged_cast(&mut self, payload: &mut CastPayload, index: usize) -> f64 {
        let clock = self.state.clock;

        // Early target Y-coordinate draw during ranged item activation
        let _yy = draw_projectile_y_target(self.state.rng.cosmetic());

        if self.config.model_extra_activation_rng && !self.config.exact_visuals {
            let _ = draws::single_word_below(self.state.rng.cosmetic(), 3);
        }

        if self.config.exact_visuals {
            let words = cast_sound_words(&self.state.tower(payload.owner).items[index].slug);
            self.draw_visual(words);
        }

        // Cast-time crit roll (projectile impact rolls its own independent crit)
        let spawn_crit = crit_roll(self.state.rng.crit(payload.crit), payload.crit);
        if spawn_crit.is_crit {
            self.respond_to_crit(payload.owner, index, payload.instance_id);
            // The projectile already carries damage gained from this Crit.
            payload.damage = self.state.tower(payload.owner).items[index].effective_damage();
        }
        self.draw_reactions(payload.owner, CombatSignal::Triggered { source_idx: index });

        let team = projectile_team(payload.owner);
        let item = &mut self.state.tower_mut(payload.owner).items[index];
        let shots_before = f64::from(item.shots_since_turn);
        item.shots_since_turn += 1;
        let mut target_x = linear_target_x(team);
        if clock.quirks.has(GameQuirk::SecondShotAimsFurther) {
            target_x += shots_before * extra_shot_offset(team);
        }
        let kind = payload.projectile_kind.unwrap_or(ProjectileKind::Arrow);
        let (speed, scale) = kind
            .fixed_launch(clock)
            .unwrap_or((payload.projectile_base_speed, payload.projectile_scale));

        // The projectile is created before its target height is drawn.
        let mut active = ActiveProjectile::spawn_then_aim(
            kind,
            team,
            payload.position,
            |rng| Point {
                x: target_x,
                y: draw_projectile_y_target(rng) as f64,
            },
            speed,
            scale,
            clock,
            self.state
                .rng
                .decision(crate::state::random::Cause::Projectile),
        );
        let target = Point {
            x: target_x,
            y: active.target.y,
        };

        active.hit_distance = payload.projectile_hit_distance;
        active.half_size = payload.projectile_half_size;
        active.bbox = payload.projectile_bbox;
        let first_step = self.launch(&mut active);

        let projectile_id = self.state.next_projectile_id;
        self.state.next_projectile_id = self.state.next_projectile_id.saturating_add(1);

        self.flying_kinds |= kind_bit(active.kind);
        self.state.projectiles.push(CombatProjectile {
            id: projectile_id,
            source_instance_id: payload.instance_id,
            owner: payload.owner,
            target_side: payload.target_side,
            active,
            damage: payload.damage,
            crit_percent: payload.crit,
            cast_is_crit: spawn_crit.is_crit,
            bleed: payload.bleed,
            burn: payload.burn,
            poison: payload.poison,
            shock: payload.shock,
            shield: self.shield_with_crit(payload.owner, payload.shield, spawn_crit.is_crit),
            has_lifesteal: payload.intrinsic_lifesteal || payload.lifesteal > 0.0,
            parent_pos: Some(payload.position),
            first_step,
            launch_tick: self.state.tick,
        });

        if self.recorder.is_enabled() {
            let vitals = self.state.vital_snapshot();
            let cursor = self.prng_cursor();
            self.recorder.push(
                EventPhase::Trigger,
                payload.owner,
                || EventKind::ProjectileSpawn {
                    projectile_id: Observed::Observed(projectile_id),
                    source_instance_id: Observed::Observed(payload.instance_id),
                    target_side: payload.target_side,
                    damage: Observed::Observed(payload.damage),
                    is_crit: Observed::Observed(spawn_crit.is_crit),
                },
                vitals,
                vitals,
                cursor,
            );
        }

        // The result screen uses the Crit of the cast, even if the projectile rolls again.
        let cast_damage = self.scale_if(spawn_crit.is_crit, payload.owner, payload.damage);
        self.count_damage(payload.owner, payload.instance_id, cast_damage);

        // A ranged item heals when it fires. Everything else lands with the projectile.
        let heal = self.heal_with_crit(payload.owner, payload.heal, spawn_crit.is_crit);
        self.gain_heal(
            EventPhase::Trigger,
            payload.owner,
            payload.instance_id,
            heal,
        );

        // Artillery slot spawns 2 bonus projectiles reusing `target_y`.
        if payload.is_artillery_slot {
            for _ in 0..2 {
                let mut art_active = ActiveProjectile::spawn_artillery_slot(
                    team,
                    payload.position,
                    target,
                    clock,
                    &mut self.state.rng,
                );
                if clock.quirks.has(GameQuirk::SpinChangesHitDistance) {
                    art_active.set_outline(drawn_outline("", art_active.kind));
                }
                self.launch_fixed_projectile(
                    payload.owner,
                    payload.instance_id,
                    payload.position,
                    art_active,
                    10.0,
                );
            }
        }

        if spawn_crit.is_crit {
            self.state.tower(payload.owner).crit_multiplier()
        } else {
            1.0
        }
    }

    /// Resolves the hit of one cast and returns its Crit multiplier.
    fn execute_melee_cast(&mut self, payload: &CastPayload, index: usize) -> f64 {
        if self.config.exact_visuals {
            let words = cast_sound_words(&self.state.tower(payload.owner).items[index].slug);
            self.draw_visual(TARGET_HEIGHT_WORDS + words);
        }
        if self.config.model_extra_activation_rng && !self.config.exact_visuals {
            let _ = draws::single_word_below(self.state.rng.cosmetic(), 3);
        }

        let crit = crit_roll(self.state.rng.crit(payload.crit), payload.crit);
        if crit.is_crit {
            self.respond_to_crit(payload.owner, index, payload.instance_id);
        }
        self.draw_reactions(payload.owner, CombatSignal::Triggered { source_idx: index });
        let mult = if crit.is_crit {
            if self.draws_estimated_visuals() {
                let _ = crit_vfx_rng_burn(self.state.rng.cosmetic());
            }
            self.state.tower(payload.owner).crit_multiplier()
        } else {
            1.0
        };

        // A Crit multiplies damage only. Debuffs, Shield and Heal keep their values.
        let eff_damage = if crit.is_crit {
            scale_crit_value(payload.damage, mult)
        } else {
            payload.damage
        };
        let eff_shield = self.shield_with_crit(payload.owner, payload.shield, crit.is_crit);
        let eff_heal = self.heal_with_crit(payload.owner, payload.heal, crit.is_crit);
        let (owner, source) = (payload.owner, payload.instance_id);
        let phase = EventPhase::Trigger;

        // Bleed applies before the damage, which includes the Bleed on the target.
        if payload.bleed > 0.0 {
            self.apply_bleed(phase, owner, payload.target_side, source, payload.bleed);
        }
        self.apply_shock(phase, owner, source, payload.shock);

        let total_damage = {
            let target = self.state.tower_mut(payload.target_side);
            melee_hit_damage(eff_damage, 0.0, &mut target.statuses.bleed)
        };

        if total_damage > 0.0 {
            self.count_damage(owner, source, eff_damage);
            self.draw_attack(payload.target_side, total_damage);
            let before = self.snapshot_vitals();
            let dmg_res = apply_direct_damage(
                &mut self.state.tower_mut(payload.target_side).health,
                total_damage,
                true,
            );
            self.state.tower_mut(payload.owner).total_damage_dealt += dmg_res.requested;
            self.credit_hit(
                payload.owner,
                payload.instance_id,
                eff_damage,
                total_damage - eff_damage,
            );
            if self.recorder.is_enabled() {
                let after = self.state.vital_snapshot();
                let cursor = self.prng_cursor();
                self.recorder.push(
                    EventPhase::Trigger,
                    payload.owner,
                    || EventKind::DirectDamage {
                        source_instance_id: Observed::Observed(payload.instance_id),
                        target_side: payload.target_side,
                        amount: Observed::Observed(dmg_res.requested),
                        is_crit: Observed::Observed(crit.is_crit),
                        shield_absorbed: Observed::Observed(dmg_res.shield_absorbed),
                    },
                    before,
                    after,
                    cursor,
                );
            }
        }

        self.gain_shield(phase, owner, source, eff_shield);
        self.gain_heal(phase, owner, source, eff_heal);
        if total_damage > 0.0 && (payload.intrinsic_lifesteal || payload.lifesteal > 0.0) {
            self.apply_lifesteal(phase, owner, source, total_damage);
        }
        self.apply_burn(phase, owner, source, payload.burn);
        self.apply_poison(phase, owner, source, payload.poison);
        mult
    }
}
