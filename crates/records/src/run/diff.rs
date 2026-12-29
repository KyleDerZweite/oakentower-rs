//! Diffing for [`RunRecord`].

use std::fmt;

use oakentower_model::Rotation;

use crate::board::{
    BoardSnapshot, EncounterChoice, ItemSnapshot, NumericTag, PrngSnapshot, RecordedStats,
    SlotSnapshot,
};
use crate::check::{Divergence, diff_eq, floats_match};
use crate::fight::{FinalState, ItemResult, OutcomeWinner, Side};
use crate::observed::Observed;
use crate::run::record::{RunDay, RunRecord};

/// Location of a divergence within a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunLocation {
    /// State in which the recording starts.
    Start,
    /// State at the start of a day, or a missing day.
    Day { day: u16 },
    /// 0-based position in the steps of a day.
    Step { day: u16, step: usize },
    /// End of the run.
    Outcome,
}

impl fmt::Display for RunLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start => f.write_str("start"),
            Self::Day { day } => write!(f, "day {day}"),
            Self::Step { day, step } => write!(f, "day {day} step {step}"),
            Self::Outcome => f.write_str("outcome"),
        }
    }
}

/// First divergence detected between an expected [`RunRecord`] and an actual run.
pub type RunDivergence = Divergence<RunLocation>;

/// Compares two runs (start, then each day, then the outcome) and returns the first divergence.
///
/// Any expected field marked [`Observed::Unavailable`] is skipped rather than treated as a
/// mismatch, also inside boards and offers. Lists are compared in order. The headers are not
/// compared.
pub fn diff_runs(
    expected: &RunRecord,
    actual: &RunRecord,
    float_tol: f64,
) -> Option<RunDivergence> {
    first_divergence(expected, actual, float_tol.max(0.0)).err()
}

fn first_divergence(
    expected: &RunRecord,
    actual: &RunRecord,
    tol: f64,
) -> Result<(), RunDivergence> {
    let at = |location| DiffCtx { location, tol };

    expected
        .start
        .diff(&actual.start, &at(RunLocation::Start), "start")?;

    for (idx, (exp, act)) in expected.days.iter().zip(&actual.days).enumerate() {
        diff_day(exp, act, tol, &format!("days[{idx}]"))?;
    }
    let common = expected.days.len().min(actual.days.len());
    if let Some(extra) = expected.days.get(common).or(actual.days.get(common)) {
        let ctx = at(RunLocation::Day { day: extra.day });
        ctx.eq("days.len", &expected.days.len(), &actual.days.len())?;
    }

    expected
        .outcome
        .diff(&actual.outcome, &at(RunLocation::Outcome), "outcome")
}

fn diff_day(expected: &RunDay, actual: &RunDay, tol: f64, path: &str) -> Result<(), RunDivergence> {
    let day = expected.day;
    let day_ctx = DiffCtx {
        location: RunLocation::Day { day },
        tol,
    };
    day_ctx.eq(&format!("{path}.day"), &expected.day, &actual.day)?;
    expected
        .start
        .diff(&actual.start, &day_ctx, &format!("{path}.start"))?;
    expected
        .teammate
        .diff(&actual.teammate, &day_ctx, &format!("{path}.teammate"))?;

    let step_ctx = |step| DiffCtx {
        location: RunLocation::Step { day, step },
        tol,
    };
    for (idx, (exp, act)) in expected.steps.iter().zip(&actual.steps).enumerate() {
        exp.diff(act, &step_ctx(idx), &format!("{path}.steps[{idx}]"))?;
    }
    let common = expected.steps.len().min(actual.steps.len());
    step_ctx(common).eq(
        &format!("{path}.steps.len"),
        &expected.steps.len(),
        &actual.steps.len(),
    )
}

/// Where a comparison happens and how close floats have to be.
pub(super) struct DiffCtx {
    pub(super) location: RunLocation,
    tol: f64,
}

impl DiffCtx {
    fn eq<T: PartialEq + fmt::Debug>(
        &self,
        path: &str,
        expected: &T,
        actual: &T,
    ) -> Result<(), RunDivergence> {
        diff_eq(&self.location, path, expected, actual).map_or(Ok(()), Err)
    }
}

/// Field-by-field comparison that skips unavailable expected values at every depth.
pub(super) trait DiffValue {
    fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence>;
}

macro_rules! diff_struct {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        impl $crate::run::diff::DiffValue for $name {
            fn diff(
                &self,
                actual: &Self,
                ctx: &$crate::run::diff::DiffCtx,
                path: &str,
            ) -> Result<(), $crate::run::diff::RunDivergence> {
                let Self { $($field),+, .. } = self;
                $(
                    let path_of_field = format!("{path}.{}", stringify!($field));
                    $crate::run::diff::DiffValue::diff(
                        $field,
                        &actual.$field,
                        ctx,
                        &path_of_field,
                    )?;
                )+
                Ok(())
            }
        }
    };
}
pub(super) use diff_struct;

