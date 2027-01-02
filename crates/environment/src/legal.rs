//! Checks whether an action is possible before anything changes.
//!
//! [`RunState::apply`] starts with the same checks, so each condition is written once.

use oakentower_catalog::{ChestContents, RunRule};
use oakentower_model::{ProductKind, SlotKind};
use oakentower_rng::Well512;

use crate::effects::Pending;
use crate::potions::{self, Use, needs_stars};
use crate::state::{Action, RunError, RunState, SLOTS, Target};
use crate::{Rules, economy};

/// What the checks tell about an action they did not reject.
pub(crate) enum Checked {
    /// The action succeeds.
    Possible,
    /// A later step can still fail.
    NeedsTrial,
}

impl RunState {
    /// Whether [`RunState::apply`] accepts the action. This never depends on the random stream.
    ///
    /// Most actions only need a look at the state. All others are tried on a copy.
    pub fn allows(&self, action: Action, rules: &Rules) -> bool {
        match self.check(action, rules) {
            Err(_) => false,
            Ok(Checked::Possible) => true,
            Ok(Checked::NeedsTrial) => {
                let mut trial = self.clone();
                trial
                    .apply_unchecked(action, rules, &mut Well512::seeded(0))
                    .is_ok()
            }
        }
    }

    /// All conditions that can be checked without a change.
    pub(crate) fn check(&self, action: Action, rules: &Rules) -> Result<Checked, RunError> {
        self.check_phase(&action)?;
        match action {
            Action::Place { item, slot } => {
                if usize::from(slot) >= SLOTS {
                    return Err(RunError::NoSuchSlot);
                }
                if self.owned(item)?.locked {
                    return Err(RunError::Locked);
                }
            }
            Action::Store { item } => {
                self.owned(item)?;
            }
            Action::Turn { item, .. } => {
                self.owned(item)?;
                if !self.has_rule(RunRule::TurnItems) {
                    return Err(RunError::Locked);
                }
            }
            Action::SellItem { item } => {
                let chest = rules.chests.get(&self.owned(item)?.state.slug);
                // A Treasure Chest gives items.
                if chest.is_some_and(|chest| matches!(chest.contents, ChestContents::Sale(_))) {
                    return Ok(Checked::NeedsTrial);
                }
            }
            Action::SellProduct { product } => {
                self.product_sale(product, rules)?;
            }
            Action::Use { product, target } => {
                let (_, effect) = self.usable(product, target)?;
                match effect {
                    Use::Item(_) | Use::Faster(_) | Use::AddType(_) | Use::DoublePrice => {}
                    Use::Ink => {}
                    _ => return Ok(Checked::NeedsTrial),
                }
            }
            Action::BuyXp | Action::BuyLevel => {
                let training = match action {
                    Action::BuyXp => economy::Training::XpPack,
                    _ => economy::Training::Level,
                };
                let mut gold = self.gold;
                economy::purchase_training(&mut gold, self.level, self.xp, training)
                    .map_err(|_| RunError::NotEnoughGold)?;
                // A new level can have further effects.
                return Ok(Checked::NeedsTrial);
            }
            Action::FinishFruitGame { .. } => {
                self.fruit_game()?;
            }
            Action::LeaveWheel => {
                self.wheel()?;
            }
            Action::LeaveShop => {
                if !self.pending.is_empty() {
                    return Err(RunError::PendingEffects);
                }
            }
            Action::Open { .. }
            | Action::TakeReward { .. }
            | Action::ChooseOption { .. }
            | Action::ChooseBlessing { .. }
            | Action::SpinWheel { .. }
            | Action::FinishFight { .. } => return Ok(Checked::NeedsTrial),
        }
        Ok(Checked::Possible)
    }

    /// Index and price of a chest or present that can be sold.
    pub(crate) fn product_sale(&self, id: u64, rules: &Rules) -> Result<(usize, i64), RunError> {
        let index = self.product_index(id)?;
        let product = &self.products[index].product;
        let price = match product.kind {
            ProductKind::Chest => rules.chests.get(&product.id).and_then(|c| c.sell_price),
            ProductKind::Present => rules.presents.get(&product.id).map(|p| p.sell_price),
            _ => None,
        };
        Ok((index, price.ok_or(RunError::NotSellable)? as i64))
    }

    /// Index and effect of a potion or candy that does something for the target.
    pub(crate) fn usable(&self, id: u64, target: Target) -> Result<(usize, Use), RunError> {
        let index = self.product_index(id)?;
        let product = &self.products[index].product;
        let effect = potions::effect_of(product, self.candies_used).ok_or(RunError::NotUsable)?;
        let item = match target {
            Target::Item(item) => Some(&self.owned(item)?.state),
            Target::None | Target::Slot(_) => None,
        };
        if item.is_some_and(|item| item.star < needs_stars(&product.id, &item.slug)) {
            return Err(RunError::InvalidTarget);
        }

        let fits = match (&effect, target) {
            (Use::Run(_) | Use::Level | Use::TakeOffer(_), _) => true,
            (Use::Ink, Target::Slot(slot)) => {
                let slot = usize::from(slot);
                let kind = self.slots.get(slot).ok_or(RunError::NoSuchSlot)?;
                *kind != SlotKind::Normal && self.on_slot(slot).is_none()
            }
            _ => {
                let item = item.ok_or(RunError::TargetNeeded)?;
                match &effect {
                    Use::Item(stats) => stats.charges <= 0.0 || item.stats.charges.is_some(),
                    Use::Faster(_) => item.stats.cooldown > 1.0,
                    Use::Star(star) => item.star == *star,
                    _ => true,
                }
            }
        };
        if !fits {
            return Err(RunError::InvalidTarget);
        }
        Ok((index, effect))
    }

    /// Index of the waiting fruit game.
    pub(crate) fn fruit_game(&self) -> Result<usize, RunError> {
        let index = self.pending.iter().position(|p| *p == Pending::FruitGame);
        index.ok_or(RunError::NoSuchOption)
    }

    /// Index of the waiting prize wheel.
    pub(crate) fn wheel(&self) -> Result<usize, RunError> {
        let mut pending = self.pending.iter();
        let index = pending.position(|p| matches!(p, Pending::PrizeWheel { .. }));
        index.ok_or(RunError::NoSuchOption)
    }

    pub(crate) fn product_index(&self, id: u64) -> Result<usize, RunError> {
        let index = self.products.iter().position(|owned| owned.id == id);
        index.ok_or(RunError::UnknownItem(id))
    }
}
