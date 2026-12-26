//! Event-stream and outcome diffing for [`FightRecord`].

use std::fmt;

use crate::check::{Divergence, diff_eq, diff_observed_eq, diff_observed_f64};
use crate::fight::record::{
    CombatEvent, EventKind, EventPhase, FightRecord, FinalState, ItemResult, VitalSnapshot,
};
use crate::fight::ticks::{ItemSample, TickSample};
use crate::observed::Observed;

/// Location of a divergence within a fight timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FightLocation {
    pub tick: u32,
    pub order: u32,
    pub phase: EventPhase,
}

impl FightLocation {
    pub const fn new(tick: u32, order: u32, phase: EventPhase) -> Self {
        Self { tick, order, phase }
    }
}

impl fmt::Display for FightLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "tick {} order {} ({})",
            self.tick, self.order, self.phase
        )
    }
}

/// First divergence detected between an expected [`FightRecord`] and an actual run.
pub type FightDivergence = Divergence<FightLocation>;

/// Compares two combat event streams and returns the first divergence.
///
/// Any expected field marked [`Observed::Unavailable`] is skipped rather than treated as a mismatch.
pub fn diff_events(
    expected: &[CombatEvent],
    actual: &[CombatEvent],
    float_tol: f64,
) -> Option<FightDivergence> {
    let tol = float_tol.max(0.0);
    let common_len = expected.len().min(actual.len());

    for idx in 0..common_len {
        let exp = &expected[idx];
        let act = &actual[idx];
        let ctx = EventCtx {
            // An extra or missing event shifts the rest, so the earlier one is the difference.
            location: if (act.tick, act.order) < (exp.tick, exp.order) {
                FightLocation::new(act.tick, act.order, act.phase)
            } else {
                FightLocation::new(exp.tick, exp.order, exp.phase)
            },
            prefix: format!("events[{idx}]"),
        };

        if let Some(div) = ctx.eq("tick", &exp.tick, &act.tick) {
            return Some(div);
        }
        if let Some(div) = ctx.eq("order", &exp.order, &act.order) {
            return Some(div);
        }
        if let Some(div) = ctx.eq("phase", &exp.phase, &act.phase) {
            return Some(div);
        }
        if let Some(div) = ctx.eq("side", &exp.side, &act.side) {
            return Some(div);
        }
        if let Some(div) = diff_event_kind(&ctx, &exp.kind, &act.kind, tol) {
            return Some(div);
        }
        if let Some(div) = diff_vitals(&ctx, "before", &exp.before, &act.before, tol) {
            return Some(div);
        }
        if let Some(div) = diff_vitals(&ctx, "after", &exp.after, &act.after, tol) {
            return Some(div);
        }
        if let Some(div) = ctx.observed_eq("prng_cursor", &exp.prng_cursor, &act.prng_cursor) {
            return Some(div);
        }
    }

    if expected.len() != actual.len() {
        let location = if let Some(ev) = expected.get(common_len) {
            FightLocation::new(ev.tick, ev.order, ev.phase)
        } else if let Some(ev) = actual.get(common_len) {
            FightLocation::new(ev.tick, ev.order, ev.phase)
        } else {
            FightLocation::new(0, 0, EventPhase::CombatEnd)
        };
        return Some(Divergence::new(
            location,
            "events.len",
            expected.len().to_string(),
            actual.len().to_string(),
        ));
    }

    None
}

