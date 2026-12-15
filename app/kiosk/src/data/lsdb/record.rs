//! Varints, record (row) decoding and text decoding for the LSDB reader.
//!
//! https://sqlite.org/fileformat2.html §2.1 (varints) and §2.7 (record format).
use super::{Enc, LsdbError};

pub(super) fn be_u16(b: &[u8], at: usize) -> Result<u16, LsdbError> {
    let s = b.get(at..at + 2).ok_or(LsdbError::Truncated("u16 field"))?;
    Ok(u16::from_be_bytes([s[0], s[1]]))
}

pub(super) fn be_u32(b: &[u8], at: usize) -> Result<u32, LsdbError> {
    let s = b.get(at..at + 4).ok_or(LsdbError::Truncated("u32 field"))?;
    Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// §2.1: up to 9 bytes, 7 bits each, the ninth contributing 8 bits.
pub(super) fn varint(b: &[u8], at: &mut usize) -> Result<u64, LsdbError> {
    let mut v: u64 = 0;
    for i in 0..9 {
        let byte = *b.get(*at).ok_or(LsdbError::Truncated("varint"))?;
        *at += 1;
        if i == 8 {
            return Ok((v << 8) | byte as u64);
        }
        v = (v << 7) | (byte & 0x7f) as u64;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(LsdbError::Corrupt("varint"))
}

pub(super) enum Col {
    Null,
    Int(i64),
    Real,
    Text(Vec<u8>),
    Blob(Vec<u8>),
}

/// §2.7 record: header-size varint, serial-type varints, then the value bytes.
pub(super) fn decode_record(payload: &[u8]) -> Result<Vec<Col>, LsdbError> {
    let mut at = 0usize;
    let hdr_len = varint(payload, &mut at)? as usize;
    if hdr_len < at || hdr_len > payload.len() {
        return Err(LsdbError::Corrupt("record header length"));
    }
    let mut types = Vec::new();
    while at < hdr_len {
        types.push(varint(payload, &mut at)?);
    }
    if at != hdr_len {
        return Err(LsdbError::Corrupt("record header overrun"));
    }
    let mut body = hdr_len;
    let mut cols = Vec::with_capacity(types.len());
    for st in types {
        if st == 0 {
            cols.push(Col::Null);
            continue;
        }
        if st == 8 || st == 9 {
            cols.push(Col::Int(st as i64 - 8));
            continue;
        }
        if st == 10 || st == 11 {
            return Err(LsdbError::Unsupported("internal record serial type"));
        }
        let n = match st {
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 4,
            5 => 6,
            6 | 7 => 8,
            _ => ((st - 12) / 2) as usize,
        };
        let s = payload
            .get(body..body + n)
            .ok_or(LsdbError::Corrupt("record body"))?;
        match st {
            1..=6 => cols.push(Col::Int(int_of(s))),
            7 => cols.push(Col::Real),
            _ if st % 2 == 0 => cols.push(Col::Blob(s.to_vec())),
            _ => cols.push(Col::Text(s.to_vec())),
        }
        body += n;
    }
    if body > payload.len() {
        return Err(LsdbError::Corrupt("record body overrun"));
    }
    Ok(cols)
}

/// Big-endian two's-complement integer of 1..=8 bytes (serial types 1..=6).
fn int_of(b: &[u8]) -> i64 {
    let mut v: i64 = if b.first().is_some_and(|x| x & 0x80 != 0) { -1 } else { 0 };
    for byte in b {
        v = (v << 8) | *byte as i64;
    }
    v
}

pub(super) fn decode_text(b: &[u8], enc: Enc) -> Result<String, LsdbError> {
    match enc {
        Enc::Utf8 => std::str::from_utf8(b)
            .map(str::to_owned)
            .map_err(|_| LsdbError::BadText("UTF-8 key")),
        Enc::Utf16Le => decode_utf16(b, true),
        Enc::Utf16Be => decode_utf16(b, false),
    }
}

/// UTF-16 text → String, rejecting odd lengths and unpaired surrogates.
pub(super) fn decode_utf16(b: &[u8], le: bool) -> Result<String, LsdbError> {
    if !b.len().is_multiple_of(2) {
        return Err(LsdbError::BadText("UTF-16 (odd byte length)"));
    }
    let units: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| {
            if le {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            }
        })
        .collect();
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map_err(|_| LsdbError::BadText("UTF-16 (unpaired surrogate)"))
}
