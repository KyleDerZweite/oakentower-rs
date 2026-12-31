//! Format-agnostic binary wire envelope and typed record codecs.
//!
//! Each record format implements [`Record`] with its own 4-byte magic, format version,
//! section layout, and structural validator, reusing the envelope framing, CRC32 check,
//! bounded readers/writers, and file I/O helpers here.

use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::string::FromUtf8Error;

use crate::check::Issue;

/// Fixed byte length of the envelope header:
/// magic (4) + major/minor/patch (2 each) + flags (2) + payload_len (4).
pub const ENVELOPE_HEADER_LEN: usize = 16;

/// Fixed byte length of the trailing CRC32 checksum.
pub const CHECKSUM_LEN: usize = 4;

/// The single-u16 envelope version used before structured `major.minor.patch` versions.
/// Every pre-release file carries the value `1`.
pub const LEGACY_ENVELOPE_VERSION: u16 = 1;

/// Semantic version of the binary record layout carried in the envelope header.
///
/// While pre-1.0, compatible additions stay on one minor version and breaking
/// changes bump the minor component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatVersion {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl FormatVersion {
    /// Creates a version from its three components.
    pub const fn new(major: u16, minor: u16, patch: u16) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Whether a reader of `supported` can decode a file of this version.
    ///
    /// The pre-1.0 policy requires the same major and minor. A file with a newer
    /// patch than the reader is rejected; older patches are readable because
    /// patch changes are append-only.
    pub fn is_readable_by(&self, supported: FormatVersion) -> bool {
        self.major == supported.major
            && self.minor == supported.minor
            && self.patch <= supported.patch
    }
}

impl fmt::Display for FormatVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Maximum byte length allowed for a single UTF-8 string in a binary record.
pub const MAX_STRING_LEN: usize = 1024 * 1024;

/// Maximum number of elements allowed in a single decoded collection.
pub const MAX_COLLECTION_LEN: usize = 1_000_000;

/// Maximum byte length allowed for a single section payload.
pub const MAX_SECTION_LEN: usize = 64 * 1024 * 1024;

/// Reserved section tag terminating a record payload.
pub const EOF_SECTION_TAG: u8 = 0xFF;

/// Errors returned while encoding or decoding binary records.
#[derive(Debug)]
pub enum WireError {
    Io(io::Error),
    InvalidMagic {
        expected: [u8; 4],
        found: [u8; 4],
    },
    UnsupportedVersion {
        found: FormatVersion,
        supported: FormatVersion,
    },
    /// The file uses the pre-release header with one monotonic u16 version (always 1).
    LegacyEnvelopeVersion {
        version: u16,
    },
    UnsupportedFlags(u16),
    UnexpectedEof {
        expected: usize,
        remaining: usize,
    },
    TrailingBytes {
        remaining: usize,
    },
    ChecksumMismatch {
        expected: u32,
        actual: u32,
    },
    InvalidUtf8(FromUtf8Error),
    InvalidEnumTag {
        kind: &'static str,
        tag: u8,
    },
    InvalidSectionTag(u8),
    UnexpectedSection {
        expected: u8,
        found: u8,
    },
    SectionLengthMismatch {
        tag: u8,
        expected: usize,
        consumed: usize,
    },
    LengthLimitExceeded {
        kind: &'static str,
        len: usize,
        max: usize,
    },
    LengthOverflow(&'static str),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::InvalidMagic { expected, found } => {
                write!(f, "invalid magic: expected {expected:?}, found {found:?}")
            }
            Self::UnsupportedVersion { found, supported } => {
                write!(
                    f,
                    "unsupported format version {found} (supported: {supported})"
                )
            }
            Self::LegacyEnvelopeVersion { version } => write!(
                f,
                "legacy envelope version {version}: this build writes structured major.minor.patch versions and cannot decode the old single-u16 header"
            ),
            Self::UnsupportedFlags(flags) => {
                write!(f, "unsupported envelope flags: 0x{flags:04x}")
            }
            Self::UnexpectedEof {
                expected,
                remaining,
            } => {
                write!(
                    f,
                    "unexpected EOF: needed {expected} bytes, only {remaining} remaining"
                )
            }
            Self::TrailingBytes { remaining } => {
                write!(f, "unexpected {remaining} trailing bytes after payload")
            }
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    "checksum mismatch: expected 0x{expected:08x}, computed 0x{actual:08x}"
                )
            }
            Self::InvalidUtf8(err) => write!(f, "invalid UTF-8 string in binary stream: {err}"),
            Self::InvalidEnumTag { kind, tag } => {
                write!(f, "invalid enum tag {tag} for {kind}")
            }
            Self::InvalidSectionTag(tag) => write!(f, "invalid section tag 0x{tag:02x}"),
            Self::UnexpectedSection { expected, found } => {
                write!(
                    f,
                    "unexpected section: expected 0x{expected:02x}, found 0x{found:02x}"
                )
            }
            Self::SectionLengthMismatch {
                tag,
                expected,
                consumed,
            } => {
                write!(
                    f,
                    "section 0x{tag:02x} length mismatch: declared {expected} bytes, consumed {consumed}"
                )
            }
            Self::LengthLimitExceeded { kind, len, max } => {
                write!(f, "{kind} length {len} exceeds maximum allowed {max}")
            }
            Self::LengthOverflow(kind) => write!(f, "{kind} length overflows u32"),
        }
    }
}