/// Compares two final combat outcomes exactly and returns the first divergence.
///
/// Any expected field marked [`Observed::Unavailable`] is skipped. HP values are
/// compared directly without clamping (negative overkill HP is preserved). Only items listed in
/// `expected` are compared.
pub fn diff_outcome(
    expected: &FinalState,
    actual: &FinalState,
    float_tol: f64,
) -> Option<FightDivergence> {
    let tol = float_tol.max(0.0);
    let tick = expected
        .final_tick
        .unwrap_or(actual.final_tick.unwrap_or(0));
    let ctx = EventCtx {
        location: FightLocation::new(tick, 0, EventPhase::CombatEnd),
        prefix: "outcome".to_owned(),
    };

    ctx.observed_eq("winner", &expected.winner, &actual.winner)
        .or_else(|| ctx.observed_eq("final_tick", &expected.final_tick, &actual.final_tick))
        .or_else(|| {
            ctx.observed_eq(
                "tie_breaker_used",
                &expected.tie_breaker_used,
                &actual.tie_breaker_used,
            )
        })
        .or_else(|| ctx.observed_f64("player_hp", expected.player_hp, actual.player_hp, tol))
        .or_else(|| {
            ctx.observed_f64(
                "player_shield",
                expected.player_shield,
                actual.player_shield,
                tol,
            )
        })
        .or_else(|| ctx.observed_f64("opponent_hp", expected.opponent_hp, actual.opponent_hp, tol))
        .or_else(|| {
            ctx.observed_f64(
                "opponent_shield",
                expected.opponent_shield,
                actual.opponent_shield,
                tol,
            )
        })
        .or_else(|| {
            let mut items = expected.items.iter();
            items.find_map(|item| diff_item_result(&ctx, item, &actual.items, tol))
        })
}

fn diff_item_result(
    ctx: &EventCtx,
    expected: &ItemResult,
    actual: &[ItemResult],
    tol: f64,
) -> Option<FightDivergence> {
    let (side, id) = (expected.side, expected.instance_id);
    let name = format!("items[{side:?} id={id}]");
    let Some(actual) = actual
        .iter()
        .find(|item| (item.side, item.instance_id) == (side, id))
    else {
        return Some(Divergence::new(
            ctx.location,
            ctx.field(&name),
            "a result",
            "no result",
        ));
    };
    let field = |field: &str| format!("{name}.{field}");
    ctx.observed_eq(&field("triggers"), &expected.triggers, &actual.triggers)
        .or_else(|| ctx.observed_f64(&field("damage"), expected.damage, actual.damage, tol))
        .or_else(|| ctx.observed_f64(&field("shield"), expected.shield, actual.shield, tol))
        .or_else(|| ctx.observed_f64(&field("heal"), expected.heal, actual.heal, tol))
}

/// Compares every expected tick sample with the actual sample of the same tick.
///
/// Ticks without an expected sample and [`Observed::Unavailable`] fields are skipped.
pub fn diff_ticks(
    expected: &[TickSample],
    actual: &[TickSample],
    float_tol: f64,
) -> Option<FightDivergence> {
    let tol = float_tol.max(0.0);
    expected.iter().find_map(|exp| {
        let ctx = EventCtx {
            location: FightLocation::new(exp.tick, 0, EventPhase::StepEnd),
            prefix: "tick".to_owned(),
        };
        let Ok(idx) = actual.binary_search_by_key(&exp.tick, |sample| sample.tick) else {
            return Some(Divergence::new(
                ctx.location,
                "tick",
                "a sample",
                "no sample, the fight ended before or was not sampled",
            ));
        };
        let act = &actual[idx];
        let towers = [
            ("player", exp.player, act.player),
            ("opponent", exp.opponent, act.opponent),
        ];
        towers
            .into_iter()
            .find_map(|(side, exp, act)| {
                exp.fields()
                    .into_iter()
                    .zip(act.fields())
                    .find_map(|((name, exp), (_, act))| {
                        ctx.observed_f64(&format!("{side}.{name}"), exp, act, tol)
                    })
            })
            .or_else(|| {
                exp.items
                    .iter()
                    .find_map(|item| diff_item(&ctx, item, &act.items, tol))
            })
            .or_else(|| ctx.observed_eq("prng_cursor", &exp.prng_cursor, &act.prng_cursor))
            .or_else(|| ctx.observed_eq("prng_words", &exp.prng_words, &act.prng_words))
    })
}

