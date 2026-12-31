use serde::Serialize;
use std::fmt;

use crate::check::Issue;
use crate::wire::{BinaryDecode, BinaryEncode, BinaryReader, BinaryWriter, WireError};

/// How a record was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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

    pub fn from_u8(tag: u8) -> Result<Self, WireError> {
        match tag {
            0 => Ok(Self::Recorded),
            1 => Ok(Self::ManualObservation),
            2 => Ok(Self::Synthetic),
            other => Err(WireError::InvalidEnumTag {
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
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u8(self.to_u8());
        Ok(())
    }
}

impl BinaryDecode for CaptureSource {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        Self::from_u8(reader.read_u8()?)
    }
}

/// Provenance and build metadata shared across binary record formats.
///
/// The wire format version lives exclusively in the binary envelope header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildHeader {
    pub game_version: String,
    /// 32-byte build fingerprint / digest.
    pub build_digest: [u8; 32],
    pub capture_source: CaptureSource,
    pub captured_at_unix_ms: u64,
    pub match_id: String,
    pub notes: String,
}

impl BinaryEncode for BuildHeader {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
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
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        let game_version = reader.read_str()?;
        let build_digest = reader.read_array::<32>()?;
        let capture_source = CaptureSource::decode(reader)?;
        let captured_at_unix_ms = reader.read_u64()?;
        let match_id = reader.read_str()?;
        let notes = reader.read_str()?;
        Ok(Self {
            game_version,
            build_digest,
            capture_source,
            captured_at_unix_ms,
            match_id,
            notes,
        })
    }
}

/// Validates provenance header fields common to all record types.
pub fn validate_header(header: &BuildHeader, issues: &mut Vec<Issue>) {
    if header.game_version.trim().is_empty() {
        issues.push(Issue::new(
            "header.game_version",
            "game_version must not be empty",
        ));
    }
}
