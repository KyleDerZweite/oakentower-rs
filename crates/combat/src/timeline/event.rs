//! Internal frame phases for the per-tick cycle: scheduled timers, main step, and end-of-tick cleanup.

use oakentower_otfr::EventPhase;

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
    ItemMulticastBeat,
    ItemStartOfCombat,
    ProjectileArming,
    FreezeExpiry,
    BurnTick,
    PoisonTick,
    ShockTick,
    ResultFreeze,
}

impl ScheduledStep {
    /// Scheduled step iteration order within a frame.
    pub const ALL: [Self; 8] = [
        Self::ItemMulticastBeat,
        Self::ItemStartOfCombat,
        Self::ProjectileArming,
        Self::FreezeExpiry,
        Self::BurnTick,
        Self::PoisonTick,
        Self::ShockTick,
        Self::ResultFreeze,
    ];

    /// Maps a scheduled step to its primary [`EventPhase`].
    pub const fn event_phase(self) -> EventPhase {
        match self {
            Self::ItemMulticastBeat => EventPhase::Trigger,
            Self::ItemStartOfCombat => EventPhase::StartOfCombat,
            Self::ProjectileArming => EventPhase::ProjectileStep,
            Self::FreezeExpiry => EventPhase::Cooldown,
            Self::BurnTick | Self::PoisonTick | Self::ShockTick => EventPhase::StatusTick,
            Self::ResultFreeze => EventPhase::CombatEnd,
        }
    }
}
