use crate::error::{amount, in_range, invalid_state};
use crate::mirror::mirror_stats;
use crate::pools::unknown_product;
use crate::{ApiError, Product, ProductKind};
use oakentower_environment::{OwnedItem, OwnedProduct, Rules};
use oakentower_model::{ProductRef, SLOT_COUNT};
use serde::{Deserialize, Serialize};

mirror_stats! {
    /// Permanent stats of an item without the bonus of its slot. `cost` is its current price.
    Stats = oakentower_model::ItemStats {
        cooldown, damage, crit, shield, heal, bleed, burn, poison, shock, multicast, lifesteal, cost,
    }
    optional {
        /// Max charges, `null` for an item without charges.
        charges
    }
}

mirror_stats! {
    /// Permanent change to the stats of an item.
    StatChange = oakentower_catalog::StatChange {
        cooldown, damage, crit, shield, heal, bleed, burn, poison, shock, multicast, charges,
    }
}

/// An item on the tower or in the inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerItem {
    /// Unique among items and products.
    pub id: u64,
    pub item: String,
    #[serde(default)]
    pub star: u8,
    /// If left out, the plain stats of the star level.
    #[serde(default)]
    pub stats: Option<Stats>,
    /// Stacks of a Whetstone or Candle.
    #[serde(default)]
    pub stacks: f64,
    /// Progress of an Anvil or Cauldron.
    #[serde(default)]
    pub progress: f64,
    /// Types added to the item.
    #[serde(default)]
    pub types: Vec<String>,
    /// Clockwise quarter turns away from the default direction, 0 to 3.
    #[serde(default)]
    pub quarter_turns: u8,
    /// Slot 0 to 5 of the tower, `null` in the inventory.
    #[serde(default)]
    pub slot: Option<u8>,
    /// Locked items cannot be used yet.
    #[serde(default)]
    pub locked: bool,
    /// Gets its third star on day 11.
    #[serde(default)]
    pub wished: bool,
}

impl From<&OwnedItem> for PlayerItem {
    fn from(owned: &OwnedItem) -> Self {
        let state = &owned.state;
        Self {
            id: owned.id,
            item: state.slug.clone(),
            star: state.star,
            stats: Some(state.stats.into()),
            stacks: state.stacks,
            progress: state.progress,
            types: state.granted_tags.clone(),
            quarter_turns: state.quarter_turns,
            slot: state.slot.map(|slot| slot as u8),
            locked: owned.locked,
            wished: owned.wished,
        }
    }
}

impl PlayerItem {
    /// An unchanged item in the inventory.
    pub(crate) fn plain(id: u64, item: &str) -> Self {
        Self {
            id,
            item: item.to_owned(),
            star: 0,
            stats: None,
            stacks: 0.0,
            progress: 0.0,
            types: Vec::new(),
            quarter_turns: 0,
            slot: None,
            locked: false,
            wished: false,
        }
    }

    pub(super) fn restore(&self, rules: &Rules) -> Result<OwnedItem, ApiError> {
        in_range("star", self.star, 0, 3)?;
        in_range("quarter_turns", self.quarter_turns, 0, 3)?;
        in_range("slot", self.slot.unwrap_or(0), 0, SLOT_COUNT as u8 - 1)?;
        in_range("number of types", self.types.len(), 0, 100)?;
        amount("stacks", self.stacks)?;
        amount("progress", self.progress)?;
        let def = rules.items.get(&self.item);
        let mut owned = def
            .and_then(|def| OwnedItem::plain(self.id, def, self.star))
            .ok_or_else(|| unknown_product(&ProductRef::item(&self.item)))?;
        if let Some(stats) = self.stats {
            stats.check()?;
            owned.state.stats = stats.into();
        }
        owned.state.stacks = self.stacks;
        owned.state.progress = self.progress;
        owned.state.granted_tags.clone_from(&self.types);
        owned.state.quarter_turns = self.quarter_turns;
        owned.state.slot = self.slot.map(usize::from);
        owned.locked = self.locked;
        owned.wished = self.wished;
        Ok(owned)
    }
}

/// A potion, candy, chest or present the player owns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerProduct {
    /// Unique among items and products.
    pub id: u64,
    pub product: Product,
}

impl From<&OwnedProduct> for PlayerProduct {
    fn from(owned: &OwnedProduct) -> Self {
        Self {
            id: owned.id,
            product: (&owned.product).into(),
        }
    }
}

impl PlayerProduct {
    pub(super) fn restore(&self, rules: &Rules) -> Result<OwnedProduct, ApiError> {
        if matches!(self.product.kind, ProductKind::Item | ProductKind::Slot) {
            return Err(invalid_state("items and slots do not belong into products"));
        }
        Ok(OwnedProduct {
            id: self.id,
            product: gainable(&self.product, rules)?,
        })
    }
}

/// The product if a player can gain it. Chests have a catalog of their own, because no shop sells
/// them.
pub(super) fn gainable(product: &Product, rules: &Rules) -> Result<ProductRef, ApiError> {
    let found = match product.kind {
        ProductKind::Chest => rules.chests.get(&product.id).is_some(),
        _ => rules.products.get(&product.into()).is_some(),
    };
    let product = ProductRef::from(product);
    if found {
        Ok(product)
    } else {
        Err(unknown_product(&product))
    }
}
