//! Log file naming helpers: active/rotated names, classification, and
//! timestamp parsing (second precision) for retention.

use crate::time_util::{civil_from_days, utc_days_from_millis};

pub fn active_name(prefix: &str, ext: &str) -> String {
    format!("{prefix}-active.{ext}")
}

/// e.g. "logpouch-2026-04-16T00-00-00-001.jsonl"
pub fn rotated_name(prefix: &str, ms: u64, seq: u32, ext: &str, gz: bool) -> String {
    let (y, mo, d) = civil_from_days(utc_days_from_millis(ms));
    let rem = ms % 86_400_000 / 1000;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let base = format!("{prefix}-{y:04}-{mo:02}-{d:02}T{h:02}-{mi:02}-{s:02}-{seq:03}.{ext}");
    if gz {
        format!("{base}.gz")
    } else {
        base
    }
}

pub fn is_rotated_log(name: &str, prefix: &str, ext: &str) -> bool {
    name.starts_with(&format!("{prefix}-2"))
        && (name.ends_with(&format!(".{ext}")) || name.ends_with(&format!(".{ext}.gz")))
        && !name.contains("-active.")
}

/// Parse the embedded "YYYY-MM-DDTHH-MM-SS" back into epoch millis (second precision).
/// Strips the known `{prefix}-` so the parser is robust to prefixes that themselves
/// contain hyphens (e.g. "my-app").
pub fn parse_ts_millis_from_name(name: &str, prefix: &str) -> Option<u64> {
    let after = name.strip_prefix(&format!("{prefix}-"))?; // drop the exact known prefix
    let stamp: String = after.chars().take(19).collect(); // "2026-04-16T00-00-00"
    let (date, time) = stamp.split_once('T')?;
    let mut dp = date.split('-');
    let mut tp = time.split('-');
    let y: i64 = dp.next()?.parse().ok()?;
    let mo: u32 = dp.next()?.parse().ok()?;
    let d: u32 = dp.next()?.parse().ok()?;
    if dp.next().is_some() {
        return None;
    }
    let h: u64 = tp.next()?.parse().ok()?;
    let mi: u64 = tp.next()?.parse().ok()?;
    let s: u64 = tp.next()?.parse().ok()?;
    if tp.next().is_some() {
        return None;
    }
    let days = days_from_civil(y, mo, d)?;
    Some(days * 86_400_000 + (h * 3600 + mi * 60 + s) * 1000)
}

/// Parse the trailing `-NNN` rotation sequence from a rotated log name.
/// e.g. "logpouch-2026-04-16T00-00-00-007.jsonl" -> Some(7),
/// "logpouch-2026-04-16T00-00-00-007.jsonl.gz" -> Some(7).
pub fn parse_seq_from_name(name: &str) -> Option<u32> {
    // strip ".gz" then the file extension, leaving the base.
    let base = name.strip_suffix(".gz").unwrap_or(name);
    let base = base.rsplit_once('.').map(|(b, _ext)| b).unwrap_or(base);
    let seq = base.rsplit_once('-').map(|(_, s)| s)?;
    seq.parse().ok()
}

fn days_from_civil(y: i64, m: u32, d: u32) -> Option<u64> {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_adj = i64::from(if m > 2 { m - 3 } else { m + 9 });
    let doy = (153 * m_adj + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    if days < 0 {
        None
    } else {
        Some(days as u64)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // unwrap is acceptable in test assertions
mod tests {
    use super::*;

    #[test]
    fn active_name_is_stable() {
        assert_eq!(active_name("logpouch", "jsonl"), "logpouch-active.jsonl");
    }

    #[test]
    fn rotated_name_sorts_by_time() {
        let a = rotated_name("logpouch", 1_776_297_600_000, 1, "jsonl", false);
        let b = rotated_name("logpouch", 1_776_297_660_000, 2, "jsonl", false);
        assert!(a < b, "{a} should sort before {b}");
        assert!(a.starts_with("logpouch-2026-04-16T"));
        assert!(a.ends_with("-001.jsonl"));
    }

    #[test]
    fn gz_suffix_applied() {
        let g = rotated_name("logpouch", 1_776_297_600_000, 1, "jsonl", true);
        assert!(g.ends_with(".jsonl.gz"));
    }

    #[test]
    fn parse_seq_from_name_works() {
        let n = rotated_name("logpouch", 1_776_297_600_000, 7, "jsonl", false);
        assert_eq!(parse_seq_from_name(&n), Some(7));
        let g = rotated_name("logpouch", 1_776_297_600_000, 42, "jsonl", true);
        assert_eq!(parse_seq_from_name(&g), Some(42));
        assert_eq!(parse_seq_from_name("logpouch-active.jsonl"), None);
        assert_eq!(parse_seq_from_name("garbage"), None);
    }

    #[test]
    fn parse_ts_roundtrip() {
        let n = rotated_name("logpouch", 1_776_297_600_000, 1, "jsonl", false);
        // names use second precision; compare on seconds
        let parsed = parse_ts_millis_from_name(&n, "logpouch").unwrap();
        assert_eq!(parsed / 1000, 1_776_297_600_000 / 1000);
    }

    #[test]
    fn parse_ts_handles_hyphenated_prefix() {
        // A prefix containing hyphens must still parse the embedded timestamp.
        let n = rotated_name("my-app", 1_776_297_600_000, 1, "jsonl", false);
        let parsed = parse_ts_millis_from_name(&n, "my-app").unwrap();
        assert_eq!(parsed / 1000, 1_776_297_600_000 / 1000);
        // ...and the wrong prefix yields None rather than a corrupt value.
        assert_eq!(parse_ts_millis_from_name(&n, "logpouch"), None);
    }
}
