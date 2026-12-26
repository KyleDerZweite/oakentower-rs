//! Which encounters a day offers and what their options do.

use oakentower_catalog::EncounterOption;
use oakentower_model::ProductRef;
use oakentower_rng::Random;

use crate::Rules;
use crate::draws::shuffle;
use crate::effects::{Context, Pending};
use crate::state::{Phase, RunError};
use oakentower_catalog::RunRule;

/// Encounter that brings the player back once after the last life.
const REVIVER: &str = "miriel";
/// Day the fountain offers Holy Water. No character appears.
const FOUNTAIN_DAY: u16 = 14;
/// Days with a single encounter, which is not drawn.
const FIXED_DAYS: [u16; 4] = [3, 8, 11, 18];

impl Rules {
    pub(crate) fn blessings(&self) -> Result<&[EncounterOption], RunError> {
        self.encounters
            .iter()
            .map(|(_, def)| def.blessings.as_slice())
            .find(|blessings| !blessings.is_empty())
            .ok_or_else(|| RunError::UnknownRecord("blessings".to_owned()))
    }
}

impl<R: Random> Context<'_, R> {
    /// Offers the encounters of the day, if it has any.
    ///
    /// After a revival the whole schedule comes one day later, so `day` is one less than the
    /// current day.
    pub fn offer_encounters(&mut self, day: u16) {
        if day == FOUNTAIN_DAY {
            let water = ProductRef::potion("holy_water");
            self.state.pending.push(Pending::Fountain(water));
        }
        if day == 18 && !self.state.shady_dealer {
            return;
        }
        let pool = self.rules.encounters.on_day(day);
        let mut offered: Vec<String> = pool.into_iter().map(|def| def.id.clone()).collect();
        if offered.is_empty() {
            return;
        }
        if !FIXED_DAYS.contains(&day) {
            let count = if self.state.has_rule(RunRule::ThirdEncounterOption) {
                3
            } else {
                2
            };
            shuffle(self.rng, &mut offered);
            offered.reverse();
            offered.truncate(count);
        }
        self.state.phase = Phase::Encounter { offered };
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
