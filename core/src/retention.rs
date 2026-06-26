use crate::error::LogPouchError;
use crate::naming::{is_rotated_log, parse_ts_millis_from_name};
use std::fs;
use std::path::Path;

struct Entry {
    name: String,
    size: u64,
    ts: u64,
    is_gz: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn enforce_retention(
    dir: &Path,
    active: &str,
    prefix: &str,
    ext: &str,
    max_files: u32,
    max_total: u64,
    max_age_secs: u64,
    now_ms: u64,
) -> Result<(), LogPouchError> {
    let mut entries: Vec<Entry> = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_string();
        if name == active || !is_rotated_log(&name, prefix, ext) {
            continue;
        }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        let ts = parse_ts_millis_from_name(&name, prefix).unwrap_or(0);
        entries.push(Entry {
            is_gz: name.ends_with(".gz"),
            name,
            size,
            ts,
        });
    }
    // oldest first
    entries.sort_by_key(|e| e.ts);

    // Phase 1: age
    let cutoff = now_ms.saturating_sub(max_age_secs.saturating_mul(1000));
    entries.retain(|e| {
        if e.ts < cutoff {
            let _ = fs::remove_file(dir.join(&e.name));
            false
        } else {
            true
        }
    });

    // Phase 2: count (delete oldest beyond max_files)
    while entries.len() as u64 > u64::from(max_files) {
        let victim = entries.remove(0);
        let _ = fs::remove_file(dir.join(&victim.name));
    }

    // Phase 3: total bytes — prefer .gz, then oldest.
    // The active file is never deleted but its bytes count toward the budget.
    let active_size = fs::metadata(dir.join(active)).map(|m| m.len()).unwrap_or(0);
    let mut total: u64 = active_size.saturating_add(entries.iter().map(|e| e.size).sum::<u64>());
    while total > max_total && !entries.is_empty() {
        let idx = entries.iter().position(|e| e.is_gz).unwrap_or(0);
        let victim = entries.remove(idx);
        let _ = fs::remove_file(dir.join(&victim.name));
        total = total.saturating_sub(victim.size);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // unwrap is acceptable in test assertions
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lp_ret_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn deletes_oldest_until_under_total() {
        let d = tmp("total");
        fs::write(d.join("logpouch-2026-04-14T00-00-00-001.jsonl.gz"), vec![0u8; 1000]).unwrap();
        fs::write(d.join("logpouch-2026-04-15T00-00-00-001.jsonl"), vec![0u8; 2000]).unwrap();
        fs::write(d.join("logpouch-active.jsonl"), vec![0u8; 3000]).unwrap();
        // now = 2026-04-16, large age window, total budget 4000
        let now = 1_776_297_600_000;
        enforce_retention(&d, "logpouch-active.jsonl", "logpouch", "jsonl", 100, 4000, 365 * 86_400, now).unwrap();
        assert!(!d.join("logpouch-2026-04-14T00-00-00-001.jsonl.gz").exists(), "gz deleted first");
        assert!(d.join("logpouch-active.jsonl").exists(), "active never deleted");
    }

    #[test]
    fn deletes_files_older_than_max_age() {
        let d = tmp("age");
        fs::write(d.join("logpouch-2026-04-11T00-00-00-001.jsonl.gz"), vec![0u8; 100]).unwrap();
        fs::write(d.join("logpouch-2026-04-15T00-00-00-001.jsonl.gz"), vec![0u8; 100]).unwrap();
        fs::write(d.join("logpouch-active.jsonl"), vec![0u8; 100]).unwrap();
        let now = 1_776_297_600_000; // 2026-04-16
        // max age 3 days -> 2026-04-11 expired, 2026-04-15 retained
        enforce_retention(&d, "logpouch-active.jsonl", "logpouch", "jsonl", 100, 100_000_000, 3 * 86_400, now).unwrap();
        assert!(!d.join("logpouch-2026-04-11T00-00-00-001.jsonl.gz").exists());
        assert!(d.join("logpouch-2026-04-15T00-00-00-001.jsonl.gz").exists());
    }

    #[test]
    fn enforces_max_file_count() {
        let d = tmp("count");
        for day in 11..=15 {
            fs::write(d.join(format!("logpouch-2026-04-{day:02}T00-00-00-001.jsonl.gz")), vec![0u8; 10]).unwrap();
        }
        fs::write(d.join("logpouch-active.jsonl"), vec![0u8; 10]).unwrap();
        let now = 1_776_297_600_000;
        enforce_retention(&d, "logpouch-active.jsonl", "logpouch", "jsonl", 2, 100_000_000, 365 * 86_400, now).unwrap();
        let rotated = fs::read_dir(&d).unwrap().filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("T00-00-00")).count();
        assert_eq!(rotated, 2, "only 2 newest rotated files kept");
    }

    #[test]
    fn honors_custom_prefix_and_extension() {
        let d = tmp("customprefix");
        // custom prefix/ext rotated files; an unrelated "logpouch" file must be ignored.
        fs::write(d.join("myapp-2026-04-11T00-00-00-001.log"), vec![0u8; 10]).unwrap();
        fs::write(d.join("myapp-2026-04-12T00-00-00-001.log"), vec![0u8; 10]).unwrap();
        fs::write(d.join("myapp-2026-04-13T00-00-00-001.log"), vec![0u8; 10]).unwrap();
        fs::write(d.join("myapp-active.log"), vec![0u8; 10]).unwrap();
        let now = 1_776_297_600_000;
        enforce_retention(&d, "myapp-active.log", "myapp", "log", 1, 100_000_000, 365 * 86_400, now).unwrap();
        let rotated = fs::read_dir(&d).unwrap().filter_map(|e| e.ok())
            .filter(|e| is_rotated_log(&e.file_name().to_string_lossy(), "myapp", "log")).count();
        assert_eq!(rotated, 1, "only 1 newest custom-prefix rotated file kept");
        assert!(d.join("myapp-active.log").exists(), "active never deleted");
    }
}
