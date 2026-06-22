//! The length-framed encoding collection arguments and results cross the C ABI
//! on. All integers little-endian; this framing is the FFI's own, not the Yeti
//! wire protocol (which lives in the Rust core). The C# `Wire` class is the
//! mirror reader/writer.
//!
//! Layouts (all integers little-endian):
//! - **entries**: `u32 count`, then per entry: `u32 key_len`, key utf8,
//!   `u32 val_len`, value bytes.
//! - **keys**: `u32 count`, then per key: `u32 len`, key utf8.
//! - **values** (`get_many`): `u32 count`, then per slot: `u8 present`,
//!   `[u32 len, bytes]` when present.
//! - **records** (`query.execute`): the entries layout with an empty key per
//!   record, so the C# entries reader handles it unchanged.
//! - **fields** (`log.emit`): `u32 count`, then per field: `u32 klen`, key
//!   utf8, `u32 vlen`, value utf8.

use crate::buffer::slice;
use yeti_sdk::remote as client;

/// Frame a list of `(key, value)` entries (scan-prefix, cursor pages).
pub fn frame_entries(entries: &[client::Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        let k = e.key.as_bytes();
        out.extend_from_slice(&(k.len() as u32).to_le_bytes());
        out.extend_from_slice(k);
        out.extend_from_slice(&(e.value.len() as u32).to_le_bytes());
        out.extend_from_slice(&e.value);
    }
    out
}

/// Frame a list of keys (the scan result).
pub fn frame_keys(keys: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(keys.len() as u32).to_le_bytes());
    for k in keys {
        let b = k.as_bytes();
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
    }
    out
}

/// Frame a `get_many` result: one slot per requested key, in order, a present
/// flag then the bytes (absent slots carry only the `0` flag).
pub fn frame_values(values: &[Option<Vec<u8>>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(values.len() as u32).to_le_bytes());
    for v in values {
        match v {
            Some(bytes) => {
                out.push(1);
                out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(bytes);
            }
            None => out.push(0),
        }
    }
    out
}

/// Frame a list of keyless records (a `Query::execute` result) as the entries
/// frame, with an empty key per record so the C# `DecodeEntries` reader handles
/// it unchanged.
pub fn frame_records(records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(records.len() as u32).to_le_bytes());
    for rec in records {
        // empty key
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(rec.len() as u32).to_le_bytes());
        out.extend_from_slice(rec);
    }
    out
}

/// Read a little-endian `u32` at `*off`, advancing `off`. `None` on short input.
pub fn read_u32(buf: &[u8], off: &mut usize) -> Option<u32> {
    let bytes = buf.get(*off..*off + 4)?;
    *off += 4;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// Parse the C#-supplied keys frame (`u32 count`, then `u32 len`+utf8 per key).
/// `None` on a malformed or truncated frame.
///
/// # Safety
/// When `p` is non-null and `len` non-zero, `p` must be valid for reads of
/// `len` bytes.
pub unsafe fn parse_keys(p: *const u8, len: usize) -> Option<Vec<String>> {
    parse_keys_bytes(slice(p, len))
}

/// Parse the C#-supplied entries frame (same layout as [`frame_entries`]).
/// `None` on a malformed or truncated frame.
///
/// # Safety
/// When `p` is non-null and `len` non-zero, `p` must be valid for reads of
/// `len` bytes.
pub unsafe fn parse_entries(p: *const u8, len: usize) -> Option<Vec<client::Entry>> {
    parse_entries_bytes(slice(p, len))
}

/// Parse the C#-supplied fields frame into `(key, value)` pairs. `None` on a
/// malformed or truncated frame.
///
/// # Safety
/// When `p` is non-null and `len` non-zero, `p` must be valid for reads of
/// `len` bytes.
pub unsafe fn parse_fields(p: *const u8, len: usize) -> Option<Vec<(String, String)>> {
    parse_fields_bytes(slice(p, len))
}

// --- pure byte-slice cores (safe; unit-tested) ----------------------------

fn parse_keys_bytes(buf: &[u8]) -> Option<Vec<String>> {
    let mut off = 0usize;
    let count = read_u32(buf, &mut off)? as usize;
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        let klen = read_u32(buf, &mut off)? as usize;
        let bytes = buf.get(off..off + klen)?;
        off += klen;
        keys.push(String::from_utf8(bytes.to_vec()).ok()?);
    }
    Some(keys)
}

fn parse_entries_bytes(buf: &[u8]) -> Option<Vec<client::Entry>> {
    let mut off = 0usize;
    let count = read_u32(buf, &mut off)? as usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let klen = read_u32(buf, &mut off)? as usize;
        let kbytes = buf.get(off..off + klen)?;
        off += klen;
        let key = String::from_utf8(kbytes.to_vec()).ok()?;
        let vlen = read_u32(buf, &mut off)? as usize;
        let vbytes = buf.get(off..off + vlen)?;
        off += vlen;
        entries.push(client::Entry {
            key,
            value: vbytes.to_vec(),
        });
    }
    Some(entries)
}

