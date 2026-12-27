//! Final combat outcome construction for [`oakentower_records::FinalState`].

use crate::state::CombatState;
use oakentower_records::{
    CombatEvent, FinalState, ItemResult, Observed, OutcomeWinner, TickSample,
};
use oakentower_rng::Well512;

/// Complete result returned by [`crate::resolver::CombatEngine::run`].
#[derive(Debug, Clone, PartialEq)]
pub struct CombatResult {
    pub events: Vec<CombatEvent>,
    /// State at the end of every tick. Empty when events are not recorded.
    pub ticks: Vec<TickSample>,
    /// Final state with the totals of every item on both towers.
    pub outcome: FinalState,
    /// Random state after the last tick. A run goes on with it.
    pub random: Well512,
    /// None only if no draw could affect combat. The outgoing RNG still depends on the seed.
    pub first_decision: Option<crate::state::random::Decision>,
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
            items: [&state.player, &state.opponent]
                .into_iter()
                .flat_map(|tower| tower.items.iter().map(|item| (tower.side, item)))
                .map(|(side, item)| ItemResult {
                    side,
                    instance_id: item.instance_id,
                    triggers: Observed::Observed(item.totals.triggers),
                    damage: Observed::Observed(item.totals.damage),
                    shield: Observed::Observed(item.totals.shield),
                    heal: Observed::Observed(item.totals.heal),
                })
                .collect(),
        }
    }
}
