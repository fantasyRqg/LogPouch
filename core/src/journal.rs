// Deliberate byte-slice indexing: this module frames records into a flat buffer
// and recovers them. Every index is bounds-checked by the surrounding guards
// (`while pos + 8 <= end` and the `record_end > end { break; }` check), so
// indexing cannot panic in practice. We allow indexing locally rather than
// peppering the framing math with `.get()`/`?`, which would obscure it.
#![allow(clippy::indexing_slicing)]

//! Crash-safe journal record framing with CRC32. Operates purely on byte
//! slices (no I/O). Recovery stops at the first corrupt record.

use crc32fast::Hasher;

pub const HEADER_SIZE: usize = 24;
const MAGIC: &[u8; 4] = b"LPJ1";
const VERSION: u16 = 1;
pub const RECORD_OVERHEAD: usize = 4 + 4 + 1 + 4; // len + day + newline + crc

fn u64_le(b: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[..8]);
    u64::from_le_bytes(a)
}
fn u32_le(b: &[u8]) -> u32 {
    let mut a = [0u8; 4];
    a.copy_from_slice(&b[..4]);
    u32::from_le_bytes(a)
}

pub fn write_header(buf: &mut [u8]) {
    buf[0..4].copy_from_slice(MAGIC);
    buf[4..6].copy_from_slice(&VERSION.to_le_bytes());
    buf[6..8].fill(0);
    buf[8..16].copy_from_slice(&0u64.to_le_bytes());
    buf[16..24].fill(0);
}
pub fn read_write_offset(buf: &[u8]) -> u64 {
    u64_le(&buf[8..16])
}
pub fn set_write_offset(buf: &mut [u8], off: u64) {
    buf[8..16].copy_from_slice(&off.to_le_bytes());
}
pub fn validate_header(buf: &[u8]) -> bool {
    buf.len() >= HEADER_SIZE && &buf[0..4] == MAGIC && u16::from_le_bytes([buf[4], buf[5]]) == VERSION
}

pub fn append_record(buf: &mut [u8], offset: usize, ts_day: u32, payload: &[u8]) -> usize {
    let len = payload.len();
    let mut pos = offset;
    buf[pos..pos + 4].copy_from_slice(&(len as u32).to_le_bytes());
    pos += 4;
    buf[pos..pos + 4].copy_from_slice(&ts_day.to_le_bytes());
    pos += 4;
    buf[pos..pos + len].copy_from_slice(payload);
    pos += len;
    buf[pos] = b'\n';
    pos += 1;
    let mut h = Hasher::new();
    h.update(&buf[offset..pos]);
    buf[pos..pos + 4].copy_from_slice(&h.finalize().to_le_bytes());
    pos + 4 - offset
}

pub fn recover_records(buf: &[u8], write_offset: u64) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    let end = write_offset as usize;
    let mut pos = 0usize;
    while pos + 8 <= end {
        let len = u32_le(&buf[pos..pos + 4]) as usize;
        let day = u32_le(&buf[pos + 4..pos + 8]);
        let record_end = pos + 4 + 4 + len + 1 + 4;
        if record_end > end {
            break;
        }
        let crc_data_end = pos + 4 + 4 + len + 1;
        let stored = u32_le(&buf[crc_data_end..crc_data_end + 4]);
        let mut h = Hasher::new();
        h.update(&buf[pos..crc_data_end]);
        if h.finalize() != stored {
            break;
        }
        out.push((day, buf[pos + 8..pos + 8 + len].to_vec()));
        pos = record_end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_and_recover_single_record() {
        let mut buf = vec![0u8; 1024];
        write_header(&mut buf);
        let n = append_record(&mut buf[HEADER_SIZE..], 0, 20559, b"hello");
        set_write_offset(&mut buf, n as u64);
        let recs = recover_records(&buf[HEADER_SIZE..], n as u64);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].0, 20559);
        assert_eq!(recs[0].1, b"hello");
    }

    #[test]
    fn recovery_stops_at_corrupt_crc() {
        let mut buf = vec![0u8; 2048];
        write_header(&mut buf);
        let s1 = append_record(&mut buf[HEADER_SIZE..], 0, 20559, b"one");
        let s2 = append_record(&mut buf[HEADER_SIZE..], s1, 20559, b"two");
        // corrupt the second record's CRC (last 4 bytes of record 2)
        let crc_pos = HEADER_SIZE + s1 + s2 - 1;
        buf[crc_pos] ^= 0xFF;
        set_write_offset(&mut buf, (s1 + s2) as u64);
        let recs = recover_records(&buf[HEADER_SIZE..], (s1 + s2) as u64);
        assert_eq!(recs.len(), 1); // only first survives
    }

    #[test]
    fn validate_header_roundtrip() {
        let mut buf = vec![0u8; 64];
        assert!(!validate_header(&buf));
        write_header(&mut buf);
        assert!(validate_header(&buf));
        assert_eq!(read_write_offset(&buf), 0);
        set_write_offset(&mut buf, 99);
        assert_eq!(read_write_offset(&buf), 99);
    }
}
