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
