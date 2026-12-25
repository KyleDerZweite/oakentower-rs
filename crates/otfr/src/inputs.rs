use crate::metadata::Observed;
use crate::record::{BoardSnapshot, ItemSnapshot, NumericTag};

/// `extra_tags` key holding the price an item is bought for.
pub const BUY_PRICE_TAG: &str = "buy_price";
/// `extra_tags` key holding the level of the tower that owns the item.
pub const LEVEL_TAG: &str = "level";
/// `extra_tags` key holding the damage of each Shock trigger the item's tower causes.
pub const SHOCK_DAMAGE_TAG: &str = "shock_damage";

impl ItemSnapshot {
    /// Value of the tag `key`, or `Unavailable` when it was not recorded.
    pub fn tag(&self, key: &str) -> Observed<f64> {
        let tag = self.extra_tags.iter().find(|tag| tag.key == key);
        Observed::from_option(tag.map(|tag| tag.value))
    }

    /// Sets or replaces the tag `key`.
    pub fn set_tag(&mut self, key: &str, value: f64) {
        self.extra_tags.retain(|tag| tag.key != key);
        self.extra_tags.push(NumericTag {
            key: key.to_owned(),
            value,
        });
    }
}

/// Tower stats are stored as a tag on every item of the board. This keeps format version 1
/// readable in both directions. A board without items has no use for them.
impl BoardSnapshot {
    /// Level of the tower.
    pub fn level(&self) -> Observed<f64> {
        self.shared_tag(LEVEL_TAG)
    }

    pub fn set_level(&mut self, level: f64) {
        self.set_shared_tag(LEVEL_TAG, level);
    }

    /// Total damage of each Shock trigger this tower causes.
    pub fn shock_damage(&self) -> Observed<f64> {
        self.shared_tag(SHOCK_DAMAGE_TAG)
    }

    pub fn set_shock_damage(&mut self, damage: f64) {
        self.set_shared_tag(SHOCK_DAMAGE_TAG, damage);
    }

    fn shared_tag(&self, key: &str) -> Observed<f64> {
        let tags = self.items.iter().map(|item| item.tag(key));
        Observed::from_option(tags.filter_map(Observed::into_option).next())
    }

    fn set_shared_tag(&mut self, key: &str, value: f64) {
        for item in &mut self.items {
            item.set_tag(key, value);
        }
    }
}
