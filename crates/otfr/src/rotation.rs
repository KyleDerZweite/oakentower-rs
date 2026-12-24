use oakentower_model::Rotation;

use crate::metadata::Observed;
use crate::record::{ItemSnapshot, NumericTag};

/// `extra_tags` key holding an item's [`Rotation`] as clockwise quarter turns from `Up`.
///
/// Storing it as a tag keeps format version 1 readable in both directions.
pub const ROTATION_TAG: &str = "rotation";

impl ItemSnapshot {
    /// Recorded facing. `Unavailable` when it was not recorded or is not a valid rotation, in
    /// which case the item faces its default direction.
    pub fn rotation(&self) -> Observed<Rotation> {
        let recorded = self
            .extra_tags
            .iter()
            .find(|tag| tag.key == ROTATION_TAG)
            .and_then(|tag| {
                Rotation::ALL
                    .into_iter()
                    .find(|r| f64::from(r.as_u8()) == tag.value)
            });
        Observed::from_option(recorded)
    }

    /// Sets or replaces the recorded facing.
    pub fn set_rotation(&mut self, rotation: Rotation) {
        self.extra_tags.retain(|tag| tag.key != ROTATION_TAG);
        self.extra_tags.push(NumericTag {
            key: ROTATION_TAG.to_owned(),
            value: f64::from(rotation.as_u8()),
        });
    }
}
