use std::fmt;

use crate::format::{BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, OtfrError};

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
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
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
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        match reader.read_u8()? {
            0 => Ok(Self::Unavailable),
            1 => Ok(Self::Observed(T::decode(reader)?)),
            tag => Err(OtfrError::InvalidEnumTag {
                kind: "Observed",
                tag,
            }),
        }
    }
}

/// How an `.otfr` combat fixture was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CaptureSource {
    Recorded = 0,
    ManualObservation = 1,
    Synthetic = 2,
}

impl CaptureSource {
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(tag: u8) -> Result<Self, OtfrError> {
        match tag {
            0 => Ok(Self::Recorded),
            1 => Ok(Self::ManualObservation),
            2 => Ok(Self::Synthetic),
            other => Err(OtfrError::InvalidEnumTag {
                kind: "CaptureSource",
                tag: other,
            }),
        }
    }
}

impl fmt::Display for CaptureSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Recorded => f.write_str("Recorded"),
            Self::ManualObservation => f.write_str("ManualObservation"),
            Self::Synthetic => f.write_str("Synthetic"),
        }
    }
}

impl BinaryEncode for CaptureSource {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for CaptureSource {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Provenance and build metadata for an `.otfr` combat fixture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildHeader {
    pub format_version: u16,
    pub game_version: String,
    /// 32-byte build fingerprint / digest.
    pub build_digest: [u8; 32],
    pub capture_source: CaptureSource,
    pub captured_at_unix_ms: u64,
    pub match_id: String,
    pub notes: String,
}

impl BinaryEncode for BuildHeader {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u16(self.format_version);
        writer.write_str(&self.game_version)?;
        writer.write_bytes(&self.build_digest);
        self.capture_source.encode(writer)?;
        writer.write_u64(self.captured_at_unix_ms);
        writer.write_str(&self.match_id)?;
        writer.write_str(&self.notes)?;
        Ok(())
    }
}

impl BinaryDecode for BuildHeader {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        let format_version = reader.read_u16()?;
        let game_version = reader.read_str()?;
        let build_digest = reader.read_array::<32>()?;
        let capture_source = CaptureSource::decode(reader)?;
        let captured_at_unix_ms = reader.read_u64()?;
        let match_id = reader.read_str()?;
        let notes = reader.read_str()?;
        Ok(Self {
            format_version,
            game_version,
            build_digest,
            capture_source,
            captured_at_unix_ms,
            match_id,
            notes,
        })
    }
}
