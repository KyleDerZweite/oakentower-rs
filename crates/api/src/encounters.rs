//! What the encounters of a day offer and what an option changes, without a run.

use crate::player::{Pending, Phase, Player, PlayerItem, PlayerProduct, unknown_encounter};
use crate::rules::{RuleInfo, assumed, confirmed};
use crate::{ApiError, Product, RandomInput, RandomState, Request};
use oakentower_catalog::{Catalog, EncounterDef, EncounterOption, RunEffect, RunRule};
use oakentower_environment as sim;
use oakentower_environment::{Action, Rules, RunState};
use oakentower_rng::Well512;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Evidence for these rules: `docs/internals/10_run.md`.
const RULES: &[RuleInfo] = &[
    confirmed("max HP of Priest, Cleric and Bishop"),
    confirmed("Miriel appears when the lives run out and can give 45 gold"),
    assumed("schedule of the encounters"),
    assumed("every encounter of a drawn day is equally likely"),
    assumed("order of the random draws"),
    assumed("all other effects of options and blessings"),
    assumed("after a revival the schedule runs one day late"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionsRequest {
    /// `day`, `lives`, `revived`, `shady_dealer` and the rule `third_encounter_option` decide which
    /// encounters come. Gold and items decide which options can be chosen.
    pub player: Player,
}

impl Request for OptionsRequest {}

/// Everything a day can offer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DayOptions {
    /// How many of the encounters the player sees.
    pub offered: usize,
    pub encounters: Vec<Encounter>,
    /// The player gets this product on top and cannot refuse it.
    pub fountain: Option<Product>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Encounter {
    pub id: String,
    pub display_name: String,
    /// Chance from 0 to 1 that the day offers it.
    pub chance: f64,
    pub options: Vec<OptionInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptionInfo {
    pub option: usize,
    /// Prefix of its texts in the locale files.
    pub locale_key: String,
    /// Gold the player pays.
    pub cost: u32,
    /// Whether this player can choose it.
    pub possible: bool,
    /// IDs of the items it can be used on. `null` if it needs no item.
    pub targets: Option<Vec<u64>>,
    pub unsupported: Vec<Unsupported>,
}

/// A part of an option that no module simulates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unsupported {
    /// It changes the rating of the player, which is not part of the values.
    Rating,
    /// The player decides by hand what the fruit game or the wheel gives. The event stays in
    /// `pending`.
    SideEvent,
}

/// Draws the encounters of the day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawRequest {
    pub player: Player,
    pub random: RandomInput,
}

impl Request for DrawRequest {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Drawn {
    pub encounters: Vec<String>,
    pub fountain: Option<Product>,
    /// State after the draw.
    pub random: RandomState,
}

/// Chooses an option. The encounter does not have to belong to the day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChooseRequest {
    pub player: Player,
    pub encounter: String,
    /// 0 or 1.
    pub option: usize,
    /// ID of an owned item, for an option that needs one.
    #[serde(default)]
    pub target: Option<u64>,
    pub random: RandomInput,
}

impl Request for ChooseRequest {}

/// Chooses a blessing that an option offered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlessingRequest {
    pub player: Player,
    /// Index in the `blessings` of the catalog record.
    pub blessing: usize,
    pub random: RandomInput,
}

impl Request for BlessingRequest {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chosen {
    pub changes: Changes,
    /// All values after the choice.
    pub player: Player,
    /// `shop` if the choice is complete, otherwise the next choice.
    pub phase: Phase,
    pub unsupported: Vec<Unsupported>,
    /// State after the draws of the option.
    pub random: RandomState,
}

/// Difference between the values before and after.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Changes {
    /// Changed fields of [`Player`] by name, except for the lists below.
    pub values: BTreeMap<String, ValueChange>,
    pub items_gained: Vec<PlayerItem>,
    /// Items that stay, with their new values.
    pub items_changed: Vec<PlayerItem>,
    /// IDs of items that merged into another one.
    pub items_lost: Vec<u64>,
    pub products_gained: Vec<PlayerProduct>,
    /// New entries of `pending`. The caller resolves them, or [`run`](crate::run) does.
    pub pending: Vec<Pending>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValueChange {
    pub before: Value,
    pub after: Value,
}

/// The encounters of the game.
#[derive(Debug, Clone)]
pub struct Encounters {
    rules: Rules,
}

impl Encounters {
    pub fn new(catalog: &Catalog) -> Result<Self, ApiError> {
        Ok(Self {
            rules: Rules::from_catalog(catalog)?,
        })
    }

    pub fn rules() -> &'static [RuleInfo] {
        RULES
    }

    /// Lists every encounter the day can offer, without a draw.
    pub fn options(&self, request: &OptionsRequest) -> Result<DayOptions, ApiError> {
        let state = request.player.state(&Phase::Shop {}, &self.rules)?;
        let day = state.encounter_day(&self.rules);
        let chance = day.offered as f64 / day.pool.len().max(1) as f64;
        let encounters = day.pool.iter().map(|id| {
            let def = self.encounter(id)?;
            let options = def.options.iter().enumerate();
            Ok(Encounter {
                id: id.clone(),
                display_name: def.display_name.clone(),
                chance,
                options: options
                    .map(|(option, def)| self.option_info(&state, id, option, def))
                    .collect(),
            })
        });
        Ok(DayOptions {
            offered: day.offered,
            encounters: encounters.collect::<Result<_, ApiError>>()?,
            fountain: day.fountain.as_ref().map(Product::from),
        })
    }

