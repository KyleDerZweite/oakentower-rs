use std::fmt;

/// Why a text could not be read as a build. `field` paths look like `3.cooldown` for the item in
/// the third slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The text does not have the form of a build code.
    NotACode,
    /// The code is incomplete or was changed.
    Damaged,
    /// The code is much longer than any real one.
    TooLarge,
    /// An item that the name table does not know, by its name in the code.
    UnknownItem { slot: u16, name: String },
    /// The build makes no sense without this field.
    MissingField { field: String },
    /// A known field with a value that no build can have.
    UnsupportedValue { field: String },
}

impl DecodeError {
    /// Identifier that stays the same between releases.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotACode => "not_a_code",
            Self::Damaged => "damaged",
            Self::TooLarge => "too_large",
            Self::UnknownItem { .. } => "unknown_item",
            Self::MissingField { .. } => "missing_field",
            Self::UnsupportedValue { .. } => "unsupported_value",
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotACode => f.write_str("this is not a build code"),
            Self::Damaged => f.write_str("the build code is damaged or incomplete"),
            Self::TooLarge => f.write_str("the build code is too large"),
            Self::UnknownItem { slot, name } => write!(f, "unknown item '{name}' in slot {slot}"),
            Self::MissingField { field } => write!(f, "the build code has no '{field}'"),
            Self::UnsupportedValue { field } => write!(f, "unsupported value of '{field}'"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Something in a code that [`decode`](crate::decode()) could not carry over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// The checksum is missing or does not match. The code was edited or comes from another game
    /// version.
    WrongChecksum,
    /// A field that real codes have. The value stays `None`.
    MissingField { field: String },
    /// A field that no known code has. It was ignored.
    UnknownField { field: String },
    /// A slot bonus, choice or Type that the name table does not know. It was ignored.
    UnknownName { field: String, name: String },
    /// The meaning of this name is likely but not confirmed. It was carried over.
    UnconfirmedName { field: String, name: String },
    /// The bonus of the Damage or Shield slot depends on how long the tower has had it, which
    /// codes do not contain.
    UnknownSlotAge { slot: u16 },
    /// The player took a blessing of King Midas and the code does not say which. The Goblet in
    /// this slot may be a Midas' Goblet.
    UnclearGoblet { slot: u16 },
    /// This item counts something between fights that codes do not contain. It starts at zero.
    MissingCounter { slot: u16 },
}

impl Warning {
    /// Identifier that stays the same between releases.
    pub fn code(&self) -> &'static str {
        match self {
            Self::WrongChecksum => "wrong_checksum",
            Self::MissingField { .. } => "missing_field",
            Self::UnknownField { .. } => "unknown_field",
            Self::UnknownName { .. } => "unknown_name",
            Self::UnconfirmedName { .. } => "unconfirmed_name",
            Self::UnknownSlotAge { .. } => "unknown_slot_age",
            Self::UnclearGoblet { .. } => "unclear_goblet",
            Self::MissingCounter { .. } => "missing_counter",
        }
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongChecksum => f.write_str("the checksum is missing or wrong"),
            Self::MissingField { field } => write!(f, "the code has no '{field}'"),
            Self::UnknownField { field } => write!(f, "unknown field '{field}'"),
            Self::UnknownName { field, name } => write!(f, "unknown name '{name}' in '{field}'"),
            Self::UnconfirmedName { field, name } => {
                write!(f, "the meaning of '{name}' in '{field}' is not confirmed")
            }
            Self::UnknownSlotAge { slot } => {
                write!(
                    f,
                    "the bonus of slot {slot} depends on its age, which is unknown"
                )
            }
            Self::UnclearGoblet { slot } => {
                write!(f, "the Goblet in slot {slot} may be a Midas' Goblet")
            }
            Self::MissingCounter { slot } => {
                write!(
                    f,
                    "the counter of the item in slot {slot} is not in the code"
                )
            }
        }
    }
}

/// Why a build has no code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// Codes have no name for this item, slot bonus, choice or Type.
    NoName { slug: String },
    /// A Midas' Goblet needs the blessing that creates it among the choices. Without it, the
    /// code would hold a plain Goblet.
    MissingBlessing,
    /// A value that no build can have. Paths look like those of [`DecodeError`].
    InvalidValue { field: String },
    /// Two items share this slot, counted from 0.
    SharedSlot { slot: u16 },
    /// Codes store choices by day, and the board has no day for this one or another choice on
    /// the same day.
    UnclearDay { slug: String },
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoName { slug } => write!(f, "'{slug}' has no name in build codes"),
            Self::MissingBlessing => f.write_str("Midas' Goblet without its blessing"),
            Self::InvalidValue { field } => write!(f, "invalid value of '{field}'"),
            Self::SharedSlot { slot } => write!(f, "two items in slot {slot}"),
            Self::UnclearDay { slug } => write!(f, "no day of its own for the choice '{slug}'"),
        }
    }
}

impl std::error::Error for ExportError {}
