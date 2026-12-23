use std::error::Error;
use std::fmt;
use std::io;
use std::string::FromUtf8Error;

/// Four-byte file magic identifying an Oaken Tower Fixture Recording (`.otfr`).
pub const OTFR_MAGIC: [u8; 4] = *b"OTFR";

/// Current binary format version.
pub const OTFR_FORMAT_VERSION: u16 = 1;

/// Fixed byte length of the envelope header: magic (4) + version (2) + flags (2) + payload_len (4).
pub const OTFR_ENVELOPE_HEADER_LEN: usize = 12;

/// Fixed byte length of the trailing CRC32 checksum.
pub const OTFR_CHECKSUM_LEN: usize = 4;

/// Maximum byte length allowed for a single UTF-8 string in an `.otfr` file.
pub const MAX_STRING_LEN: usize = 1024 * 1024;

/// Maximum number of elements allowed in a single decoded collection.
pub const MAX_COLLECTION_LEN: usize = 1_000_000;

/// Maximum byte length allowed for a single section payload.
pub const MAX_SECTION_LEN: usize = 64 * 1024 * 1024;

/// Section tags inside the `.otfr` binary stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SectionTag {
    Header = 0x01,
    InitialState = 0x02,
    Events = 0x03,
    FinalState = 0x04,
    EndOfFile = 0xFF,
}

impl SectionTag {
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(tag: u8) -> Result<Self, OtfrError> {
        match tag {
            0x01 => Ok(Self::Header),
            0x02 => Ok(Self::InitialState),
            0x03 => Ok(Self::Events),
            0x04 => Ok(Self::FinalState),
            0xFF => Ok(Self::EndOfFile),
            other => Err(OtfrError::InvalidSectionTag(other)),
        }
    }
}

impl fmt::Display for SectionTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header => f.write_str("Header"),
            Self::InitialState => f.write_str("InitialState"),
            Self::Events => f.write_str("Events"),
            Self::FinalState => f.write_str("FinalState"),
            Self::EndOfFile => f.write_str("EndOfFile"),
        }
    }
}

/// Errors returned while encoding or decoding `.otfr` binary fixtures.
#[derive(Debug)]
pub enum OtfrError {
    Io(io::Error),
    InvalidMagic([u8; 4]),
    UnsupportedVersion {
        found: u16,
        supported: u16,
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
        expected: SectionTag,
        found: SectionTag,
    },
    SectionLengthMismatch {
        tag: SectionTag,
        expected: usize,
        consumed: usize,
    },
    HeaderVersionMismatch {
        envelope: u16,
        header: u16,
    },
    LengthLimitExceeded {
        kind: &'static str,
        len: usize,
        max: usize,
    },
    LengthOverflow(&'static str),
}

impl fmt::Display for OtfrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::InvalidMagic(found) => {
                write!(
                    f,
                    "invalid OTFR magic: expected {OTFR_MAGIC:?}, found {found:?}"
                )
            }
            Self::UnsupportedVersion { found, supported } => {
                write!(
                    f,
                    "unsupported OTFR format version {found} (supported: {supported})"
                )
            }
            Self::UnsupportedFlags(flags) => {
                write!(f, "unsupported OTFR envelope flags: 0x{flags:04x}")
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
                write!(
                    f,
                    "unexpected {remaining} trailing bytes after OTFR payload"
                )
            }
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    "OTFR checksum mismatch: expected 0x{expected:08x}, computed 0x{actual:08x}"
                )
            }
            Self::InvalidUtf8(err) => write!(f, "invalid UTF-8 string in OTFR stream: {err}"),
            Self::InvalidEnumTag { kind, tag } => {
                write!(f, "invalid enum tag {tag} for {kind}")
            }
            Self::InvalidSectionTag(tag) => write!(f, "invalid OTFR section tag 0x{tag:02x}"),
            Self::UnexpectedSection { expected, found } => {
                write!(
                    f,
                    "unexpected OTFR section: expected {expected}, found {found}"
                )
            }
            Self::SectionLengthMismatch {
                tag,
                expected,
                consumed,
            } => {
                write!(
                    f,
                    "OTFR section {tag} length mismatch: declared {expected} bytes, consumed {consumed}"
                )
            }
            Self::HeaderVersionMismatch { envelope, header } => {
                write!(
                    f,
                    "OTFR version mismatch: envelope has {envelope}, header section has {header}"
                )
            }
            Self::LengthLimitExceeded { kind, len, max } => {
                write!(f, "{kind} length {len} exceeds maximum allowed {max}")
            }
            Self::LengthOverflow(kind) => write!(f, "{kind} length overflows u32"),
        }
    }
}

