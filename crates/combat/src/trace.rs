//! Event recording and `VitalSnapshot` capture for `.otfr` replay parity.

use oakentower_records::{CombatEvent, EventKind, EventPhase, Observed, Side, VitalSnapshot};

/// Monotonic per-tick event recorder producing [`CombatEvent`] streams.
#[derive(Debug, Clone, Default)]
pub struct EventRecorder {
    events: Vec<CombatEvent>,
    current_tick: u32,
    next_order: u32,
    disabled: bool,
}

impl EventRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a recorder that drops every event.
    pub fn disabled() -> Self {
        Self {
            disabled: true,
            ..Self::default()
        }
    }

    #[inline]
    pub fn is_enabled(&self) -> bool {
        !self.disabled
    }

    /// Advances the recorder to `tick`, resetting the per-tick `order` counter
    /// whenever `tick` advances.
    pub fn set_tick(&mut self, tick: u32) {
        if tick != self.current_tick {
            self.current_tick = tick;
            self.next_order = 0;
        }
    }

    pub fn current_tick(&self) -> u32 {
        self.current_tick
    }

    pub fn next_order(&self) -> u32 {
        self.next_order
    }

    /// Appends an event at `(self.current_tick, self.next_order)` and increments `order`. A
    /// disabled recorder never calls `kind`.
    pub fn push(
        &mut self,
        phase: EventPhase,
        side: Side,
        kind: impl FnOnce() -> EventKind,
        before: VitalSnapshot,
        after: VitalSnapshot,
        prng_cursor: u8,
    ) {
        if self.disabled {
            return;
        }
        let order = self.next_order;
        self.next_order = self.next_order.saturating_add(1);
        self.events.push(CombatEvent {
            tick: self.current_tick,
            order,
            phase,
            side,
            kind: kind(),
            before,
            after,
            prng_cursor: Observed::Observed(prng_cursor),
        });
    }

    pub fn events(&self) -> &[CombatEvent] {
        &self.events
    }

    pub fn into_events(self) -> Vec<CombatEvent> {
        self.events
    }
}
