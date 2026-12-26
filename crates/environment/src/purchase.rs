//! Offers of the shop that the player buys or takes for free.

use oakentower_catalog::{RunRule, StatChange};
use oakentower_model::{ProductKind, ProductRef};
use oakentower_rng::Random;

use crate::Rules;
use crate::effects::{Context, Pending};
use crate::state::{Phase, RunError, RunState};

/// One offer of the shop.
#[derive(Debug, Clone, PartialEq)]
pub struct Purchase {
    pub product: ProductRef,
    pub star: u8,
    /// Copies the player gets for one price.
    pub copies: u8,
    /// Price of the offer in gold. An item keeps it as its own price, also after a sale.
    pub price: i64,
    /// Extra stats of the offer.
    pub bonus: StatChange,
}

impl RunState {
    /// Buys an offer. After an error, neither the state nor `rng` has changed.
    ///
    /// Fails while [`RunState::pending`] is not empty.
    pub fn buy(
        &mut self,
        offer: &Purchase,
        rules: &Rules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), RunError> {
        if !self.pending.is_empty() {
            return Err(RunError::PendingEffects);
        }
        self.in_shop(rules, rng, |context| {
            context.state.pay(offer.price)?;
            context.receive(offer)
        })
    }

    /// Takes an item offer for free and resolves the first [`Pending::TakeOffer`].
    ///
    /// All copies but the last are plain. The last one is the offer itself with its price and
    /// extra stats. After an error, neither the state nor `rng` has changed.
    pub fn take_offer(
        &mut self,
        offer: &Purchase,
        rules: &Rules,
        rng: &mut (impl Random + Clone),
    ) -> Result<(), RunError> {
        let mut pending = self.pending.iter().enumerate();
        let found = pending.find_map(|(index, pending)| match pending {
            Pending::TakeOffer { copies } => Some((index, *copies)),
            _ => None,
        });
        let (index, copies) = found.ok_or(RunError::NoSuchOption)?;
        if offer.product.kind != ProductKind::Item {
            return Err(RunError::InvalidTarget);
        }
        self.in_shop(rules, rng, |context| {
            context.state.pending.remove(index);
            for _ in 1..copies {
                context.gain_product(&offer.product)?;
            }
            context.receive(offer)
        })
    }

    /// Runs `change` on a copy and keeps the result only if it succeeds.
    fn in_shop<R: Random + Clone>(
        &mut self,
        rules: &Rules,
        rng: &mut R,
        change: impl FnOnce(&mut Context<'_, R>) -> Result<(), RunError>,
    ) -> Result<(), RunError> {
        if self.phase != Phase::Shop {
            return Err(RunError::WrongPhase);
        }
        let mut next = self.clone();
        let mut stream = rng.clone();
        change(&mut Context {
            state: &mut next,
            rules,
            rng: &mut stream,
            merge_chests: true,
        })?;
        *self = next;
        *rng = stream;
        Ok(())
    }
}

impl<R: Random> Context<'_, R> {
    /// Adds the offer to what the player owns. The first item of a run can come with one more copy.
    fn receive(&mut self, offer: &Purchase) -> Result<(), RunError> {
        if offer.product.kind != ProductKind::Item {
            return self.gain_product(&offer.product);
        }
        for _ in 0..offer.copies {
            self.receive_item(offer)?;
        }
        if self.state.rules.remove(&RunRule::CopyFirstPurchase) {
            self.receive_item(offer)?;
        }
        Ok(())
    }

    /// The price is set before the item merges, so a cheap copy makes the result cheaper.
    fn receive_item(&mut self, offer: &Purchase) -> Result<(), RunError> {
        let id = self.obtain_item(&offer.product.id, offer.star, &offer.bonus, &[], 0)?;
        self.state.owned_mut(id)?.state.stats.cost = offer.price as f64;
        self.merge(id)
    }
}