fn diff_item(
    ctx: &EventCtx,
    expected: &ItemSample,
    actual: &[ItemSample],
    tol: f64,
) -> Option<FightDivergence> {
    let id = expected.instance_id;
    let name = format!("items[id={id}]");
    let Some(actual) = actual.iter().find(|item| item.instance_id == id) else {
        return Some(Divergence::new(
            ctx.location,
            ctx.field(&name),
            "a sample",
            "no sample",
        ));
    };
    expected
        .fields()
        .into_iter()
        .zip(actual.fields())
        .find_map(|((field, exp), (_, act))| {
            ctx.observed_f64(&format!("{name}.{field}"), exp, act, tol)
        })
}

/// First divergence of the observed events and ticks, whichever comes earlier in the fight.
///
/// On the same tick the event is reported, since it says more about the cause.
pub(crate) fn diff_timeline(
    expected: &FightRecord,
    actual_events: &[CombatEvent],
    actual_ticks: &[TickSample],
    float_tol: f64,
) -> Option<FightDivergence> {
    let events = match &expected.events {
        Observed::Observed(events) => diff_events(events, actual_events, float_tol),
        Observed::Unavailable => None,
    };
    let ticks = diff_ticks(&expected.ticks, actual_ticks, float_tol);
    events
        .into_iter()
        .chain(ticks)
        .min_by_key(|divergence| divergence.location.tick)
}

/// Compares two [`FightRecord`] instances (events and ticks first, then final outcome).
pub fn diff_fights(
    expected: &FightRecord,
    actual: &FightRecord,
    float_tol: f64,
) -> Option<FightDivergence> {
    diff_timeline(expected, actual.events(), &actual.ticks, float_tol)
        .or_else(|| diff_outcome(&expected.outcome, &actual.outcome, float_tol))
}

struct EventCtx {
    location: FightLocation,
    prefix: String,
}

impl EventCtx {
    fn field(&self, name: &str) -> String {
        format!("{}.{name}", self.prefix)
    }

    fn eq<T: PartialEq + fmt::Debug>(
        &self,
        name: &str,
        expected: &T,
        actual: &T,
    ) -> Option<FightDivergence> {
        diff_eq(&self.location, self.field(name), expected, actual)
    }

    fn observed_eq<T: PartialEq + fmt::Debug>(
        &self,
        name: &str,
        expected: &Observed<T>,
        actual: &Observed<T>,
    ) -> Option<FightDivergence> {
        diff_observed_eq(&self.location, self.field(name), expected, actual)
    }

    fn observed_f64(
        &self,
        name: &str,
        expected: Observed<f64>,
        actual: Observed<f64>,
        tol: f64,
    ) -> Option<FightDivergence> {
        diff_observed_f64(&self.location, self.field(name), expected, actual, tol)
    }
}

fn diff_vitals(
    ctx: &EventCtx,
    label: &str,
    expected: &VitalSnapshot,
    actual: &VitalSnapshot,
    tol: f64,
) -> Option<FightDivergence> {
    ctx.observed_f64(
        &format!("{label}.player_hp"),
        expected.player_hp,
        actual.player_hp,
        tol,
    )
    .or_else(|| {
        ctx.observed_f64(
            &format!("{label}.player_shield"),
            expected.player_shield,
            actual.player_shield,
            tol,
        )
    })
    .or_else(|| {
        ctx.observed_f64(
            &format!("{label}.opponent_hp"),
            expected.opponent_hp,
            actual.opponent_hp,
            tol,
        )
    })
    .or_else(|| {
        ctx.observed_f64(
            &format!("{label}.opponent_shield"),
            expected.opponent_shield,
            actual.opponent_shield,
            tol,
        )
    })
}

