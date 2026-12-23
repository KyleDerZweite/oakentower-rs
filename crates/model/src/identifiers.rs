use std::fmt;

/// Canonical item slug matching `oakentower-data` item directory IDs and `otfr::ItemSnapshot::slug`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemSlug(pub String);

impl ItemSlug {
    pub fn new(slug: impl Into<String>) -> Self {
        Self(slug.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ItemSlug {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for ItemSlug {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Display for ItemSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Item activation priority index used to order simultaneous item triggers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActivationPriority(pub u32);

impl ActivationPriority {
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Runtime instance identifier matching `otfr::ItemSnapshot::instance_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceId(pub u64);

impl InstanceId {
    pub const fn new(id: u64) -> Self {
        Self(id)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Monotonic runtime identifier for spawned projectiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectileId(pub u64);

impl ProjectileId {
    pub const fn new(id: u64) -> Self {
        Self(id)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Combat side (`1` for Player, `2` for Enemy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Team {
    Player = 1,
    Enemy = 2,
}

impl Team {
    pub const fn opponent(self) -> Self {
        match self {
            Self::Player => Self::Enemy,
            Self::Enemy => Self::Player,
        }
    }

    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    pub const fn from_u8(id: u8) -> Option<Self> {
        match id {
            1 => Some(Self::Player),
            2 => Some(Self::Enemy),
            _ => None,
        }
    }

    pub const fn is_player(self) -> bool {
        matches!(self, Self::Player)
    }

    pub const fn is_enemy(self) -> bool {
        matches!(self, Self::Enemy)
    }
}
