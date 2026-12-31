//! Shared validation issues, numeric checks, and generic divergence reporting.

use serde::Serialize;
use std::fmt;

use oakentower_model::SLOT_COUNT;

use crate::observed::Observed;

/// Structural or semantic validation issue found in a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub field: String,
    pub message: String,
}

impl Issue {
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

/// First divergence detected between an expected recording and an actual run,
/// parameterized by the format's location type `L`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Divergence<L> {
    pub location: L,
    pub field: String,
    pub expected: String,
    pub actual: String,
}

impl<L> Divergence<L> {
    pub fn new(
        location: L,
        field: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        Self {
            location,
            field: field.into(),
            expected: expected.into(),
            actual: actual.into(),
        }
    }
}

impl<L: fmt::Display> fmt::Display for Divergence<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "divergence at {} on {}: expected {}, actual {}",
            self.location, self.field, self.expected, self.actual
        )
    }
}

/// Slots count row by row from 0 (top left) to 5 (bottom right) on each side.
pub fn check_slot_index(field: impl Into<String>, index: u16, issues: &mut Vec<Issue>) {
    if index >= SLOT_COUNT {
        issues.push(Issue::new(
            field,
            format!("slot index must be 0 to 5, found {index}"),
        ));
    }
}

pub fn check_finite(field: impl Into<String>, value: f64, issues: &mut Vec<Issue>) {
    if !value.is_finite() {
        issues.push(Issue::new(
            field,
            format!("value must be finite, found {value}"),
        ));
    }
}

pub fn check_observed_finite(
    field: impl Into<String>,
    value: Observed<f64>,
    issues: &mut Vec<Issue>,
) {
    if let Observed::Observed(v) = value {
        check_finite(field, v, issues);
    }
}

/// Returns `true` when both values are finite and within `tol`.
pub fn floats_match(expected: f64, actual: f64, tol: f64) -> bool {
    if !expected.is_finite() || !actual.is_finite() {
        return false;
    }
    (expected - actual).abs() <= tol
}

/// Compares two required values using `PartialEq`.
pub fn diff_eq<L: Clone, T: PartialEq + fmt::Debug>(
    location: &L,
    field: impl Into<String>,
    expected: &T,
    actual: &T,
) -> Option<Divergence<L>> {
    if expected == actual {
        None
    } else {
        Some(Divergence::new(
            location.clone(),
            field,
            format!("{expected:?}"),
            format!("{actual:?}"),
        ))
    }
}

/// Compares two [`Observed`] values using `PartialEq`.
///
/// An expected [`Observed::Unavailable`] field is skipped.
pub fn diff_observed_eq<L: Clone, T: PartialEq + fmt::Debug>(
    location: &L,
    field: impl Into<String>,
    expected: &Observed<T>,
    actual: &Observed<T>,
) -> Option<Divergence<L>> {
    match (expected, actual) {
        (Observed::Unavailable, _) => None,
        (Observed::Observed(exp), Observed::Unavailable) => Some(Divergence::new(
            location.clone(),
            field,
            format!("{exp:?}"),
            "Unavailable",
        )),
        (Observed::Observed(exp), Observed::Observed(act)) => {
            if exp == act {
                None
            } else {
                Some(Divergence::new(
                    location.clone(),
                    field,
                    format!("{exp:?}"),
                    format!("{act:?}"),
                ))
            }
        }
    }
}

/// Compares two [`Observed<f64>`] values within `tol`.
///
/// An expected [`Observed::Unavailable`] field is skipped.
pub fn diff_observed_f64<L: Clone>(
    location: &L,
    field: impl Into<String>,
    expected: Observed<f64>,
    actual: Observed<f64>,
    tol: f64,
) -> Option<Divergence<L>> {
    match (expected, actual) {
        (Observed::Unavailable, _) => None,
        (Observed::Observed(exp), Observed::Unavailable) => Some(Divergence::new(
            location.clone(),
            field,
            format!("{exp}"),
            "Unavailable",
        )),
        (Observed::Observed(exp), Observed::Observed(act)) => {
            if floats_match(exp, act, tol) {
                None
            } else {
                Some(Divergence::new(
                    location.clone(),
                    field,
                    format!("{exp}"),
                    format!("{act}"),
                ))
            }
        }
    }
}