fn diff_event_kind(
    ctx: &EventCtx,
    expected: &EventKind,
    actual: &EventKind,
    tol: f64,
) -> Option<FightDivergence> {
    match (expected, actual) {
        (
            EventKind::Trigger {
                source_instance_id: e_id,
                source_slug: e_slug,
                multicast_index: e_mc,
            },
            EventKind::Trigger {
                source_instance_id: a_id,
                source_slug: a_slug,
                multicast_index: a_mc,
            },
        ) => ctx
            .observed_eq("kind.source_instance_id", e_id, a_id)
            .or_else(|| ctx.observed_eq("kind.source_slug", e_slug, a_slug))
            .or_else(|| ctx.observed_eq("kind.multicast_index", e_mc, a_mc)),
        (
            EventKind::ProjectileSpawn {
                projectile_id: e_pid,
                source_instance_id: e_sid,
                target_side: e_side,
                damage: e_dmg,
                is_crit: e_crit,
            },
            EventKind::ProjectileSpawn {
                projectile_id: a_pid,
                source_instance_id: a_sid,
                target_side: a_side,
                damage: a_dmg,
                is_crit: a_crit,
            },
        ) => ctx
            .observed_eq("kind.projectile_id", e_pid, a_pid)
            .or_else(|| ctx.observed_eq("kind.source_instance_id", e_sid, a_sid))
            .or_else(|| ctx.eq("kind.target_side", e_side, a_side))
            .or_else(|| ctx.observed_f64("kind.damage", *e_dmg, *a_dmg, tol))
            .or_else(|| ctx.observed_eq("kind.is_crit", e_crit, a_crit)),
        (
            EventKind::ProjectileImpact {
                projectile_id: e_pid,
                source_instance_id: e_sid,
                target_side: e_side,
                damage: e_dmg,
                is_crit: e_crit,
                shield_absorbed: e_sh,
            },
            EventKind::ProjectileImpact {
                projectile_id: a_pid,
                source_instance_id: a_sid,
                target_side: a_side,
                damage: a_dmg,
                is_crit: a_crit,
                shield_absorbed: a_sh,
            },
        ) => ctx
            .observed_eq("kind.projectile_id", e_pid, a_pid)
            .or_else(|| ctx.observed_eq("kind.source_instance_id", e_sid, a_sid))
            .or_else(|| ctx.eq("kind.target_side", e_side, a_side))
            .or_else(|| ctx.observed_f64("kind.damage", *e_dmg, *a_dmg, tol))
            .or_else(|| ctx.observed_eq("kind.is_crit", e_crit, a_crit))
            .or_else(|| ctx.observed_f64("kind.shield_absorbed", *e_sh, *a_sh, tol)),
        (
            EventKind::DirectDamage {
                source_instance_id: e_sid,
                target_side: e_side,
                amount: e_amt,
                is_crit: e_crit,
                shield_absorbed: e_sh,
            },
            EventKind::DirectDamage {
                source_instance_id: a_sid,
                target_side: a_side,
                amount: a_amt,
                is_crit: a_crit,
                shield_absorbed: a_sh,
            },
        ) => ctx
            .observed_eq("kind.source_instance_id", e_sid, a_sid)
            .or_else(|| ctx.eq("kind.target_side", e_side, a_side))
            .or_else(|| ctx.observed_f64("kind.amount", *e_amt, *a_amt, tol))
            .or_else(|| ctx.observed_eq("kind.is_crit", e_crit, a_crit))
            .or_else(|| ctx.observed_f64("kind.shield_absorbed", *e_sh, *a_sh, tol)),
        (
            EventKind::StatusApply {
                source_instance_id: e_sid,
                target_side: e_side,
                status: e_st,
                stacks: e_stacks,
            },
            EventKind::StatusApply {
                source_instance_id: a_sid,
                target_side: a_side,
                status: a_st,
                stacks: a_stacks,
            },
        ) => ctx
            .observed_eq("kind.source_instance_id", e_sid, a_sid)
            .or_else(|| ctx.eq("kind.target_side", e_side, a_side))
            .or_else(|| ctx.eq("kind.status", e_st, a_st))
            .or_else(|| ctx.observed_f64("kind.stacks", *e_stacks, *a_stacks, tol)),
        (
            EventKind::StatusTick {
                target_side: e_side,
                status: e_st,
                stacks: e_stacks,
                amount: e_amt,
            },
            EventKind::StatusTick {
                target_side: a_side,
                status: a_st,
                stacks: a_stacks,
                amount: a_amt,
            },
        ) => ctx
            .eq("kind.target_side", e_side, a_side)
            .or_else(|| ctx.eq("kind.status", e_st, a_st))
            .or_else(|| ctx.observed_f64("kind.stacks", *e_stacks, *a_stacks, tol))
            .or_else(|| ctx.observed_f64("kind.amount", *e_amt, *a_amt, tol)),
        (
            EventKind::Heal {
                source_instance_id: e_sid,
                target_side: e_side,
                amount: e_amt,
            },
            EventKind::Heal {
                source_instance_id: a_sid,
                target_side: a_side,
                amount: a_amt,
            },
        )
        | (
            EventKind::ShieldGain {
                source_instance_id: e_sid,
                target_side: e_side,
                amount: e_amt,
            },
            EventKind::ShieldGain {
                source_instance_id: a_sid,
                target_side: a_side,
                amount: a_amt,
            },
        ) => ctx
            .observed_eq("kind.source_instance_id", e_sid, a_sid)
            .or_else(|| ctx.eq("kind.target_side", e_side, a_side))
            .or_else(|| ctx.observed_f64("kind.amount", *e_amt, *a_amt, tol)),
        (
            EventKind::Cleanse {
                source_instance_id: e_sid,
                target_side: e_side,
                status: e_st,
                stacks_removed: e_rem,
            },
            EventKind::Cleanse {
                source_instance_id: a_sid,
                target_side: a_side,
                status: a_st,
                stacks_removed: a_rem,
            },
        ) => ctx
            .observed_eq("kind.source_instance_id", e_sid, a_sid)
            .or_else(|| ctx.eq("kind.target_side", e_side, a_side))
            .or_else(|| ctx.observed_eq("kind.status", e_st, a_st))
            .or_else(|| ctx.observed_f64("kind.stacks_removed", *e_rem, *a_rem, tol)),
        (
            EventKind::Multicast {
                source_instance_id: e_sid,
                count: e_cnt,
            },
            EventKind::Multicast {
                source_instance_id: a_sid,
                count: a_cnt,
            },
        ) => ctx
            .observed_eq("kind.source_instance_id", e_sid, a_sid)
            .or_else(|| ctx.observed_eq("kind.count", e_cnt, a_cnt)),
        (
            EventKind::SuddenDeathTick {
                target_side: e_side,
                damage: e_dmg,
                tick_index: e_idx,
            },
            EventKind::SuddenDeathTick {
                target_side: a_side,
                damage: a_dmg,
                tick_index: a_idx,
            },
        ) => ctx
            .eq("kind.target_side", e_side, a_side)
            .or_else(|| ctx.observed_f64("kind.damage", *e_dmg, *a_dmg, tol))
            .or_else(|| ctx.observed_eq("kind.tick_index", e_idx, a_idx)),
        (
            EventKind::PrngCheckpoint {
                words: e_words,
                cursor: e_cur,
            },
            EventKind::PrngCheckpoint {
                words: a_words,
                cursor: a_cur,
            },
        ) => ctx
            .observed_eq("kind.words", e_words, a_words)
            .or_else(|| ctx.observed_eq("kind.cursor", e_cur, a_cur)),
        (
            EventKind::Death {
                target_side: e_side,
            },
            EventKind::Death {
                target_side: a_side,
            },
        ) => ctx.eq("kind.target_side", e_side, a_side),
        (
            EventKind::Custom {
                name: e_name,
                value: e_val,
                note: e_note,
            },
            EventKind::Custom {
                name: a_name,
                value: a_val,
                note: a_note,
            },
        ) => ctx
            .eq("kind.name", e_name, a_name)
            .or_else(|| ctx.observed_f64("kind.value", *e_val, *a_val, tol))
            .or_else(|| ctx.eq("kind.note", e_note, a_note)),
        _ => Some(Divergence::new(
            ctx.location,
            ctx.field("kind"),
            expected.variant_name(),
            actual.variant_name(),
        )),
    }
}