impl Error for WireError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidUtf8(err) => Some(err),
            _ => None,
        }
    }
}

impl WireError {
    /// Short user-facing advice for recovering from this error, when the likely cause is
    /// version skew between recorder and reader or a damaged file. Returns `None` for
    /// ordinary errors that need no extra hint.
    pub fn recovery_hint(&self) -> Option<&'static str> {
        match self {
            Self::UnsupportedVersion { .. } | Self::UnsupportedFlags(_) => Some(
                "This build and the recorder use different format versions. Update oaken-rs and the recorder to matching releases.",
            ),
            Self::LegacyEnvelopeVersion { .. } => Some(
                "This is the pre-0.2 single-u16 (version 1) envelope. Read it with an older oaken-rs build, or re-record it with the current format.",
            ),
            Self::InvalidSectionTag(_)
            | Self::UnexpectedSection { .. }
            | Self::SectionLengthMismatch { .. }
            | Self::UnexpectedEof { .. }
            | Self::TrailingBytes { .. }
            | Self::InvalidEnumTag { .. } => Some(
                "The record layout does not match this build. Use a matching oaken-rs and recorder release, or record the file again with the current format.",
            ),
            Self::ChecksumMismatch { .. } => Some(
                "The checksum does not match, so the file is truncated or corrupted. Re-copy it without text conversion or record it again.",
            ),
            Self::InvalidMagic { .. } => Some(
                "The file is not an OTFR or OTRR record, or it was passed to the wrong command.",
            ),
            _ => None,
        }
    }
}

impl From<io::Error> for WireError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<FromUtf8Error> for WireError {
    fn from(err: FromUtf8Error) -> Self {
        Self::InvalidUtf8(err)
    }
}

/// Computes the standard IEEE 802.3 CRC32 checksum (polynomial `0xEDB88320`).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Trait for types that can be encoded into the little-endian binary wire format.
pub trait BinaryEncode {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError>;
}

/// Trait for types that can be decoded from the little-endian binary wire format.
pub trait BinaryDecode: Sized {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError>;
}

/// Little-endian binary buffer writer with bounded lengths.
#[derive(Debug, Default, Clone)]
pub struct BinaryWriter {
    buf: Vec<u8>,
}

