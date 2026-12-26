//! The perk of a run.

use oakentower_rng::{Random, draws};

use crate::effects::Context;
use crate::state::RunError;

/// Perk without effects. It stands for a random one if nothing else is chosen.
const RANDOM_PERK: &str = "perk0";

/// Draws the perk of a run from the four places of the choice, each with the same chance.
///
/// Pass an empty place as `perk0`. If every place is `perk0`, the draw picks one of the unlocked
/// perks instead. Next to other choices, `perk0` stays in the draw and gives a run without a
/// perk. There is a single draw of 2 words. Which choice a drawn number stands for is not
/// confirmed.
pub fn draw_perk(chosen: &[String], unlocked: &[String], rng: &mut impl Random) -> Option<String> {
    let list = if chosen.iter().all(|id| id == RANDOM_PERK) {
        unlocked
    } else {
        chosen
    };
    let last = list.len().checked_sub(1)?;
    Some(list[draws::int_up_to(rng, last as i64) as usize].clone())
}

impl<R: Random> Context<'_, R> {
    pub fn perk_start(&mut self) -> Result<(), RunError> {
        let rules = self.rules;
        let Some(id) = &self.state.perk else {
            return Ok(());
        };
        let perk = rules
            .perks
            .get(id)
            .ok_or_else(|| RunError::UnknownRecord(id.clone()))?;
        self.apply_all(&perk.start, None)
    }

    pub fn perk_day(&mut self) -> Result<(), RunError> {
        let rules = self.rules;
        let perk = self.state.perk.as_ref().and_then(|id| rules.perks.get(id));
        let days = perk.map_or(&[][..], |perk| &perk.on_days);
        let day = self.state.day;
        for entry in days.iter().filter(|entry| entry.includes(day)) {
            self.apply_all(&entry.effects, None)?;
        }
        Ok(())
    }

    /// Effects of the perk for the level that was just reached.
    pub fn perk_level(&mut self) -> Result<(), RunError> {
        let rules = self.rules;
        let perk = self.state.perk.as_ref().and_then(|id| rules.perks.get(id));
        match perk.and_then(|perk| perk.on_level.as_ref()) {
            Some(entry) if entry.level == self.state.level => self.apply_all(&entry.effects, None),
            _ => Ok(()),
        }
    }
}
