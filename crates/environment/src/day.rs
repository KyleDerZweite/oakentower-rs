//! The end of a fight and the start of a day.

use oakentower_catalog::{RunRule, StatChange};
use oakentower_model::{ProductRef, SlotKind};
use oakentower_rng::{Random, draws};

use crate::economy;
use crate::effects::Context;
use crate::potions::{PotionPool, draw_potion};
use crate::state::{Phase, RunError, RunOutcome};

/// Day the marked items get their third star.
const WISH_DAY: u16 = 11;
/// First day on which two items with 2 stars can merge.
const TWO_STAR_MERGE_DAY: u16 = 7;

impl<R: Random> Context<'_, R> {
    /// Counts the result, then ends the run or starts the next day.
    pub fn finish_fight(&mut self, won: bool) -> Result<(), RunError> {
        let state = &mut *self.state;
        if won {
            state.trophies += 1;
        } else {
            state.lives = state.lives.saturating_sub(economy::lives_lost(state.day));
        }
        let outcome = if state.trophies >= economy::WIN_TROPHIES && !state.endless {
            Some(RunOutcome::Won)
        } else if state.lives == 0 && state.revived {
            Some(RunOutcome::Lost)
        } else if state.endless && state.day >= economy::ENDLESS_LAST_DAY {
            Some(RunOutcome::DayLimit)
        } else {
            None
        };
        if let Some(outcome) = outcome {
            state.phase = Phase::Over(outcome);
            return Ok(());
        }
        self.start_day(won)
    }

    /// Starts the next day. The encounters are drawn before the day changes the items.
    fn start_day(&mut self, won: bool) -> Result<(), RunError> {
        self.merge_chests = false;
        // Slots gained this morning do nothing yet.
        let slots = self.state.slots.clone();
        self.state.phase = Phase::Shop;
        self.copy_in_pandora_slots()?;
        self.hex_slots(&slots);

        self.state.day += 1;
        let day = self.state.day;
        if self.state.lives == 0 {
            self.offer_revival();
        } else {
            self.offer_encounters(day - u16::from(self.state.revived));
        }

        if day == TWO_STAR_MERGE_DAY && self.state.has_rule(RunRule::MergeTwoStarsOnce) {
            self.merge_two_stars()?;
        }
        self.perk_day()?;

        self.state.gold += self.state.income;
        self.gain_xp(economy::DAILY_XP)?;
        self.state.luck += economy::scheduled_luck_gain(day, self.state.luck);
        if day == WISH_DAY {
            self.grant_wishes()?;
        }
        self.items_start_day()?;
        if self.state.has_rule(RunRule::DailyValuePotion) {
            self.state.add_product(ProductRef::potion("value_potion"));
        }
        self.state.free_rerolls += self.state.daily_free_rerolls;
        self.state.max_hp += self.state.daily_max_hp;
        self.slots_start_day(&slots)?;

        self.gain_xp(if won {
            economy::WIN_XP
        } else {
            economy::LOSS_XP
        })?;
        self.gain_xp(self.state.daily_xp)
    }

    /// A Pandora's Slot adds plain copies of its item, except of a Pandora's Box.
    fn copy_in_pandora_slots(&mut self) -> Result<(), RunError> {
        for slot in 0..self.state.slots.len() {
            let Some(item) = self.state.on_slot(slot) else {
                continue;
            };
            if self.state.slots[slot] != SlotKind::Pandora || item.state.slug == "pandoras_box" {
                continue;
            }
            let (slug, star) = (item.state.slug.clone(), item.state.star);
            for _ in 0..self.state.pandora_copies[slot] {
                let copy = self.state.add_item(&slug, star, self.rules)?;
                self.merge(copy)?;
            }
        }
        Ok(())
    }

    /// A Hex Slot gives its item one stack of a random debuff with 2 words.
    fn hex_slots(&mut self, slots: &[SlotKind]) {
        for (slot, kind) in slots.iter().enumerate() {
            if *kind == SlotKind::Hex
                && let Some(item) = self.state.on_slot_mut(slot)
            {
                let stat = match draws::inclusive(self.rng, 1, 4) {
                    1 => &mut item.state.stats.poison,
                    2 => &mut item.state.stats.burn,
                    3 => &mut item.state.stats.bleed,
                    _ => &mut item.state.stats.shock,
                };
                *stat += 1.0;
            }
        }
    }

    fn merge_two_stars(&mut self) -> Result<(), RunError> {
        let ids: Vec<u64> = self
            .state
            .items
            .iter()
            .filter(|item| item.state.star == 2)
            .map(|item| item.id)
            .collect();
        for id in ids {
            // The first merge can take the second copy away.
            if self.state.item(id).is_some() {
                self.merge(id)?;
            }
        }
        Ok(())
    }

    fn grant_wishes(&mut self) -> Result<(), RunError> {
        let ids: Vec<u64> = self
            .state
            .items
            .iter()
            .filter(|item| item.wished)
            .map(|item| item.id)
            .collect();
        for id in ids {
            let item = self.state.owned_mut(id)?;
            item.wished = false;
            // A merge can have given the star already.
            if item.state.star == 2 {
                self.add_star(id)?;
            }
        }
        Ok(())
    }

    /// Items that change at the start of a day, on the tower and in the inventory.
    fn items_start_day(&mut self) -> Result<(), RunError> {
        let mut gold = 0;
        let mut vials = 0;
        let mut potions = 0;
        for item in &mut self.state.items {
            let item = &mut item.state;
            let star = usize::from(item.star);
            match item.slug.as_str() {
                "goblet" => {
                    item.stats.cost += [30.0, 60.0, 120.0, 240.0][star];
                    gold += [0, 0, 15, 30][star];
                }
                "turnbound_ring" => {
                    item.stats.damage += [0.0, 5.0, 10.0, 20.0][star];
                    item.stats.multicast += [0.0, 0.0, 0.0, 2.0][star];
                }
                "elven_shield" => item.stats.poison += [0.0, 0.0, 8.0, 20.0][star],
                "potion_belt" => match star {
                    0 | 1 => vials += star + 1,
                    2 => potions += 3,
                    _ => potions += 10,
                },
                _ => {}
            }
        }
        self.state.gold += gold;
        for _ in 0..vials {
            let vial = PotionPool::Vial.draw(&self.state.packs, self.rng);
            self.gain_product(&vial)?;
        }
        for _ in 0..potions {
            let potion = draw_potion(&self.state.packs, self.rng);
            self.gain_product(&potion)?;
        }
        Ok(())
    }

    /// Slots that change their item each day.
    fn slots_start_day(&mut self, slots: &[SlotKind]) -> Result<(), RunError> {
        for (slot, kind) in slots.iter().enumerate() {
            let Some(item) = self.state.on_slot_mut(slot) else {
                continue;
            };
            match kind {
                SlotKind::Midas => item.state.stats.cost += 50.0,
                SlotKind::Time => {
                    let share = (item.state.stats.cooldown * 0.05 * 10.0).round_ties_even() / 10.0;
                    let faster = StatChange {
                        cooldown: -share.max(0.1),
                        ..StatChange::default()
                    };
                    crate::items::change(item, &faster);
                }
                SlotKind::Wild => {
                    let id = item.id;
                    let rarity = draws::inclusive(self.rng, 1, 4) as usize - 1;
                    self.transform(id, rarity)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
