use crate::identifiers::InstanceId;

/// An item equipped in a tower slot at combat start.
#[derive(Debug, Clone, PartialEq)]
pub struct EquippedItem {
    pub instance_id: InstanceId,
    pub slug: String,
    pub slot_index: u16,
    pub star: u8,
    pub position: (f64, f64),
}
