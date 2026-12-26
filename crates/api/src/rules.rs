use serde::Serialize;

/// What is known about a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// Recorded games show it.
    Confirmed,
    /// Not confirmed by a recording.
    Assumed,
}

/// A rule of a module and what is known about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RuleInfo {
    pub name: &'static str,
    pub evidence: Evidence,
}

pub(crate) const fn confirmed(name: &'static str) -> RuleInfo {
    RuleInfo {
        name,
        evidence: Evidence::Confirmed,
    }
}

pub(crate) const fn assumed(name: &'static str) -> RuleInfo {
    RuleInfo {
        name,
        evidence: Evidence::Assumed,
    }
}
