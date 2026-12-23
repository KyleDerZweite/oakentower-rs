use std::fmt;

use crate::metadata::Observed;
use crate::record::{CombatEvent, CombatFixture, EventKind, EventPhase, FinalState, VitalSnapshot};

/// First divergence detected between an expected `.otfr` recording and an actual run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergence {
    pub phase: EventPhase,
    pub tick: u32,
    pub order: u32,
    pub field: String,
    pub expected: String,
    pub actual: String,
}

impl Divergence {
    fn new(
        phase: EventPhase,
        tick: u32,
        order: u32,
        field: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        Self {
            phase,
            tick,
            order,
            field: field.into(),
            expected: expected.into(),
            actual: actual.into(),
        }
    }
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "divergence at tick {} order {} ({}) on {}: expected {}, actual {}",
            self.tick, self.order, self.phase, self.field, self.expected, self.actual
        )
    }
}

/// Compares two combat event streams and returns the first divergence.
///
/// Any expected field marked [`Observed::Unavailable`] is skipped rather than treated as a mismatch.
pub fn diff_events(
    expected: &[CombatEvent],
    actual: &[CombatEvent],
    float_tol: f64,
) -> Option<Divergence> {
    let tol = float_tol.max(0.0);
    let common_len = expected.len().min(actual.len());

    for idx in 0..common_len {
        let exp = &expected[idx];
        let act = &actual[idx];
        let ctx = EventCtx {
            phase: exp.phase,
            tick: exp.tick,
            order: exp.order,
            prefix: format!("events[{idx}]"),
        };

        if exp.tick != act.tick {
            return Some(ctx.mismatch("tick", exp.tick, act.tick));
        }
        if exp.order != act.order {
            return Some(ctx.mismatch("order", exp.order, act.order));
        }
        if exp.phase != act.phase {
            return Some(ctx.mismatch("phase", exp.phase, act.phase));
        }
        if exp.side != act.side {
            return Some(ctx.mismatch("side", exp.side, act.side));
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
        if let Some(div) = diff_observed_eq(&ctx, "prng_cursor", &exp.prng_cursor, &act.prng_cursor)
        {
            return Some(div);
        }
    }

    if expected.len() != actual.len() {
        let (phase, tick, order) = if let Some(ev) = expected.get(common_len) {
            (ev.phase, ev.tick, ev.order)
        } else if let Some(ev) = actual.get(common_len) {
            (ev.phase, ev.tick, ev.order)
        } else {
            (EventPhase::CombatEnd, 0, 0)
        };
        return Some(Divergence::new(
            phase,
            tick,
            order,
            "events.len",
            expected.len().to_string(),
            actual.len().to_string(),
        ));
    }

    None
}

/// Compares two final combat outcomes and returns the first divergence.
///
/// Any expected field marked [`Observed::Unavailable`] is skipped.
pub fn diff_outcome(
    expected: &FinalState,
    actual: &FinalState,
    float_tol: f64,
) -> Option<Divergence> {
    let tol = float_tol.max(0.0);
    let tick = expected
        .final_tick
        .unwrap_or(actual.final_tick.unwrap_or(0));
    let ctx = EventCtx {
        phase: EventPhase::CombatEnd,
        tick,
        order: 0,
        prefix: "outcome".to_owned(),
    };

    diff_observed_eq(&ctx, "winner", &expected.winner, &actual.winner)
        .or_else(|| diff_observed_eq(&ctx, "final_tick", &expected.final_tick, &actual.final_tick))
        .or_else(|| {
            diff_observed_eq(
                &ctx,
                "tie_breaker_used",
                &expected.tie_breaker_used,
                &actual.tie_breaker_used,
            )
        })
        .or_else(|| diff_observed_f64(&ctx, "player_hp", expected.player_hp, actual.player_hp, tol))
        .or_else(|| {
            diff_observed_f64(
                &ctx,
                "player_shield",
                expected.player_shield,
                actual.player_shield,
                tol,
            )
        })
        .or_else(|| {
            diff_observed_f64(
                &ctx,
                "opponent_hp",
                expected.opponent_hp,
                actual.opponent_hp,
                tol,
            )
        })
        .or_else(|| {
            diff_observed_f64(
                &ctx,
                "opponent_shield",
                expected.opponent_shield,
                actual.opponent_shield,
                tol,
            )
        })
}

/// Compares two [`CombatFixture`] instances (events first, then final outcome).
pub fn diff_fixtures(
    expected: &CombatFixture,
    actual: &CombatFixture,
    float_tol: f64,
) -> Option<Divergence> {
    diff_events(&expected.events, &actual.events, float_tol)
        .or_else(|| diff_outcome(&expected.outcome, &actual.outcome, float_tol))
}

struct EventCtx {
    phase: EventPhase,
    tick: u32,
    order: u32,
    prefix: String,
}

impl EventCtx {
    fn field(&self, name: &str) -> String {
        format!("{}.{name}", self.prefix)
    }

    fn mismatch<T: fmt::Debug>(&self, name: &str, expected: T, actual: T) -> Divergence {
        Divergence::new(
            self.phase,
            self.tick,
            self.order,
            self.field(name),
            format!("{expected:?}"),
            format!("{actual:?}"),
        )
    }
}

fn diff_vitals(
    ctx: &EventCtx,
    label: &str,
    expected: &VitalSnapshot,
    actual: &VitalSnapshot,
    tol: f64,
) -> Option<Divergence> {
    diff_observed_f64(
        ctx,
        &format!("{label}.player_hp"),
        expected.player_hp,
        actual.player_hp,
        tol,
    )
    .or_else(|| {
        diff_observed_f64(
            ctx,
            &format!("{label}.player_shield"),
            expected.player_shield,
            actual.player_shield,
            tol,
        )
    })
    .or_else(|| {
        diff_observed_f64(
            ctx,
            &format!("{label}.opponent_hp"),
            expected.opponent_hp,
            actual.opponent_hp,
            tol,
        )
    })
    .or_else(|| {
        diff_observed_f64(
            ctx,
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
) -> Option<Divergence> {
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
        ) => diff_observed_eq(ctx, "kind.source_instance_id", e_id, a_id)
            .or_else(|| diff_observed_eq(ctx, "kind.source_slug", e_slug, a_slug))
            .or_else(|| diff_observed_eq(ctx, "kind.multicast_index", e_mc, a_mc)),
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
        ) => diff_observed_eq(ctx, "kind.projectile_id", e_pid, a_pid)
            .or_else(|| diff_observed_eq(ctx, "kind.source_instance_id", e_sid, a_sid))
            .or_else(|| diff_eq(ctx, "kind.target_side", e_side, a_side))
            .or_else(|| diff_observed_f64(ctx, "kind.damage", *e_dmg, *a_dmg, tol))
            .or_else(|| diff_observed_eq(ctx, "kind.is_crit", e_crit, a_crit)),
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
        ) => diff_observed_eq(ctx, "kind.projectile_id", e_pid, a_pid)
            .or_else(|| diff_observed_eq(ctx, "kind.source_instance_id", e_sid, a_sid))
            .or_else(|| diff_eq(ctx, "kind.target_side", e_side, a_side))
            .or_else(|| diff_observed_f64(ctx, "kind.damage", *e_dmg, *a_dmg, tol))
            .or_else(|| diff_observed_eq(ctx, "kind.is_crit", e_crit, a_crit))
            .or_else(|| diff_observed_f64(ctx, "kind.shield_absorbed", *e_sh, *a_sh, tol)),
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
        ) => diff_observed_eq(ctx, "kind.source_instance_id", e_sid, a_sid)
            .or_else(|| diff_eq(ctx, "kind.target_side", e_side, a_side))
            .or_else(|| diff_observed_f64(ctx, "kind.amount", *e_amt, *a_amt, tol))
            .or_else(|| diff_observed_eq(ctx, "kind.is_crit", e_crit, a_crit))
            .or_else(|| diff_observed_f64(ctx, "kind.shield_absorbed", *e_sh, *a_sh, tol)),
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
        ) => diff_observed_eq(ctx, "kind.source_instance_id", e_sid, a_sid)
            .or_else(|| diff_eq(ctx, "kind.target_side", e_side, a_side))
            .or_else(|| diff_eq(ctx, "kind.status", e_st, a_st))
            .or_else(|| diff_observed_f64(ctx, "kind.stacks", *e_stacks, *a_stacks, tol)),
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
        ) => diff_eq(ctx, "kind.target_side", e_side, a_side)
            .or_else(|| diff_eq(ctx, "kind.status", e_st, a_st))
            .or_else(|| diff_observed_f64(ctx, "kind.stacks", *e_stacks, *a_stacks, tol))
            .or_else(|| diff_observed_f64(ctx, "kind.amount", *e_amt, *a_amt, tol)),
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
        ) => diff_observed_eq(ctx, "kind.source_instance_id", e_sid, a_sid)
            .or_else(|| diff_eq(ctx, "kind.target_side", e_side, a_side))
            .or_else(|| diff_observed_f64(ctx, "kind.amount", *e_amt, *a_amt, tol)),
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
        ) => diff_observed_eq(ctx, "kind.source_instance_id", e_sid, a_sid)
            .or_else(|| diff_eq(ctx, "kind.target_side", e_side, a_side))
            .or_else(|| diff_observed_eq(ctx, "kind.status", e_st, a_st))
            .or_else(|| diff_observed_f64(ctx, "kind.stacks_removed", *e_rem, *a_rem, tol)),
        (
            EventKind::Multicast {
                source_instance_id: e_sid,
                count: e_cnt,
            },
            EventKind::Multicast {
                source_instance_id: a_sid,
                count: a_cnt,
            },
        ) => diff_observed_eq(ctx, "kind.source_instance_id", e_sid, a_sid)
            .or_else(|| diff_observed_eq(ctx, "kind.count", e_cnt, a_cnt)),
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
        ) => diff_eq(ctx, "kind.target_side", e_side, a_side)
            .or_else(|| diff_observed_f64(ctx, "kind.damage", *e_dmg, *a_dmg, tol))
            .or_else(|| diff_observed_eq(ctx, "kind.tick_index", e_idx, a_idx)),
        (
            EventKind::PrngCheckpoint {
                words: e_words,
                cursor: e_cur,
            },
            EventKind::PrngCheckpoint {
                words: a_words,
                cursor: a_cur,
            },
        ) => diff_observed_eq(ctx, "kind.words", e_words, a_words)
            .or_else(|| diff_observed_eq(ctx, "kind.cursor", e_cur, a_cur)),
        (
            EventKind::Death {
                target_side: e_side,
            },
            EventKind::Death {
                target_side: a_side,
            },
        ) => diff_eq(ctx, "kind.target_side", e_side, a_side),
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
        ) => diff_eq(ctx, "kind.name", e_name, a_name)
            .or_else(|| diff_observed_f64(ctx, "kind.value", *e_val, *a_val, tol))
            .or_else(|| diff_eq(ctx, "kind.note", e_note, a_note)),
        _ => Some(Divergence::new(
            ctx.phase,
            ctx.tick,
            ctx.order,
            ctx.field("kind"),
            expected.variant_name(),
            actual.variant_name(),
        )),
    }
}