impl Error for OtfrError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidUtf8(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for OtfrError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<FromUtf8Error> for OtfrError {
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

/// Trait for types that can be encoded into the little-endian `.otfr` binary format.
pub trait BinaryEncode {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError>;
}

/// Trait for types that can be decoded from the little-endian `.otfr` binary format.
pub trait BinaryDecode: Sized {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError>;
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
    ) -> Result<(), OtfrError> {
        if len > max {
            return Err(OtfrError::LengthLimitExceeded { kind, len, max });
        }
        let len_u32 = u32::try_from(len).map_err(|_| OtfrError::LengthOverflow(kind))?;
        self.write_u32(len_u32);
        Ok(())
    }

    pub fn write_str(&mut self, value: &str) -> Result<(), OtfrError> {
        let bytes = value.as_bytes();
        self.write_len(bytes.len(), "string", MAX_STRING_LEN)?;
        self.write_bytes(bytes);
        Ok(())
    }

    pub fn write_vec<T: BinaryEncode>(&mut self, items: &[T]) -> Result<(), OtfrError> {
        self.write_len(items.len(), "collection", MAX_COLLECTION_LEN)?;
        for item in items {
            item.encode(self)?;
        }
        Ok(())
    }

    pub fn write_section(&mut self, tag: SectionTag, body: &[u8]) -> Result<(), OtfrError> {
        self.write_u8(tag.to_u8());
        self.write_len(body.len(), "section", MAX_SECTION_LEN)?;
        self.write_bytes(body);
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

    pub fn ensure_eof(&self) -> Result<(), OtfrError> {
        let remaining = self.remaining();
        if remaining == 0 {
            Ok(())
        } else {
            Err(OtfrError::TrailingBytes { remaining })
        }
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], OtfrError> {
        let remaining = self.remaining();
        if len > remaining {
            return Err(OtfrError::UnexpectedEof {
                expected: len,
                remaining,
            });
        }
        let start = self.pos;
        self.pos += len;
        Ok(&self.data[start..self.pos])
    }

    pub fn read_array<const N: usize>(&mut self) -> Result<[u8; N], OtfrError> {
        let slice = self.read_bytes(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(slice);
        Ok(out)
    }

    pub fn read_u8(&mut self) -> Result<u8, OtfrError> {
        Ok(self.read_array::<1>()?[0])
    }

    pub fn read_bool(&mut self) -> Result<bool, OtfrError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            tag => Err(OtfrError::InvalidEnumTag { kind: "bool", tag }),
        }
    }

    pub fn read_u16(&mut self) -> Result<u16, OtfrError> {
        Ok(u16::from_le_bytes(self.read_array::<2>()?))
    }

    pub fn read_u32(&mut self) -> Result<u32, OtfrError> {
        Ok(u32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_i32(&mut self) -> Result<i32, OtfrError> {
        Ok(i32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_u64(&mut self) -> Result<u64, OtfrError> {
        Ok(u64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_i64(&mut self) -> Result<i64, OtfrError> {
        Ok(i64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_f64(&mut self) -> Result<f64, OtfrError> {
        Ok(f64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_len(&mut self, kind: &'static str, max: usize) -> Result<usize, OtfrError> {
        let len = self.read_u32()? as usize;
        if len > max {
            return Err(OtfrError::LengthLimitExceeded { kind, len, max });
        }
        Ok(len)
    }

    pub fn read_str(&mut self) -> Result<String, OtfrError> {
        let len = self.read_len("string", MAX_STRING_LEN)?;
        let bytes = self.read_bytes(len)?;
        Ok(String::from_utf8(bytes.to_vec())?)
    }

    pub fn read_vec<T: BinaryDecode>(&mut self) -> Result<Vec<T>, OtfrError> {
        let count = self.read_len("collection", MAX_COLLECTION_LEN)?;
        // Cap preallocation to avoid OOM from malicious counts within remaining bytes.
        let mut items = Vec::with_capacity(count.min(self.remaining()));
        for _ in 0..count {
            items.push(T::decode(self)?);
        }
        Ok(items)
    }

    pub fn read_section(&mut self) -> Result<(SectionTag, &'a [u8]), OtfrError> {
        let tag = SectionTag::from_u8(self.read_u8()?)?;
        let len = self.read_len("section", MAX_SECTION_LEN)?;
        let body = self.read_bytes(len)?;
        Ok((tag, body))
    }
}

impl BinaryEncode for bool {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_bool(*self);
        Ok(())
    }
}

impl BinaryDecode for bool {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        reader.read_bool()
    }
}

impl BinaryEncode for u8 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u8(*self);
        Ok(())
    }
}

impl BinaryDecode for u8 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        reader.read_u8()
    }
}

impl BinaryEncode for u16 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u16(*self);
        Ok(())
    }
}

impl BinaryDecode for u16 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        reader.read_u16()
    }
}

impl BinaryEncode for u32 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u32(*self);
        Ok(())
    }
}

impl BinaryDecode for u32 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        reader.read_u32()
    }
}

impl BinaryEncode for u64 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_u64(*self);
        Ok(())
    }
}

impl BinaryDecode for u64 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        reader.read_u64()
    }
}

impl BinaryEncode for f64 {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_f64(*self);
        Ok(())
    }
}

impl BinaryDecode for f64 {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        reader.read_f64()
    }
}

impl BinaryEncode for String {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_str(self)
    }
}

impl BinaryDecode for String {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        reader.read_str()
    }
}

impl BinaryEncode for (f64, f64) {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        writer.write_f64(self.0);
        writer.write_f64(self.1);
        Ok(())
    }
}

impl BinaryDecode for (f64, f64) {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        let x = reader.read_f64()?;
        let y = reader.read_f64()?;
        Ok((x, y))
    }
}

impl BinaryEncode for [u32; 16] {
    fn encode(&self, writer: &mut BinaryWriter) -> Result<(), OtfrError> {
        for &word in self {
            writer.write_u32(word);
        }
        Ok(())
    }
}

impl BinaryDecode for [u32; 16] {
    fn decode(reader: &mut BinaryReader<'_>) -> Result<Self, OtfrError> {
        let mut words = [0u32; 16];
        for word in &mut words {
            *word = reader.read_u32()?;
        }
        Ok(words)
    }
}
