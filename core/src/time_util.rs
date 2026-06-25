//! Chrono-free UTC time helpers used by formatter, naming, journal, and writer.

pub fn utc_days_from_millis(ms: u64) -> u32 {
    (ms / 86_400_000) as u32
}

/// Howard Hinnant civil-from-days algorithm. Returns (year, month, day).
pub fn civil_from_days(days: u32) -> (i64, u32, u32) {
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

pub fn format_iso8601_millis(ms: u64) -> String {
    let days = utc_days_from_millis(ms);
    let (y, mo, d) = civil_from_days(days);
    let rem = ms % 86_400_000;
    let millis = rem % 1000;
    let secs = rem / 1000;
    let (h, mi, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{millis:03}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_since_epoch() {
        // 2026-04-16 00:00:00 UTC = 1776297600000 ms -> day 20559
        assert_eq!(utc_days_from_millis(1_776_297_600_000), 20559);
    }

    #[test]
    fn civil_date_from_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20559), (2026, 4, 16));
    }

    #[test]
    fn iso8601_with_millis_and_z() {
        // 1776297600000 ms = 2026-04-16T00:00:00.000Z
        assert_eq!(format_iso8601_millis(1_776_297_600_000), "2026-04-16T00:00:00.000Z");
        // + 19:41:12.381
        let ms = 1_776_297_600_000 + (19 * 3600 + 41 * 60 + 12) * 1000 + 381;
        assert_eq!(format_iso8601_millis(ms), "2026-04-16T19:41:12.381Z");
    }
}
