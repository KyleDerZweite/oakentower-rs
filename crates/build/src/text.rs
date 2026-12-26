//! The text form of a code: `reverse(base64(zlib(json + 0x00 + checksum)))`.
//!
//! Codes from 2025 have the checksum before the zero byte, with every byte as a Unicode character.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_zlib_with_limit};
use serde_json::{Map, Value};

use crate::error::DecodeError;

/// Known codes have fewer than 1,500 characters.
const MAX_CODE_LEN: usize = 64 * 1024;
/// Known codes hold fewer than 3,000 bytes.
const MAX_JSON_LEN: usize = 1024 * 1024;
const COMPRESSION_LEVEL: u8 = 6;

/// The JSON object in `code` and whether its checksum matches.
pub(crate) fn read(code: &str) -> Result<(Map<String, Value>, bool), DecodeError> {
    let mut text: Vec<u8> = code.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if text.len() > MAX_CODE_LEN {
        return Err(DecodeError::TooLarge);
    }
    text.reverse();
    let end = text.iter().rposition(|&b| b != b'=').map_or(0, |i| i + 1);
    text.truncate(end);
    let is_base64 = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/');
    if text.is_empty() || !text.iter().all(is_base64) {
        return Err(DecodeError::NotACode);
    }
    let start = text
        .get(..4)
        .and_then(|start| STANDARD_NO_PAD.decode(start).ok());
    if !start.is_some_and(|start| has_zlib_header(&start)) {
        return Err(DecodeError::NotACode);
    }
    let compressed = STANDARD_NO_PAD
        .decode(&text)
        .map_err(|_| DecodeError::Damaged)?;
    let raw =
        decompress_to_vec_zlib_with_limit(&compressed, MAX_JSON_LEN).map_err(
            |error| match error.status {
                TINFLStatus::HasMoreOutput => DecodeError::TooLarge,
                _ => DecodeError::Damaged,
            },
        )?;
    let mut values = serde_json::Deserializer::from_slice(&raw).into_iter();
    let Some(Ok(fields)) = values.next() else {
        return Err(DecodeError::Damaged);
    };
    let (json, end) = raw.split_at(values.byte_offset());
    let sum = checksum(json);
    let current = [&[0], &sum[..]].concat();
    let from_2025: String = sum.into_iter().chain([0]).map(char::from).collect();
    Ok((fields, end == current || end == from_2025.as_bytes()))
}

pub(crate) fn write(json: &str) -> String {
    let mut raw = json.as_bytes().to_vec();
    let sum = checksum(&raw);
    raw.push(0);
    raw.extend(sum);
    let text = STANDARD.encode(compress_to_vec_zlib(&raw, COMPRESSION_LEVEL));
    text.chars().rev().collect()
}

fn has_zlib_header(bytes: &[u8]) -> bool {
    match bytes {
        [method, flags, ..] => {
            method & 0x0f == 8 && u16::from_be_bytes([*method, *flags]).is_multiple_of(31)
        }
        _ => false,
    }
}

/// Polynomial hash of the JSON and seven constant bytes, lowest byte first. Older game versions
/// used other constants.
fn checksum(json: &[u8]) -> [u8; 4] {
    const SUFFIX: [u8; 7] = [0x00, 0x00, 0x04, 0x2b, 0x07, 0x6e, 0x4f];
    let bytes = json.iter().chain(&SUFFIX);
    let sum = bytes.fold(0u32, |sum, &byte| {
        sum.wrapping_mul(167).wrapping_add(u32::from(byte))
    });
    sum.to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code_of(raw: &[u8]) -> String {
        let text = STANDARD.encode(compress_to_vec_zlib(raw, COMPRESSION_LEVEL));
        text.chars().rev().collect()
    }

    #[test]
    fn a_small_code_can_expand_only_to_the_limit() {
        let zeros = code_of(&vec![b' '; MAX_JSON_LEN + 1]);
        assert!(zeros.len() < MAX_CODE_LEN);
        assert_eq!(read(&zeros), Err(DecodeError::TooLarge));
        let long = "A".repeat(MAX_CODE_LEN + 1);
        assert_eq!(read(&long), Err(DecodeError::TooLarge));
    }

    #[test]
    fn valid_compression_with_broken_content_is_damaged() {
        for raw in [&b""[..], b"{\"a\":", b"[1]\0abcd", b"\xff\xfe"] {
            assert_eq!(read(&code_of(raw)), Err(DecodeError::Damaged));
        }
    }

    #[test]
    fn a_missing_or_wrong_checksum_is_noticed() {
        assert_eq!(read(&code_of(b"{}")), Ok((Map::new(), false)));
        assert_eq!(read(&code_of(b"{}\0abcd")), Ok((Map::new(), false)));
        assert_eq!(read(&write("{}")), Ok((Map::new(), true)));
    }

    #[test]
    fn codes_from_2025_are_read() {
        let mut raw = String::from("{}");
        raw.extend(checksum(b"{}").map(char::from));
        assert!(raw.len() > 6, "a byte above 127 takes two bytes");
        raw.push('\0');
        assert_eq!(read(&code_of(raw.as_bytes())), Ok((Map::new(), true)));
    }
}
