use serde::Serialize;

use crate::wire::{BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, WireError};

/// Explicit representation of a capture field that may or may not have been observed.
///
/// Unobserved capture fields must always be stored as [`Observed::Unavailable`] rather than
/// fabricated or defaulted to guessed values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Observed<T> {
    Observed(T),
    #[default]
    Unavailable,
}

/// Missing observations serialize as JSON `null`; observed values serialize directly.
impl<T: Serialize> Serialize for Observed<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Observed::Unavailable => serializer.serialize_none(),
            Observed::Observed(value) => value.serialize(serializer),
        }
    }
}

impl<T> Observed<T> {
    pub const fn is_observed(&self) -> bool {
        matches!(self, Self::Observed(_))
    }

    pub const fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable)
    }

    pub const fn as_ref(&self) -> Observed<&T> {
        match self {
            Self::Observed(value) => Observed::Observed(value),
            Self::Unavailable => Observed::Unavailable,
        }
    }

    pub const fn as_mut(&mut self) -> Observed<&mut T> {
        match self {
            Self::Observed(value) => Observed::Observed(value),
            Self::Unavailable => Observed::Unavailable,
        }
    }

    pub fn into_option(self) -> Option<T> {
        match self {
            Self::Observed(value) => Some(value),
            Self::Unavailable => None,
        }
    }

    pub fn from_option(opt: Option<T>) -> Self {
        match opt {
            Some(value) => Self::Observed(value),
            None => Self::Unavailable,
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Observed<U> {
        match self {
            Self::Observed(value) => Observed::Observed(f(value)),
            Self::Unavailable => Observed::Unavailable,
        }
    }

    pub fn unwrap_or(self, default: T) -> T {
        match self {
            Self::Observed(value) => value,
            Self::Unavailable => default,
        }
    }
}

impl<T> From<Option<T>> for Observed<T> {
    fn from(value: Option<T>) -> Self {
        Self::from_option(value)
    }
}

impl<T> From<Observed<T>> for Option<T> {
    fn from(value: Observed<T>) -> Self {
        value.into_option()
    }
}

impl<T: BinaryEncode> BinaryEncode for Observed<T> {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        match self {
            Self::Unavailable => {
                writer.write_u8(0);
                Ok(())
            }
            Self::Observed(value) => {
                writer.write_u8(1);
                value.encode(writer)
            }
        }
    }
}

impl<T: BinaryDecode> BinaryDecode for Observed<T> {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        match reader.read_u8()? {
            0 => Ok(Self::Unavailable),
            1 => Ok(Self::Observed(T::decode(reader)?)),
            tag => Err(WireError::InvalidEnumTag {
                kind: "Observed",
                tag,
            }),
        }
    }
}
