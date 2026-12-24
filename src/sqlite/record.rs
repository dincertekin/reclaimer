//! Decoding a row's bytes: varints, serial types and the values they describe.

use std::io;

use super::{Value, bad};

/// A big-endian u32 from the first four bytes, if there are four.
pub(super) fn be32(b: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?))
}

/// SQLite's variable-length integer: up to 9 bytes, 7 bits each (8 in the last).
pub(super) fn varint(b: &[u8]) -> (u64, usize) {
    let mut v = 0u64;
    for (i, &byte) in b.iter().take(9).enumerate() {
        if i == 8 {
            return ((v << 8) | byte as u64, 9);
        }
        v = (v << 7) | (byte & 0x7F) as u64;
        if byte & 0x80 == 0 {
            return (v, i + 1);
        }
    }
    (v, b.len().min(9))
}

/// A row: a header of type codes, then the values they describe.
pub(super) fn record(payload: &[u8]) -> io::Result<Vec<Value>> {
    let (header_len, mut pos) = varint(payload);
    let header_len = header_len as usize;
    let mut body = header_len;
    let mut values = Vec::new();
    while pos < header_len {
        let (kind, n) = varint(
            payload
                .get(pos..)
                .ok_or_else(|| bad("row header past end of row"))?,
        );
        pos += n;
        let size = value_size(kind).ok_or_else(|| bad("reserved type code"))?;
        let end = body
            .checked_add(size)
            .ok_or_else(|| bad("value past end of row"))?;
        let bytes = payload
            .get(body..end)
            .ok_or_else(|| bad("value past end of row"))?;
        body += size;
        values.push(decode(kind, bytes));
    }
    Ok(values)
}

/// How many body bytes a value of this serial type takes; `None` for the
/// reserved types 10 and 11.
pub(super) fn value_size(kind: u64) -> Option<usize> {
    Some(match kind {
        0 | 8 | 9 => 0,
        1 => 1,
        2 => 2,
        3 => 3,
        4 => 4,
        5 => 6,
        6 | 7 => 8,
        k if k >= 12 => usize::try_from((k - 12) / 2).ok()?,
        _ => return None,
    })
}

/// A value from its serial type and exactly `value_size(kind)` bytes.
pub(super) fn decode(kind: u64, bytes: &[u8]) -> Value {
    let int = || {
        let shift = 64 - 8 * bytes.len() as u32;
        let unsigned = bytes.iter().fold(0u64, |v, &b| (v << 8) | b as u64);
        // Shifting up and back down as signed extends the sign.
        ((unsigned << shift) as i64) >> shift
    };
    match kind {
        0 => Value::Null,
        1..=6 => Value::Int(int()),
        7 => Value::Real(f64::from_be_bytes(bytes.try_into().unwrap_or_default())),
        8 => Value::Int(0),
        9 => Value::Int(1),
        k if k % 2 == 0 => Value::Blob(bytes.to_vec()),
        _ => Value::Text(String::from_utf8_lossy(bytes).into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints() {
        assert_eq!(varint(&[0x7F]), (127, 1));
        assert_eq!(varint(&[0x81, 0x00]), (128, 2));
        assert_eq!(varint(&[0xFF; 9]), (u64::MAX, 9));
    }
}
