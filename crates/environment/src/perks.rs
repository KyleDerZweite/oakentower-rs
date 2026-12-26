//! The perk of a run.

use oakentower_rng::{Random, draws};

use crate::effects::Context;
use crate::state::RunError;

/// Perk that stands for a random one.
const RANDOM_PERK: &str = "perk0";

/// Draws the perk of a run from up to four chosen ones, each with the same chance.
///
/// `perk0` stands for a random unlocked perk. With nothing else chosen, a single draw picks one of
/// the unlocked perks. Next to other choices, `perk0` first has to win the draw. The second draw
/// that follows is an assumption. Each draw uses 2 words.
pub fn draw_perk(chosen: &[String], unlocked: &[String], rng: &mut impl Random) -> Option<String> {
    let mut pick = |list: &[String]| {
        let last = list.len().checked_sub(1)?;
        Some(list[draws::int_up_to(rng, last as i64) as usize].clone())
    };
    if chosen.iter().any(|id| id != RANDOM_PERK) {
        let perk = pick(chosen)?;
        if perk != RANDOM_PERK {
            return Some(perk);
        }
    } else if chosen.is_empty() {
        return None;
    }
    pick(unlocked)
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
