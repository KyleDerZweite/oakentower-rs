//! Final combat outcome construction for [`oakentower_records::FinalState`].

use crate::state::CombatState;
use oakentower_records::{CombatEvent, FinalState, Observed, OutcomeWinner};

/// Complete result returned by [`crate::resolver::CombatEngine::run`].
#[derive(Debug, Clone, PartialEq)]
pub struct CombatResult {
    pub events: Vec<CombatEvent>,
    pub outcome: FinalState,
}

impl CombatResult {
    /// Builds a [`FinalState`] snapshot from the terminal [`CombatState`].
    pub fn final_state_from(state: &CombatState) -> FinalState {
        let winner = state.winner.unwrap_or(OutcomeWinner::Draw);
        FinalState {
            winner: Observed::Observed(winner),
            final_tick: Observed::Observed(state.tick),
            tie_breaker_used: Observed::Observed(state.tie_breaker_used),
            player_hp: Observed::Observed(state.player.health.hp),
            player_shield: Observed::Observed(state.player.health.shield),
            opponent_hp: Observed::Observed(state.opponent.health.hp),
            opponent_shield: Observed::Observed(state.opponent.health.shield),
        }
    }
}
