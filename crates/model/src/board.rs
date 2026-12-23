use crate::identifiers::Team;
use crate::slot::{SlotKind, slot_position};

/// A single slot on a tower board.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardSlot {
    pub index: u16,
    pub kind: SlotKind,
    pub position: (f64, f64),
}

impl BoardSlot {
    /// Construct a board slot using the static arena coordinates for `team` and `index`.
    pub fn new(team: Team, index: u16, kind: SlotKind) -> Option<Self> {
        let position = slot_position(team, index)?;
        Some(Self {
            index,
            kind,
            position,
        })
    }
}
