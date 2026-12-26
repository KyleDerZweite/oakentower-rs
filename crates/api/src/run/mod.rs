//! Plays a whole run: encounters, shop, rewards and the result of each fight.

mod action;
mod shop_link;
mod state;

pub use action::{
    FightGains, FightOutcome, FightStats, ItemGain, RunAction, UseTarget, WheelPrize,
};
pub use shop_link::{FromShopRequest, ReturnShopRequest, ShopOfRun, ToShopRequest};
pub use state::{PotionStock, RunState};

use crate::player::{Phase, Player};
use crate::rules::{RuleInfo, assumed, confirmed};
use crate::tower::Tower;
use crate::{ApiError, RandomInput, RandomState, Request, Saved};
use oakentower_catalog::Catalog;
use oakentower_environment::RunSetup;
use oakentower_rng::Well512;
use oakentower_run::{GameRules, Run as Simulator};
use oakentower_shop::TypeReads;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Evidence for these rules: `docs/internals/10_run.md` and `11_run_loop.md`.
const RULES: &[RuleInfo] = &[
    confirmed("gold, level and XP at the start"),
    confirmed("income, and XP after a win or a loss"),
    confirmed("price of XP and levels"),
    confirmed("max HP per level"),
    confirmed("the player pays the price of the offer"),
    confirmed("sell value of items and of a Treasure Chest"),
    assumed("lives lost per day, trophies and the end of a run"),
    assumed("Luck on fixed days"),
    assumed("order of the steps of a new day"),
    assumed("which copies a merge uses up"),
    assumed("effects of perks, potions, candy and slots"),
    assumed("free copies from Reflection, Value Potion and Royal Drops"),
    assumed("which gains of a fight stay"),
];

/// Starts a run on day 1 with a closed shop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRequest {
    /// Slugs of the active packs without `neutral`, in the order of the run.
    pub packs: Vec<String>,
    #[serde(default)]
    pub duos: bool,
    /// ID of the perk, e.g. `perk4`.
    #[serde(default)]
    pub perk: Option<String>,
    /// The run goes on after 10 trophies.
    #[serde(default)]
    pub endless: bool,
    /// The Shady Dealer comes on day 18, as in a ranked run that goes on.
    #[serde(default)]
    pub shady_dealer: bool,
    /// The game was just started. This only matters to repeat a recorded run.
    #[serde(default)]
    pub new_session: bool,
    /// The player turned flashing effects off. This only matters to repeat a recorded run.
    #[serde(default)]
    pub flashes_off: bool,
    pub random: RandomInput,
}

impl Request for StartRequest {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionsRequest {
    pub saved: Saved<RunState>,
}

impl Request for ActionsRequest {
    fn check_saved(raw: &Value) -> Result<(), ApiError> {
        Saved::<RunState>::check_header(raw)
    }
}

/// The same input as for the legal actions.
pub type TowerRequest = ActionsRequest;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    pub saved: Saved<RunState>,
    pub action: RunAction,
}

impl Request for ApplyRequest {
    fn check_saved(raw: &Value) -> Result<(), ApiError> {
        Saved::<RunState>::check_header(raw)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LegalActions {
    /// Every action that changes something. Empty during a fight, which `settle_fight` ends, and
    /// after the run.
    ///
    /// The player decides by hand how a side event ends. The list has every prize of the wheel
    /// and a fruit game with nothing hit. Replace them with the real outcome.
    pub actions: Vec<RunAction>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunStep {
    pub saved: Saved<RunState>,
}

/// What a [`FightSetup`](crate::fight::FightSetup) needs from the run. Item IDs are those of the
/// run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunTower {
    pub day: u16,
    pub packs: Vec<String>,
    pub tower: Tower,
    /// State the fight starts with.
    pub random: RandomState,
}

/// The run simulator.
#[derive(Debug, Clone)]
pub struct Run {
    rules: GameRules,
}

impl Run {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            rules: GameRules::from_catalog(catalog)?,
        })
    }

    pub fn rules() -> &'static [RuleInfo] {
        RULES
    }

    pub fn start(&self, request: &StartRequest) -> Result<RunStep, ApiError> {
        let mut random = request.random.stream()?;
        // Checks packs and perk with the same errors as a saved state.
        let player = Player {
            packs: request.packs.clone(),
            duos: request.duos,
            perk: request.perk.clone(),
            ..Player::default()
        };
        player.state(&Phase::Shop {}, &self.rules.environment)?;
        let setup = RunSetup {
            packs: request.packs.clone(),
            duos: request.duos,
            perk: request.perk.clone(),
            endless: request.endless,
            shady_dealer: request.shady_dealer,
        };
        let reads = match request.new_session {
            true => TypeReads::new_session(),
            false => TypeReads::complete(),
        };
        let mut run = Simulator::new(setup, reads, &self.rules, &mut random)?;
        run.flashes_off = request.flashes_off;
        Ok(self.step(&random, &run))
    }

    pub fn legal_actions(&self, request: &ActionsRequest) -> Result<LegalActions, ApiError> {
        request.saved.stream()?;
        let run = request.saved.state.restore(&self.rules)?;
        let actions = run.legal_actions(&self.rules);
        Ok(LegalActions {
            actions: actions.iter().filter_map(RunAction::of).collect(),
        })
    }

    /// The player's tower as it enters a fight now.
    pub fn tower(&self, request: &TowerRequest) -> Result<RunTower, ApiError> {
        let random = request.saved.stream()?;
        let run = request.saved.state.restore(&self.rules)?;
        Ok(RunTower {
            day: run.state.day,
            packs: run.state.packs.clone(),
            tower: Tower::from_board(&run.board())?,
            random: RandomState::of(&random),
        })
    }

    /// Carries out one action. The request keeps the state before it.
    pub fn apply(&self, request: &ApplyRequest) -> Result<RunStep, ApiError> {
        let mut random = request.saved.stream()?;
        let mut run = request.saved.state.restore(&self.rules)?;
        if let RunAction::SettleFight { result } = &request.action
            && let Some(after) = &result.random
        {
            random = after.restore()?;
        }
        run.apply(&request.action.step()?, &self.rules, &mut random)?;
        Ok(self.step(&random, &run))
    }

    fn step(&self, random: &Well512, run: &Simulator) -> RunStep {
        RunStep {
            saved: Saved::new(random, RunState::of(run, &self.rules)),
        }
    }
}
