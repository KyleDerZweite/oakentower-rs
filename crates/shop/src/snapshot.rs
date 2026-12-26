//! Access to the parts of a shop that a saved state needs.

use crate::{Offer, PotionShop, Shop, TypeReads};
use oakentower_model::ProductRef;
use std::collections::BTreeSet;

/// Everything a [`Shop`] remembers.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopSnapshot {
    /// Offers that are still for sale, oldest first.
    pub offers: Vec<Offer>,
    /// Products that return on the next day, in the order they were frozen.
    pub frozen: Vec<ProductRef>,
    /// Price of a reroll without credits.
    pub reroll_price: f64,
    pub rerolls: u32,
    pub paid_rerolls: u32,
}

impl Shop {
    pub fn snapshot(&self) -> ShopSnapshot {
        ShopSnapshot {
            offers: self.offers.clone(),
            frozen: self.frozen.clone(),
            reroll_price: self.reroll_price,
            rerolls: self.rerolls,
            paid_rerolls: self.paid_rerolls,
        }
    }

    /// Continues a shop. The values are not checked.
    pub fn restore(snapshot: ShopSnapshot) -> Self {
        Self {
            offers: snapshot.offers,
            frozen: snapshot.frozen,
            reroll_price: snapshot.reroll_price,
            rerolls: snapshot.rerolls,
            paid_rerolls: snapshot.paid_rerolls,
        }
    }
}

impl PotionShop {
    /// Continues a potion shop with the offers that are left. The values are not checked.
    pub fn restore(offers: Vec<Offer>, stealing: bool) -> Self {
        Self { offers, stealing }
    }

    /// Whether the player steals one potion instead of buying.
    pub fn stealing(&self) -> bool {
        self.stealing
    }
}

impl TypeReads {
    /// Items the client has looked up. `None` once every item is known.
    pub fn known(&self) -> Option<&BTreeSet<String>> {
        self.known.as_ref()
    }

    /// Continues with the items of [`TypeReads::known`].
    pub fn restore(known: Option<BTreeSet<String>>) -> Self {
        Self { known }
    }
}
