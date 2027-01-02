//! Internal frame phases for the per-tick cycle: scheduled timers, main step, and end-of-tick cleanup.

/// Top-level per-frame execution phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramePhase {
    Scheduled,
    MainStep,
    EndStep,
}

/// Ordered scheduled sub-steps executed during [`FramePhase::Scheduled`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduledStep {
    /// Cooldown timers of the items. They cast on their own turn.
    Cooldown,
    FreezeExpiry,
    BurnTick,
    ProjectileLaunch,
    PoisonTick,
    /// Multicast beats of the items and Shock of both towers, in the shared
    /// [turn order](crate::timeline::turns).
    BeatsAndShock,
    ResultFreeze,
    ItemStartOfCombat,
}

impl ScheduledStep {
    /// Scheduled step iteration order within a frame.
    pub const ALL: [Self; 8] = [
        Self::Cooldown,
        Self::FreezeExpiry,
        Self::BurnTick,
        Self::ProjectileLaunch,
        Self::PoisonTick,
        Self::BeatsAndShock,
        Self::ResultFreeze,
        Self::ItemStartOfCombat,
    ];
}