fn diff_eq<T: PartialEq + fmt::Debug>(
    ctx: &EventCtx,
    field: &str,
    expected: &T,
    actual: &T,
) -> Option<Divergence> {
    if expected == actual {
        None
    } else {
        Some(ctx.mismatch(field, expected, actual))
    }
}

fn diff_observed_eq<T: PartialEq + fmt::Debug>(
    ctx: &EventCtx,
    field: &str,
    expected: &Observed<T>,
    actual: &Observed<T>,
) -> Option<Divergence> {
    match (expected, actual) {
        (Observed::Unavailable, _) => None,
        (Observed::Observed(exp), Observed::Unavailable) => Some(Divergence::new(
            ctx.phase,
            ctx.tick,
            ctx.order,
            ctx.field(field),
            format!("{exp:?}"),
            "Unavailable",
        )),
        (Observed::Observed(exp), Observed::Observed(act)) => {
            if exp == act {
                None
            } else {
                Some(ctx.mismatch(field, exp, act))
            }
        }
    }
}

fn diff_observed_f64(
    ctx: &EventCtx,
    field: &str,
    expected: Observed<f64>,
    actual: Observed<f64>,
    tol: f64,
) -> Option<Divergence> {
    match (expected, actual) {
        (Observed::Unavailable, _) => None,
        (Observed::Observed(exp), Observed::Unavailable) => Some(Divergence::new(
            ctx.phase,
            ctx.tick,
            ctx.order,
            ctx.field(field),
            format!("{exp}"),
            "Unavailable",
        )),
        (Observed::Observed(exp), Observed::Observed(act)) => {
            if floats_match(exp, act, tol) {
                None
            } else {
                Some(Divergence::new(
                    ctx.phase,
                    ctx.tick,
                    ctx.order,
                    ctx.field(field),
                    format!("{exp}"),
                    format!("{act}"),
                ))
            }
        }
    }
}

fn floats_match(expected: f64, actual: f64, tol: f64) -> bool {
    if !expected.is_finite() || !actual.is_finite() {
        return false;
    }
    (expected - actual).abs() <= tol
}