    pub fn draw(&self, request: &DrawRequest) -> Result<Drawn, ApiError> {
        let mut random = request.random.stream()?;
        let state = request.player.state(&Phase::Shop {}, &self.rules)?;
        let day = state.encounter_day(&self.rules);
        let fountain = day.fountain.as_ref().map(Product::from);
        Ok(Drawn {
            encounters: day.draw(&mut random),
            fountain,
            random: RandomState::of(&random),
        })
    }

    pub fn choose(&self, request: &ChooseRequest) -> Result<Chosen, ApiError> {
        let def = self.encounter(&request.encounter)?;
        let phase = Phase::Encounter {
            offered: vec![request.encounter.clone()],
        };
        let action = Action::ChooseOption {
            encounter: 0,
            option: request.option,
            target: request.target,
        };
        let option = def.options.get(request.option);
        self.apply(&request.player, &phase, action, option, &request.random)
    }

    pub fn choose_blessing(&self, request: &BlessingRequest) -> Result<Chosen, ApiError> {
        let phase = Phase::Blessing {
            offered: vec![request.blessing],
        };
        let mut defs = self.rules.encounters.iter().map(|(_, def)| def);
        let blessing = defs.find_map(|def| def.blessings.get(request.blessing));
        let action = Action::ChooseBlessing { choice: 0 };
        self.apply(&request.player, &phase, action, blessing, &request.random)
    }

    fn apply(
        &self,
        player: &Player,
        phase: &Phase,
        action: Action,
        option: Option<&EncounterOption>,
        random: &RandomInput,
    ) -> Result<Chosen, ApiError> {
        let mut random = random.stream()?;
        let mut state = player.state(phase, &self.rules)?;
        // With all fields that were left out.
        let before = Player::of(&state, &self.rules);
        let waiting = state.pending.len();
        state.apply(action, &self.rules, &mut random)?;
        let after = Player::of(&state, &self.rules);
        Ok(Chosen {
            changes: Changes::between(&before, &after, waiting),
            player: after,
            phase: (&state.phase).into(),
            unsupported: option.map(unsupported).unwrap_or_default(),
            random: RandomState::of(&random),
        })
    }

    fn encounter(&self, id: &str) -> Result<&EncounterDef, ApiError> {
        let def = self.rules.encounters.get(id);
        def.ok_or_else(|| unknown_encounter(id))
    }

    fn option_info(
        &self,
        state: &RunState,
        id: &str,
        option: usize,
        def: &EncounterOption,
    ) -> OptionInfo {
        let mut state = state.clone();
        state.phase = sim::Phase::Encounter {
            offered: vec![id.to_owned()],
        };
        // A trial on a copy. Whether an option is possible never depends on the random stream.
        let possible = |target| {
            let action = Action::ChooseOption {
                encounter: 0,
                option,
                target,
            };
            let mut random = Well512::seeded(0);
            state
                .clone()
                .apply(action, &self.rules, &mut random)
                .is_ok()
        };
        let targets = def.needs_target().then(|| {
            let ids = state.items.iter().map(|item| item.id);
            ids.filter(|id| possible(Some(*id))).collect::<Vec<_>>()
        });
        let costs = def.effects.iter().map(|effect| match effect {
            RunEffect::UpgradeTarget { cost, .. } | RunEffect::ChooseBlessing { cost } => *cost,
            _ => 0,
        });
        OptionInfo {
            option,
            locale_key: def.locale_key.clone(),
            cost: costs.sum(),
            possible: match &targets {
                Some(targets) => !targets.is_empty(),
                None => possible(None),
            },
            targets,
            unsupported: unsupported(def),
        }
    }
}

fn unsupported(option: &EncounterOption) -> Vec<Unsupported> {
    let effects = option.effects.iter();
    let unsupported = effects.filter_map(|effect| match effect {
        RunEffect::SideEvent { .. } => Some(Unsupported::SideEvent),
        RunEffect::Rule {
            rule: RunRule::RatingTrade,
        } => Some(Unsupported::Rating),
        _ => None,
    });
    unsupported.collect()
}

impl Changes {
    /// `waiting` is the number of pending entries before, which stay in front.
    fn between(before: &Player, after: &Player, waiting: usize) -> Self {
        const LISTS: [&str; 4] = ["items", "products", "pending", "next_id"];
        let fields = |player| serde_json::to_value(player).expect("a player is valid JSON");
        let (old, new) = (fields(before), fields(after));
        let mut values = BTreeMap::new();
        for (name, value) in new.as_object().into_iter().flatten() {
            if old[name] != *value && !LISTS.contains(&name.as_str()) {
                let change = ValueChange {
                    before: old[name].clone(),
                    after: value.clone(),
                };
                values.insert(name.clone(), change);
            }
        }
        let mut changes = Self {
            values,
            pending: after.pending[waiting..].to_vec(),
            ..Self::default()
        };
        for item in &after.items {
            match before.items.iter().find(|old| old.id == item.id) {
                None => changes.items_gained.push(item.clone()),
                Some(old) if old != item => changes.items_changed.push(item.clone()),
                Some(_) => {}
            }
        }
        let gone = |item: &&PlayerItem| after.items.iter().all(|new| new.id != item.id);
        changes.items_lost = before
            .items
            .iter()
            .filter(gone)
            .map(|item| item.id)
            .collect();
        let new = |owned: &&PlayerProduct| before.products.iter().all(|old| old.id != owned.id);
        changes.products_gained = after.products.iter().filter(new).cloned().collect();
        changes
    }
}
