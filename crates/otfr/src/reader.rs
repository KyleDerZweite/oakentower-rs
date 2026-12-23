use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use crate::format::{
    BinaryDecode, BinaryReader, OTFR_CHECKSUM_LEN, OTFR_ENVELOPE_HEADER_LEN, OTFR_FORMAT_VERSION,
    OTFR_MAGIC, OtfrError, SectionTag, crc32,
};
use crate::metadata::BuildHeader;
use crate::record::{CombatEvent, CombatFixture, FinalState, InitialState};

/// Decodes and verifies a binary `.otfr` buffer into a [`CombatFixture`].
pub fn decode_fixture(bytes: &[u8]) -> Result<CombatFixture, OtfrError> {
    let min_len = OTFR_ENVELOPE_HEADER_LEN + OTFR_CHECKSUM_LEN;
    if bytes.len() < min_len {
        return Err(OtfrError::UnexpectedEof {
            expected: min_len,
            remaining: bytes.len(),
        });
    }

    let mut envelope = BinaryReader::new(bytes);
    let magic = envelope.read_array::<4>()?;
    if magic != OTFR_MAGIC {
        return Err(OtfrError::InvalidMagic(magic));
    }

    let version = envelope.read_u16()?;
    if version != OTFR_FORMAT_VERSION {
        return Err(OtfrError::UnsupportedVersion {
            found: version,
            supported: OTFR_FORMAT_VERSION,
        });
    }

    let flags = envelope.read_u16()?;
    if flags != 0 {
        return Err(OtfrError::UnsupportedFlags(flags));
    }

    let payload_len = envelope.read_u32()? as usize;
    let payload_bytes = envelope.read_bytes(payload_len)?;
    let checksum_offset = envelope.position();
    let expected_checksum = envelope.read_u32()?;
    envelope.ensure_eof()?;

    let actual_checksum = crc32(&bytes[..checksum_offset]);
    if actual_checksum != expected_checksum {
        return Err(OtfrError::ChecksumMismatch {
            expected: expected_checksum,
            actual: actual_checksum,
        });
    }

    let mut sections = BinaryReader::new(payload_bytes);

    let header = read_expected_section(&mut sections, SectionTag::Header, BuildHeader::decode)?;
    if header.format_version != version {
        return Err(OtfrError::HeaderVersionMismatch {
            envelope: version,
            header: header.format_version,
        });
    }

    let initial = read_expected_section(
        &mut sections,
        SectionTag::InitialState,
        InitialState::decode,
    )?;

    let events = read_expected_section(&mut sections, SectionTag::Events, |r| {
        r.read_vec::<CombatEvent>()
    })?;

    let outcome = read_expected_section(&mut sections, SectionTag::FinalState, FinalState::decode)?;

    let (eof_tag, eof_body) = sections.read_section()?;
    if eof_tag != SectionTag::EndOfFile {
        return Err(OtfrError::UnexpectedSection {
            expected: SectionTag::EndOfFile,
            found: eof_tag,
        });
    }
    if !eof_body.is_empty() {
        return Err(OtfrError::SectionLengthMismatch {
            tag: SectionTag::EndOfFile,
            expected: eof_body.len(),
            consumed: 0,
        });
    }
    sections.ensure_eof()?;

    Ok(CombatFixture {
        header,
        initial,
        events,
        outcome,
    })
}

fn read_expected_section<T>(
    sections: &mut BinaryReader<'_>,
    expected: SectionTag,
    decode_fn: impl FnOnce(&mut BinaryReader<'_>) -> Result<T, OtfrError>,
) -> Result<T, OtfrError> {
    let (tag, body) = sections.read_section()?;
    if tag != expected {
        return Err(OtfrError::UnexpectedSection {
            expected,
            found: tag,
        });
    }
    let mut inner = BinaryReader::new(body);
    let value = decode_fn(&mut inner)?;
    if !inner.is_eof() {
        return Err(OtfrError::SectionLengthMismatch {
            tag,
            expected: body.len(),
            consumed: inner.position(),
        });
    }
    Ok(value)
}

/// Reads and decodes a [`CombatFixture`] from any [`Read`] source.
pub fn read_fixture<R: Read>(mut reader: R) -> Result<CombatFixture, OtfrError> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    decode_fixture(&bytes)
}

/// Reads and decodes a [`CombatFixture`] from a file at `path`.
pub fn read_fixture_from_path(path: impl AsRef<Path>) -> Result<CombatFixture, OtfrError> {
    let file = File::open(path)?;
    read_fixture(BufReader::new(file))
}