impl BinaryWriter {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
        }
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    pub fn into_inner(self) -> Vec<u8> {
        self.buf
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn write_u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub fn write_bool(&mut self, value: bool) {
        self.write_u8(u8::from(value));
    }

    pub fn write_u16(&mut self, value: u16) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_i32(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_i64(&mut self, value: i64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_f64(&mut self, value: f64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub fn write_len(
        &mut self,
        len: usize,
        kind: &'static str,
        max: usize,
    ) -> Result<(), WireError> {
        if len > max {
            return Err(WireError::LengthLimitExceeded { kind, len, max });
        }
        let len_u32 = u32::try_from(len).map_err(|_| WireError::LengthOverflow(kind))?;
        self.write_u32(len_u32);
        Ok(())
    }

    pub fn write_str(&mut self, value: &str) -> Result<(), WireError> {
        let bytes = value.as_bytes();
        self.write_len(bytes.len(), "string", MAX_STRING_LEN)?;
        self.write_bytes(bytes);
        Ok(())
    }

    pub fn write_vec<T: BinaryEncode>(&mut self, items: &[T]) -> Result<(), WireError> {
        self.write_len(items.len(), "collection", MAX_COLLECTION_LEN)?;
        for item in items {
            item.encode(self)?;
        }
        Ok(())
    }
}

/// Little-endian binary slice reader with strict bounds checks.
#[derive(Debug, Clone)]
pub struct BinaryReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BinaryReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn is_eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    pub fn ensure_eof(&self) -> Result<(), WireError> {
        let remaining = self.remaining();
        if remaining == 0 {
            Ok(())
        } else {
            Err(WireError::TrailingBytes { remaining })
        }
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], WireError> {
        let remaining = self.remaining();
        if len > remaining {
            return Err(WireError::UnexpectedEof {
                expected: len,
                remaining,
            });
        }
        let start = self.pos;
        self.pos += len;
        Ok(&self.data[start..self.pos])
    }

    pub fn read_array<const N: usize>(&mut self) -> Result<[u8; N], WireError> {
        let slice = self.read_bytes(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(slice);
        Ok(out)
    }

    pub fn read_u8(&mut self) -> Result<u8, WireError> {
        Ok(self.read_array::<1>()?[0])
    }

    pub fn read_bool(&mut self) -> Result<bool, WireError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            tag => Err(WireError::InvalidEnumTag { kind: "bool", tag }),
        }
    }

    pub fn read_u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(self.read_array::<2>()?))
    }

    pub fn read_u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_i32(&mut self) -> Result<i32, WireError> {
        Ok(i32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_u64(&mut self) -> Result<u64, WireError> {
        Ok(u64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_i64(&mut self) -> Result<i64, WireError> {
        Ok(i64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_f64(&mut self) -> Result<f64, WireError> {
        Ok(f64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_len(&mut self, kind: &'static str, max: usize) -> Result<usize, WireError> {
        let len = self.read_u32()? as usize;
        if len > max {
            return Err(WireError::LengthLimitExceeded { kind, len, max });
        }
        Ok(len)
    }

    pub fn read_str(&mut self) -> Result<String, WireError> {
        let len = self.read_len("string", MAX_STRING_LEN)?;
        let bytes = self.read_bytes(len)?;
        Ok(String::from_utf8(bytes.to_vec())?)
    }

    pub fn read_vec<T: BinaryDecode>(&mut self) -> Result<Vec<T>, WireError> {
        let count = self.read_len("collection", MAX_COLLECTION_LEN)?;
        // Never preallocate more memory than the remaining input takes up.
        let max_prealloc = self.remaining() / size_of::<T>().max(1);
        let mut items = Vec::with_capacity(count.min(max_prealloc));
        for _ in 0..count {
            items.push(T::decode(self)?);
        }
        Ok(items)
    }
}

/// Writes tagged length-prefixed sections inside a record payload.
#[derive(Debug, Default)]
pub struct SectionWriter {
    writer: BinaryWriter,
}

impl SectionWriter {
    pub fn new() -> Self {
        Self {
            writer: BinaryWriter::new(),
        }
    }

    /// Appends a raw section body under `tag`.
    pub fn write_section(&mut self, tag: u8, body: &[u8]) -> Result<(), WireError> {
        self.writer.write_u8(tag);
        self.writer
            .write_len(body.len(), "section", MAX_SECTION_LEN)?;
        self.writer.write_bytes(body);
        Ok(())
    }

    /// Encodes `value` into a temporary buffer and writes it as section `tag`.
    pub fn write_encoded<T: BinaryEncode>(&mut self, tag: u8, value: &T) -> Result<(), WireError> {
        let mut body = BinaryWriter::new();
        value.encode(&mut body)?;
        self.write_section(tag, body.as_slice())
    }

    /// Encodes a section body with `encode_fn` and writes it under `tag`.
    pub fn write_with(
        &mut self,
        tag: u8,
        encode_fn: impl FnOnce(&mut BinaryWriter) -> Result<(), WireError>,
    ) -> Result<(), WireError> {
        let mut body = BinaryWriter::new();
        encode_fn(&mut body)?;
        self.write_section(tag, body.as_slice())
    }

    fn finish(mut self) -> Result<Vec<u8>, WireError> {
        self.write_section(EOF_SECTION_TAG, &[])?;
        Ok(self.writer.into_inner())
    }
}

/// Reads tagged length-prefixed sections from a verified record payload.
#[derive(Debug)]
pub struct SectionReader<'a> {
    reader: BinaryReader<'a>,
}

impl<'a> SectionReader<'a> {
    pub fn new(payload: &'a [u8]) -> Self {
        Self {
            reader: BinaryReader::new(payload),
        }
    }

    /// Reads the next raw `(tag, body)` pair.
    pub fn read_raw(&mut self) -> Result<(u8, &'a [u8]), WireError> {
        let tag = self.reader.read_u8()?;
        let len = self.reader.read_len("section", MAX_SECTION_LEN)?;
        let body = self.reader.read_bytes(len)?;
        Ok((tag, body))
    }

    /// Reads a section whose tag must equal `expected_tag` and decodes its body with `decode_fn`.
    pub fn read_section<T>(
        &mut self,
        expected_tag: u8,
        decode_fn: impl FnOnce(&mut BinaryReader<'_>) -> Result<T, WireError>,
    ) -> Result<T, WireError> {
        let (tag, body) = self.read_raw()?;
        if tag != expected_tag {
            return Err(WireError::UnexpectedSection {
                expected: expected_tag,
                found: tag,
            });
        }
        let mut inner = BinaryReader::new(body);
        let value = decode_fn(&mut inner)?;
        if !inner.is_eof() {
            return Err(WireError::SectionLengthMismatch {
                tag,
                expected: body.len(),
                consumed: inner.position(),
            });
        }
        Ok(value)
    }

    /// Reads and decodes a section whose body implements [`BinaryDecode`].
    pub fn read_decoded<T: BinaryDecode>(&mut self, expected_tag: u8) -> Result<T, WireError> {
        self.read_section(expected_tag, T::decode)
    }

    fn finish(&mut self) -> Result<(), WireError> {
        let (eof_tag, eof_body) = self.read_raw()?;
        if eof_tag != EOF_SECTION_TAG {
            return Err(WireError::UnexpectedSection {
                expected: EOF_SECTION_TAG,
                found: eof_tag,
            });
        }
        if !eof_body.is_empty() {
            return Err(WireError::SectionLengthMismatch {
                tag: EOF_SECTION_TAG,
                expected: eof_body.len(),
                consumed: 0,
            });
        }
        self.reader.ensure_eof()
    }
}

/// Binary record format carried inside the standard envelope.
pub trait Record: Sized {
    /// Four-byte magic identifying this record format (for example `*b"OTFR"`).
    const MAGIC: [u8; 4];

    /// Current supported wire format version (major.minor.patch).
    const FORMAT_VERSION: FormatVersion;

    /// Writes all format-specific sections (excluding the trailing `EOF_SECTION_TAG`).
    fn write_sections(&self, writer: &mut SectionWriter) -> Result<(), WireError>;

    /// Reads all format-specific sections (excluding the trailing `EOF_SECTION_TAG`).
    fn read_sections(reader: &mut SectionReader<'_>) -> Result<Self, WireError>;

    /// Validates structural and domain invariants of the decoded record.
    fn validate(&self) -> Result<(), Vec<Issue>>;
}

/// Encodes any [`Record`] into its canonical binary envelope with trailing CRC32.
pub fn encode<R: Record>(record: &R) -> Result<Vec<u8>, WireError> {
    let mut sections = SectionWriter::new();
    record.write_sections(&mut sections)?;
    let payload_bytes = sections.finish()?;
    let payload_len =
        u32::try_from(payload_bytes.len()).map_err(|_| WireError::LengthOverflow("payload"))?;

    let mut out =
        BinaryWriter::with_capacity(ENVELOPE_HEADER_LEN + payload_bytes.len() + CHECKSUM_LEN);
    let version = R::FORMAT_VERSION;
    out.write_bytes(&R::MAGIC);
    out.write_u16(version.major);
    out.write_u16(version.minor);
    out.write_u16(version.patch);
    out.write_u16(0); // reserved flags
    out.write_u32(payload_len);
    out.write_bytes(&payload_bytes);

    let checksum = crc32(out.as_slice());
    out.write_u32(checksum);
    Ok(out.into_inner())
}

/// Whether `bytes` use the pre-0.2 12-byte envelope header.
///
/// That header is magic (4), version `u16` (=1), flags `u16` (=0), payload length
/// `u32`, then payload and a trailing CRC32. The exact length relationship separates
/// it from a structured `1.0.0` header, whose first version word is also `1` but whose
/// payload length lives four bytes later.
fn is_legacy_envelope(bytes: &[u8]) -> bool {
    const LEGACY_HEADER_LEN: usize = 12;
    if bytes.len() < LEGACY_HEADER_LEN + CHECKSUM_LEN {
        return false;
    }
    // Legacy flags at offset 6 are always zero.
    if u16::from_le_bytes([bytes[6], bytes[7]]) != 0 {
        return false;
    }
    let payload_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    LEGACY_HEADER_LEN
        .checked_add(payload_len)
        .and_then(|total| total.checked_add(CHECKSUM_LEN))
        .is_some_and(|total| total == bytes.len())
}

/// Decodes and verifies a binary envelope into a [`Record`].
pub fn decode<R: Record>(bytes: &[u8]) -> Result<R, WireError> {
    let min_len = ENVELOPE_HEADER_LEN + CHECKSUM_LEN;
    if bytes.len() < min_len {
        return Err(WireError::UnexpectedEof {
            expected: min_len,
            remaining: bytes.len(),
        });
    }

    let mut envelope = BinaryReader::new(bytes);
    let magic = envelope.read_array::<4>()?;
    if magic != R::MAGIC {
        return Err(WireError::InvalidMagic {
            expected: R::MAGIC,
            found: magic,
        });
    }

    let major = envelope.read_u16()?;
    // The pre-release envelope stored one monotonic u16, always 1, where the new
    // header stores major.minor.patch. A structured 1.x file also starts with 1 as its
    // major, so the legacy layout is confirmed by its header length relationship, not
    // by the version word alone.
    if R::FORMAT_VERSION.major == 0 && major == LEGACY_ENVELOPE_VERSION && is_legacy_envelope(bytes)
    {
        return Err(WireError::LegacyEnvelopeVersion { version: major });
    }
    let version = FormatVersion::new(major, envelope.read_u16()?, envelope.read_u16()?);
    if !version.is_readable_by(R::FORMAT_VERSION) {
        return Err(WireError::UnsupportedVersion {
            found: version,
            supported: R::FORMAT_VERSION,
        });
    }

    let flags = envelope.read_u16()?;
    if flags != 0 {
        return Err(WireError::UnsupportedFlags(flags));
    }

    let payload_len = envelope.read_u32()? as usize;
    let payload_bytes = envelope.read_bytes(payload_len)?;
    let checksum_offset = envelope.position();
    let expected_checksum = envelope.read_u32()?;
    envelope.ensure_eof()?;

    let actual_checksum = crc32(&bytes[..checksum_offset]);
    if actual_checksum != expected_checksum {
        return Err(WireError::ChecksumMismatch {
            expected: expected_checksum,
            actual: actual_checksum,
        });
    }

    let mut sections = SectionReader::new(payload_bytes);
    let record = R::read_sections(&mut sections)?;
    sections.finish()?;
    Ok(record)
}

/// Encodes and writes a [`Record`] to any [`Write`] destination.
pub fn write_to<R: Record, W: Write>(record: &R, mut writer: W) -> Result<(), WireError> {
    let bytes = encode(record)?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

/// Encodes and writes a [`Record`] to a file at `path`.
pub fn write_to_path<R: Record>(record: &R, path: impl AsRef<Path>) -> Result<(), WireError> {
    let file = File::create(path)?;
    write_to(record, BufWriter::new(file))
}

/// Reads and decodes a [`Record`] from any [`Read`] source.
pub fn read_from<R: Record, S: Read>(mut reader: S) -> Result<R, WireError> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    decode(&bytes)
}

/// Reads and decodes a [`Record`] from a file at `path`.
pub fn read_from_path<R: Record>(path: impl AsRef<Path>) -> Result<R, WireError> {
    let file = File::open(path)?;
    read_from(BufReader::new(file))
}

impl BinaryEncode for bool {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_bool(*self);
        Ok(())
    }
}

impl BinaryDecode for bool {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_bool()
    }
}

impl BinaryEncode for u8 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u8(*self);
        Ok(())
    }
}

impl BinaryDecode for u8 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_u8()
    }
}

impl BinaryEncode for u16 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u16(*self);
        Ok(())
    }
}