macro_rules! diff_by_eq {
    ($($ty:ty),+ $(,)?) => {
        $(impl DiffValue for $ty {
            fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence> {
                ctx.eq(path, self, actual)
            }
        })+
    };
}

diff_by_eq!(
    bool,
    u8,
    u16,
    u32,
    u64,
    String,
    [u32; 16],
    Rotation,
    OutcomeWinner,
    Side,
);

impl DiffValue for f64 {
    fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence> {
        if floats_match(*self, *actual, ctx.tol) {
            Ok(())
        } else {
            Err(Divergence::new(
                ctx.location,
                path,
                self.to_string(),
                actual.to_string(),
            ))
        }
    }
}

impl DiffValue for (f64, f64) {
    fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence> {
        self.0.diff(&actual.0, ctx, &format!("{path}.x"))?;
        self.1.diff(&actual.1, ctx, &format!("{path}.y"))
    }
}

impl<T: DiffValue + fmt::Debug> DiffValue for Observed<T> {
    fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence> {
        match (self, actual) {
            (Self::Unavailable, _) => Ok(()),
            (Self::Observed(expected), Self::Observed(actual)) => expected.diff(actual, ctx, path),
            (Self::Observed(expected), Self::Unavailable) => Err(Divergence::new(
                ctx.location,
                path,
                format!("{expected:?}"),
                "Unavailable",
            )),
        }
    }
}

impl<T: DiffValue> DiffValue for Vec<T> {
    fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence> {
        for (idx, (expected, actual)) in self.iter().zip(actual).enumerate() {
            expected.diff(actual, ctx, &format!("{path}[{idx}]"))?;
        }
        ctx.eq(&format!("{path}.len"), &self.len(), &actual.len())
    }
}

/// Compares the stats like any other [`Observed`] value, which is not symmetric: a stat that only
/// `self` (the expected run) has is a divergence with the actual value `Unavailable`. A stat that
/// only the actual run has is skipped.
impl DiffValue for RecordedStats {
    fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence> {
        for key in Self::KEYS {
            if let (Some(expected), Some(actual)) = (self.get(key), actual.get(key)) {
                expected.diff(&actual, ctx, &format!("{path}.{key}"))?;
            }
        }
        Ok(())
    }
}

diff_struct!(PrngSnapshot {
    words,
    cursor,
    saved_seed
});
diff_struct!(NumericTag { key, value });
diff_struct!(EncounterChoice { day, slug });
diff_struct!(SlotSnapshot {
    index,
    slot_kind,
    stat,
    position
});
diff_struct!(ItemSnapshot {
    instance_id,
    slug,
    slot_index,
    tier,
    cooldown,
    base_cooldown,
    damage,
    crit_percent,
    position,
    rotation,
    granted_tags,
    stats,
    extra_tags,
});
diff_struct!(BoardSnapshot {
    hp,
    max_hp,
    shield,
    level,
    shock_damage,
    slots,
    items,
    encounters,
});
diff_struct!(ItemResult {
    side,
    instance_id,
    triggers,
    damage,
    shield,
    heal,
});

impl DiffValue for FinalState {
    fn diff(&self, actual: &Self, ctx: &DiffCtx, path: &str) -> Result<(), RunDivergence> {
        let Self {
            winner,
            final_tick,
            tie_breaker_used,
            player_hp,
            player_shield,
            opponent_hp,
            opponent_shield,
            items,
        } = self;
        let at = |field: &str| format!("{path}.{field}");
        winner.diff(&actual.winner, ctx, &at("winner"))?;
        final_tick.diff(&actual.final_tick, ctx, &at("final_tick"))?;
        tie_breaker_used.diff(&actual.tie_breaker_used, ctx, &at("tie_breaker_used"))?;
        player_hp.diff(&actual.player_hp, ctx, &at("player_hp"))?;
        player_shield.diff(&actual.player_shield, ctx, &at("player_shield"))?;
        opponent_hp.diff(&actual.opponent_hp, ctx, &at("opponent_hp"))?;
        opponent_shield.diff(&actual.opponent_shield, ctx, &at("opponent_shield"))?;

        // The list only holds observed items, so an item missing from `self` is skipped.
        for expected in items {
            let id = expected.instance_id;
            let item_path = at(&format!("items[id={id}]"));
            let found = actual
                .items
                .iter()
                .find(|item| (item.side, item.instance_id) == (expected.side, id));
            match found {
                Some(found) => expected.diff(found, ctx, &item_path)?,
                None => {
                    return Err(Divergence::new(
                        ctx.location,
                        item_path,
                        "a result",
                        "no result",
                    ));
                }
            }
        }
        Ok(())
    }
}
