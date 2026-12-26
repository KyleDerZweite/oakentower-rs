//! Which encounters a day offers and what their options do.

use oakentower_catalog::EncounterOption;
use oakentower_model::ProductRef;
use oakentower_rng::{Random, draws::shuffle};

use crate::Rules;
use crate::effects::{Context, Pending};
use crate::state::{Phase, RunError, RunState};
use oakentower_catalog::RunRule;

/// Encounter that brings the player back once after the last life.
const REVIVER: &str = "miriel";
/// Day the fountain gives Holy Water. No character appears.
const FOUNTAIN_DAY: u16 = 14;
const SHADY_DEALER_DAY: u16 = 18;

impl Rules {
    pub(crate) fn blessings(&self) -> Result<&[EncounterOption], RunError> {
        self.encounters
            .iter()
            .map(|(_, def)| def.blessings.as_slice())
            .find(|blessings| !blessings.is_empty())
            .ok_or_else(|| RunError::UnknownRecord("blessings".to_owned()))
    }
}

/// What a day offers before anything is drawn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EncounterDay {
    /// Encounters of the day in the order the draw starts with.
    pub pool: Vec<String>,
    /// How many of them the player sees.
    pub offered: usize,
    /// Product of the fountain, which the player cannot refuse.
    pub fountain: Option<ProductRef>,
}

impl EncounterDay {
    /// Picks the offered encounters with 16 words for each one in the pool. Nothing is drawn if
    /// the player sees all of them.
    pub fn draw(mut self, rng: &mut impl Random) -> Vec<String> {
        if self.offered < self.pool.len() {
            shuffle(rng, &mut self.pool);
            self.pool.reverse();
            self.pool.truncate(self.offered);
        }
        self.pool
    }
}

impl RunState {
    /// What the current day offers at its start: the revival if no lives are left, otherwise the
    /// encounters of the schedule. After a revival the whole schedule comes one day later.
    pub fn encounter_day(&self, rules: &Rules) -> EncounterDay {
        if self.lives == 0 && !self.revived {
            return EncounterDay {
                pool: vec![REVIVER.to_owned()],
                offered: 1,
                fountain: None,
            };
        }
        self.scheduled(self.day.saturating_sub(self.revived.into()), rules)
    }

    fn scheduled(&self, day: u16, rules: &Rules) -> EncounterDay {
        let mut pool = rules.encounters.on_day(day);
        if day == SHADY_DEALER_DAY && !self.shady_dealer {
            pool.clear();
        }
        let count = match self.has_rule(RunRule::ThirdEncounterOption) {
            true => 3,
            false => 2,
        };
        EncounterDay {
            offered: count.min(pool.len()),
            pool: pool.into_iter().map(|def| def.id.clone()).collect(),
            fountain: (day == FOUNTAIN_DAY).then(|| ProductRef::potion("holy_water")),
        }
    }
}

impl<R: Random> Context<'_, R> {
    /// Offers the encounters of the day, if it has any.
    ///
    /// After a revival the whole schedule comes one day later, so `day` is one less than the
    /// current day.
    pub fn offer_encounters(&mut self, day: u16) {
        let today = self.state.scheduled(day, self.rules);
        let fountain = today.fountain.clone();
        self.state.pending.extend(fountain.map(Pending::Fountain));
        if !today.pool.is_empty() {
            let offered = today.draw(self.rng);
            self.state.phase = Phase::Encounter { offered };
        }
    }

    /// Offers a revival instead of the encounters of the day.
    pub fn offer_revival(&mut self) {
        self.state.phase = Phase::Encounter {
            offered: vec![REVIVER.to_owned()],
        };
    }

    pub fn choose_option(
        &mut self,
        encounter: usize,
        option: usize,
        target: Option<u64>,
    ) -> Result<(), RunError> {
        let Phase::Encounter { offered } = &self.state.phase else {
            return Err(RunError::WrongPhase);
        };
        let id = offered
            .get(encounter)
            .ok_or(RunError::NoSuchOption)?
            .clone();
        let rules = self.rules;
        let def = rules
            .encounters
            .get(&id)
            .ok_or_else(|| RunError::UnknownRecord(id.clone()))?;
        let option = def.options.get(option).ok_or(RunError::NoSuchOption)?;
        self.check(&option.effects, target)?;
        self.state.phase = Phase::Shop;
        self.apply_all(&option.effects, target)?;
        if id == REVIVER {
            self.state.revived = true;
            // The encounters of the day still follow.
            self.offer_encounters(self.state.day);
        }
        Ok(())
    }

    pub fn choose_blessing(&mut self, choice: usize) -> Result<(), RunError> {
        let Phase::Blessing { offered } = &self.state.phase else {
            return Err(RunError::WrongPhase);
        };
        let index = *offered.get(choice).ok_or(RunError::NoSuchOption)?;
        let rules = self.rules;
        let blessing = rules.blessings()?.get(index);
        let blessing = blessing.ok_or(RunError::NoSuchOption)?;
        self.state.phase = Phase::Shop;
        self.apply_all(&blessing.effects, None)
    }
}