impl BinaryDecode for u16 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_u16()
    }
}

impl BinaryEncode for u32 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u32(*self);
        Ok(())
    }
}

impl BinaryDecode for u32 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_u32()
    }
}

impl BinaryEncode for u64 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_u64(*self);
        Ok(())
    }
}

impl BinaryDecode for u64 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_u64()
    }
}

impl BinaryEncode for f64 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_f64(*self);
        Ok(())
    }
}

impl BinaryDecode for f64 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_f64()
    }
}

impl BinaryEncode for String {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_str(self)
    }
}

impl BinaryDecode for String {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_str()
    }
}

impl BinaryEncode for (f64, f64) {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_f64(self.0);
        writer.write_f64(self.1);
        Ok(())
    }
}

impl BinaryDecode for (f64, f64) {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        let x = reader.read_f64()?;
        let y = reader.read_f64()?;
        Ok((x, y))
    }
}

impl BinaryEncode for [u32; 16] {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        for &word in self {
            writer.write_u32(word);
        }
        Ok(())
    }
}

impl BinaryDecode for [u32; 16] {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        let mut words = [0u32; 16];
        for word in &mut words {
            *word = reader.read_u32()?;
        }
        Ok(words)
    }
}

impl<T: BinaryEncode> BinaryEncode for Vec<T> {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), WireError> {
        writer.write_vec(self)
    }
}

impl<T: BinaryDecode> BinaryDecode for Vec<T> {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, WireError> {
        reader.read_vec()
    }
}

#[cfg(test)]
mod format_version_tests {
    use super::FormatVersion;

    #[test]
    fn reader_accepts_same_minor_and_no_newer_patch() {
        let reader = FormatVersion::new(0, 2, 1);
        // An older or equal patch on the same minor line is readable.
        assert!(FormatVersion::new(0, 2, 0).is_readable_by(reader));
        assert!(FormatVersion::new(0, 2, 1).is_readable_by(reader));
        // A newer patch is not, and neither is another minor or major line.
        assert!(!FormatVersion::new(0, 2, 2).is_readable_by(reader));
        assert!(!FormatVersion::new(0, 3, 0).is_readable_by(reader));
        assert!(!FormatVersion::new(1, 2, 0).is_readable_by(reader));
    }
}
