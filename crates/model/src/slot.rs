use crate::identifiers::Team;
use crate::rotation::Rotation;

/// Tower slot rows.
pub const SLOT_ROWS: u16 = 3;
/// Tower slot columns.
pub const SLOT_COLUMNS: u16 = 2;
/// Slots of a tower, counted row by row: `0 1` at the top, `2 3` in the middle, `4 5` at the bottom.
/// Both sides and every format use this numbering.
pub const SLOT_COUNT: u16 = SLOT_ROWS * SLOT_COLUMNS;

/// Tower slot types in Oaken Tower `v0.6.5.6`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum SlotKind {
    #[default]
    Normal,
    Artillery,
    Bleed,
    Burn,
    Crit,
    Damage,
    Frog,
    Heal,
    Hex,
    Lifesteal,
    Magic,
    Melee,
    Midas,
    Multicast,
    Night,
    Pandora,
    Poison,
    Shield,
    Shock,
    Time,
    Vitality,
    Wild,
    Unknown(String),
}

impl SlotKind {
    /// Parse a canonical catalog slot slug (case-insensitive).
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        let bytes = trimmed.as_bytes();
        // The longest known slot name with a prefix or suffix is 14 ASCII bytes.
        if bytes.len() > 24 || !bytes.is_ascii() {
            return Self::Unknown(trimmed.to_owned());
        }
        let mut buf = [0u8; 24];
        for (dst, &src) in buf.iter_mut().zip(bytes) {
            *dst = src.to_ascii_lowercase();
        }
        let lower = std::str::from_utf8(&buf[..bytes.len()]).expect("ASCII is valid UTF-8");
        let key = lower
            .strip_prefix("slot_")
            .or_else(|| lower.strip_suffix("_slot"))
            .unwrap_or(lower);

        match key {
            "" | "normal" | "none" | "plain" | "default" => Self::Normal,
            "artillery" => Self::Artillery,
            "bleed" => Self::Bleed,
            "burn" => Self::Burn,
            "crit" => Self::Crit,
            "damage" => Self::Damage,
            "frog" => Self::Frog,
            "heal" => Self::Heal,
            "hex" => Self::Hex,
            "lifesteal" => Self::Lifesteal,
            "magic" => Self::Magic,
            "melee" => Self::Melee,
            "midas" => Self::Midas,
            "multicast" => Self::Multicast,
            "night" => Self::Night,
            "pandora" => Self::Pandora,
            "poison" => Self::Poison,
            "shield" => Self::Shield,
            "shock" => Self::Shock,
            "time" => Self::Time,
            "vitality" => Self::Vitality,
            "wild" => Self::Wild,
            _ => Self::Unknown(trimmed.to_owned()),
        }
    }

    /// Canonical catalog slug for this slot kind.
    pub fn as_slug(&self) -> &str {
        match self {
            Self::Normal => "normal",
            Self::Artillery => "artillery",
            Self::Bleed => "bleed",
            Self::Burn => "burn",
            Self::Crit => "crit",
            Self::Damage => "damage",
            Self::Frog => "frog",
            Self::Heal => "heal",
            Self::Hex => "hex",
            Self::Lifesteal => "lifesteal",
            Self::Magic => "magic",
            Self::Melee => "melee",
            Self::Midas => "midas",
            Self::Multicast => "multicast",
            Self::Night => "night",
            Self::Pandora => "pandora",
            Self::Poison => "poison",
            Self::Shield => "shield",
            Self::Shock => "shock",
            Self::Time => "time",
            Self::Vitality => "vitality",
            Self::Wild => "wild",
            Self::Unknown(other) => other.as_str(),
        }
    }

    /// Whether a run can give this slot. Frog and Lifesteal Slots are unused artwork.
    pub fn is_obtainable(&self) -> bool {
        !matches!(self, Self::Frog | Self::Lifesteal | Self::Unknown(_))
    }

    /// Numeric `stat_` granted by this slot on `day` of the run in `v0.6.5.6`.
    ///
    /// The day the tower got the slot does not matter: a new slot starts at the current value.
    ///
    /// Returns `None` for slots whose effect is non-numeric, percentage-based, or dynamic
    /// (e.g. `Artillery`, `Frog`, `Hex`, `Lifesteal`, `Magic`, `Melee`, `Night`, `Time`).
    pub fn stat_value(&self, day: u16) -> Option<f64> {
        match self {
            Self::Bleed => Some(2.0),
            Self::Shock => Some(2.0),
            Self::Crit => Some(25.0),
            Self::Multicast => Some(1.0),
            Self::Burn | Self::Poison => Some(1.0 + 2.0 * f64::from(day / 4)),
            Self::Damage => Some(8.0 + 3.0 * f64::from(day / 3)),
            Self::Heal | Self::Shield => Some(10.0 + 5.0 * f64::from(day / 3)),
            _ => None,
        }
    }
}

/// Static combat arena slot coordinates (`1366 x 768`) for `slot_index` in `0..6`.
///
/// - Player back (`0, 2, 4`): `x = 165.0`
/// - Player front (`1, 3, 5`): `x = 305.0`
/// - Enemy front (`0, 2, 4`): `x = 1060.0`
/// - Enemy back (`1, 3, 5`): `x = 1200.0`
/// - Rows: `y = 237.0` (`0, 1`), `377.0` (`2, 3`), `517.0` (`4, 5`)
pub const fn slot_position(team: Team, slot_index: u16) -> Option<(f64, f64)> {
    let y = match slot_index {
        0 | 1 => 237.0,
        2 | 3 => 377.0,
        4 | 5 => 517.0,
        _ => return None,
    };
    let x = match (team, slot_index % 2) {
        (Team::Player, 0) => 165.0,
        (Team::Player, _) => 305.0,
        (Team::Enemy, 0) => 1060.0,
        (Team::Enemy, _) => 1200.0,
    };
    Some((x, y))
}

/// Maps a 0-based slot index to its `(row, column)` cell.
pub const fn slot_grid_position(slot_index: u16) -> Option<(u16, u16)> {
    if slot_index < SLOT_COUNT {
        Some((slot_index / SLOT_COLUMNS, slot_index % SLOT_COLUMNS))
    } else {
        None
    }
}

/// Returns the slot next to `slot_index` in `direction`, or `None` at the tower edge.
pub fn adjacent_slot(slot_index: u16, direction: Rotation) -> Option<u16> {
    let (row, column) = slot_grid_position(slot_index)?;
    let (d_row, d_column) = direction.offset();
    let row = u16::try_from(i32::from(row) + d_row).ok()?;
    let column = u16::try_from(i32::from(column) + d_column).ok()?;
    (row < SLOT_ROWS && column < SLOT_COLUMNS).then_some(row * SLOT_COLUMNS + column)
}

/// Static combat arena tower center coordinates.
pub const fn tower_position(team: Team) -> (f64, f64) {
    match team {
        Team::Player => (232.0, 425.0),
        Team::Enemy => (1134.0, 426.0),
    }
}