fn parse_fields_bytes(buf: &[u8]) -> Option<Vec<(String, String)>> {
    let mut off = 0usize;
    let count = read_u32(buf, &mut off)? as usize;
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let klen = read_u32(buf, &mut off)? as usize;
        let kbytes = buf.get(off..off + klen)?;
        off += klen;
        let vlen = read_u32(buf, &mut off)? as usize;
        let vbytes = buf.get(off..off + vlen)?;
        off += vlen;
        fields.push((
            String::from_utf8(kbytes.to_vec()).ok()?,
            String::from_utf8(vbytes.to_vec()).ok()?,
        ));
    }
    Some(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(k: &str, v: &[u8]) -> client::Entry {
        client::Entry {
            key: k.to_string(),
            value: v.to_vec(),
        }
    }

    #[test]
    fn entries_frame_roundtrips() {
        let entries = vec![entry("a", b"A"), entry("bb", b""), entry("c", &[0, 1, 255])];
        let framed = frame_entries(&entries);
        let back = parse_entries_bytes(&framed).expect("parse");
        assert_eq!(back.len(), 3);
        assert_eq!(back[0].key, "a");
        assert_eq!(back[0].value, b"A");
        assert_eq!(back[1].key, "bb");
        assert!(back[1].value.is_empty());
        assert_eq!(back[2].value, vec![0, 1, 255]);
    }

    #[test]
    fn keys_frame_roundtrips() {
        let keys = vec!["lang-cs".to_string(), "lang-fs".to_string()];
        let framed = frame_keys(&keys);
        assert_eq!(parse_keys_bytes(&framed), Some(keys));
    }

    #[test]
    fn empty_collections_frame_as_a_bare_count() {
        assert_eq!(frame_keys(&[]), 0u32.to_le_bytes());
        assert_eq!(frame_entries(&[]), 0u32.to_le_bytes());
        assert_eq!(parse_keys_bytes(&0u32.to_le_bytes()), Some(vec![]));
        assert_eq!(parse_entries_bytes(&0u32.to_le_bytes()).unwrap().len(), 0);
    }

    #[test]
    fn values_frame_preserves_absent_slots() {
        let values = vec![Some(b"A".to_vec()), None, Some(b"B".to_vec())];
        let framed = frame_values(&values);
        // count(4) + [1, len(4), 'A'] + [0] + [1, len(4), 'B'] = 4+6+1+6 = 17
        assert_eq!(framed.len(), 17);
        // First slot present, second absent.
        assert_eq!(framed[4], 1);
        assert_eq!(framed[4 + 1 + 4 + 1], 0);
    }

    #[test]
    fn records_frame_uses_empty_keys() {
        let records = vec![b"row1".to_vec(), b"row2".to_vec()];
        let framed = frame_records(&records);
        let back = parse_entries_bytes(&framed).expect("parse");
        assert_eq!(back.len(), 2);
        assert!(back[0].key.is_empty());
        assert_eq!(back[0].value, b"row1");
        assert_eq!(back[1].value, b"row2");
    }

    #[test]
    fn fields_frame_roundtrips() {
        let bytes = {
            // Build a fields frame: 1 field, ("lang","csharp").
            let mut out = Vec::new();
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&4u32.to_le_bytes());
            out.extend_from_slice(b"lang");
            out.extend_from_slice(&6u32.to_le_bytes());
            out.extend_from_slice(b"csharp");
            out
        };
        let back = parse_fields_bytes(&bytes).expect("parse");
        assert_eq!(back, vec![("lang".to_string(), "csharp".to_string())]);
    }

    #[test]
    fn truncated_frame_is_rejected_not_panicked() {
        // count claims 1 key but no length follows.
        assert_eq!(parse_keys_bytes(&1u32.to_le_bytes()), None);
        // length runs past the buffer.
        let mut buf = 1u32.to_le_bytes().to_vec();
        buf.extend_from_slice(&99u32.to_le_bytes());
        buf.extend_from_slice(b"short");
        assert_eq!(parse_keys_bytes(&buf), None);
    }

    #[test]
    fn empty_buffer_is_rejected() {
        assert_eq!(parse_keys_bytes(&[]), None);
        assert!(parse_entries_bytes(&[]).is_none());
        assert!(parse_fields_bytes(&[]).is_none());
    }

    #[test]
    fn non_utf8_key_is_rejected() {
        let mut buf = 1u32.to_le_bytes().to_vec();
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&[0xff, 0xfe]); // invalid utf8
        assert_eq!(parse_keys_bytes(&buf), None);
    }

    #[test]
    fn read_u32_advances_and_stops_at_the_edge() {
        let buf = [1u8, 0, 0, 0, 2, 0, 0, 0];
        let mut off = 0;
        assert_eq!(read_u32(&buf, &mut off), Some(1));
        assert_eq!(off, 4);
        assert_eq!(read_u32(&buf, &mut off), Some(2));
        assert_eq!(off, 8);
        assert_eq!(read_u32(&buf, &mut off), None);
    }
}
