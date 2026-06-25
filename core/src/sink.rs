// Deliberate byte-slice indexing: this module slices the mmap as
// `self.mmap[journal::HEADER_SIZE..]` to hand the record region to the journal
// framing functions. The mmap is sized to `cfg.journal_size_bytes`, and
// `Config::validate()` (called in `FileSink::new`) guarantees
// `journal_size_bytes > 64 >= HEADER_SIZE`, so these slices cannot panic.
#![allow(clippy::indexing_slicing)]

//! Sinks: trait plus a journal-backed `FileSink` (mmap journal + rotation +
//! retention + gzip) and a callback-based `ConsoleSink`.

use crate::config::{Config, Format};
use crate::error::LogPouchError;
use crate::event::LogEvent;
use crate::level::Level;

pub trait Sink: Send {
    fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError>;
    fn flush(&mut self) -> Result<(), LogPouchError>;
}

use crate::formatter::{Formatter, JsonlFormatter, TextFormatter};
use crate::naming::{self, active_name, rotated_name};
use crate::time_util::utc_days_from_millis;
use crate::{journal, retention, rotation};
use memmap2::MmapMut;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

pub struct FileSink {
    cfg: Config,
    active_path: PathBuf,
    active_size: u64,
    mmap: MmapMut,
    seq: u32,
}

impl FileSink {
    pub fn new(cfg: Config) -> Result<Self, LogPouchError> {
        cfg.validate()?;
        fs::create_dir_all(&cfg.log_directory)?;
        let active_path = cfg
            .log_directory
            .join(active_name(&cfg.file_name_prefix, &cfg.file_extension));
        let active_size = fs::metadata(&active_path).map(|m| m.len()).unwrap_or(0);
        let mmap_path = cfg
            .log_directory
            .join(format!("{}.journal", cfg.file_name_prefix));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false) // preserve any existing journal for crash recovery
            .open(&mmap_path)?;
        file.set_len(cfg.journal_size_bytes as u64)?;
        // SAFETY: file is sized and owned by this sink; no other mapping aliases it.
        let mut mmap = unsafe { MmapMut::map_mut(&file)? };
        if !journal::validate_header(&mmap) {
            journal::write_header(&mut mmap);
        }
        // Seed the rotation sequence from existing rotated files on disk so a
        // same-second rotation after a restart does not overwrite a prior file
        // (silent log loss). seq = max existing seq + 1, or 1 if none.
        let mut max_seq = 0u32;
        if let Ok(rd) = fs::read_dir(&cfg.log_directory) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if naming::is_rotated_log(&name, &cfg.file_name_prefix, &cfg.file_extension) {
                    if let Some(s) = naming::parse_seq_from_name(&name) {
                        max_seq = max_seq.max(s);
                    }
                }
            }
        }
        let seq = max_seq.saturating_add(1);
        // Recover any unflushed journal records into the active file (crash recovery).
        let wo = journal::read_write_offset(&mmap);
        let mut sink = FileSink {
            cfg,
            active_path,
            active_size,
            mmap,
            seq,
        };
        if wo > 0 {
            let recs = journal::recover_records(&sink.mmap[journal::HEADER_SIZE..], wo);
            let mut f = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&sink.active_path)?;
            for (_d, payload) in recs {
                f.write_all(&payload)?;
                f.write_all(b"\n")?;
                sink.active_size += payload.len() as u64 + 1;
            }
            f.flush()?;
            let _ = f.sync_all();
            journal::set_write_offset(&mut sink.mmap, 0);
        }
        Ok(sink)
    }

    fn render(&self, ev: &LogEvent) -> String {
        let mut out = String::new();
        match self.cfg.format {
            Format::Jsonl => JsonlFormatter.format(ev, &self.cfg.platform, &mut out),
            Format::Text => TextFormatter.format(ev, &self.cfg.platform, &mut out),
        }
        out
    }

    fn rotate(&mut self, now_ms: u64) -> Result<(), LogPouchError> {
        let name = rotated_name(
            &self.cfg.file_name_prefix,
            now_ms,
            self.seq,
            &self.cfg.file_extension,
            false,
        );
        let target = self.cfg.log_directory.join(&name);
        fs::rename(&self.active_path, &target)
            .map_err(|e| LogPouchError::RotationFailed(e.to_string()))?;
        self.seq += 1;
        self.active_size = 0;
        if self.cfg.compression_enabled {
            compress(&target)?;
        }
        retention::enforce_retention(
            &self.cfg.log_directory,
            &active_name(&self.cfg.file_name_prefix, &self.cfg.file_extension),
            &self.cfg.file_name_prefix,
            &self.cfg.file_extension,
            self.cfg.max_files,
            self.cfg.max_total_size_bytes,
            self.cfg.max_file_age_secs,
            now_ms,
        )?;
        Ok(())
    }
}

impl Sink for FileSink {
    fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError> {
        let line = self.render(ev);
        let bytes = line.as_bytes();
        if rotation::should_rotate(
            self.active_size,
            bytes.len() as u64,
            self.cfg.max_file_size_bytes,
        ) {
            self.flush()?;
            self.rotate(ev.ts_millis)?;
        }
        let day = utc_days_from_millis(ev.ts_millis);
        let off = journal::read_write_offset(&self.mmap) as usize;
        let need = bytes.len() + journal::RECORD_OVERHEAD;
        let region = self.cfg.journal_size_bytes - journal::HEADER_SIZE;
        if off + need > region {
            self.flush()?;
        }
        // Guard against a single record larger than the whole journal region:
        // appending it would write past the region slice and panic, which would
        // crash the host app (violates FR-THR-3). Truncate to fit, mirroring the
        // cm-logger reference `[TRUNCATED]` behavior.
        const TRUNCATED_MARKER: &[u8] = b"[TRUNCATED]";
        let max_payload = region.saturating_sub(journal::RECORD_OVERHEAD);
        let truncated: Vec<u8>;
        let payload: &[u8] = if bytes.len() > max_payload {
            if max_payload <= TRUNCATED_MARKER.len() {
                // Cannot fit even the marker: drop this record rather than panic.
                return Ok(());
            }
            let keep = max_payload - TRUNCATED_MARKER.len();
            // Walk back to a UTF-8 char boundary so we never split a multibyte char.
            let mut cut = keep.min(line.len());
            while cut > 0 && !line.is_char_boundary(cut) {
                cut -= 1;
            }
            let mut buf = Vec::with_capacity(cut + TRUNCATED_MARKER.len());
            buf.extend_from_slice(&line.as_bytes()[..cut]);
            buf.extend_from_slice(TRUNCATED_MARKER);
            truncated = buf;
            &truncated
        } else {
            bytes
        };
        let off = journal::read_write_offset(&self.mmap) as usize;
        let written =
            journal::append_record(&mut self.mmap[journal::HEADER_SIZE..], off, day, payload);
        journal::set_write_offset(&mut self.mmap, (off + written) as u64);
        if ev.level >= Level::Error {
            self.flush()?;
        } // FR-DUR-3 expedited flush
        Ok(())
    }

    fn flush(&mut self) -> Result<(), LogPouchError> {
        let wo = journal::read_write_offset(&self.mmap);
        if wo == 0 {
            return Ok(());
        }
        let recs = journal::recover_records(&self.mmap[journal::HEADER_SIZE..], wo);
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.active_path)?;
        for (_d, payload) in recs {
            f.write_all(&payload)?;
            f.write_all(b"\n")?;
            self.active_size += payload.len() as u64 + 1;
        }
        f.flush()?;
        let _ = f.sync_all();
        journal::set_write_offset(&mut self.mmap, 0);
        let _ = self.mmap.flush();
        Ok(())
    }
}

fn compress(path: &std::path::Path) -> Result<(), LogPouchError> {
    use flate2::{write::GzEncoder, Compression};
    let data = fs::read(path)?;
    let gz = path.with_extension(format!(
        "{}.gz",
        path.extension().and_then(|e| e.to_str()).unwrap_or("jsonl")
    ));
    let f = fs::File::create(&gz)?;
    let mut enc = GzEncoder::new(f, Compression::default());
    enc.write_all(&data)?;
    enc.finish()?;
    fs::remove_file(path)?;
    Ok(())
}

/// Callback invoked by `ConsoleSink` for each event: `(level, tag, message)`.
pub type ConsoleCallback = Box<dyn Fn(Level, &str, &str) + Send>;

pub struct ConsoleSink {
    cb: ConsoleCallback,
}
impl ConsoleSink {
    pub fn new(cb: ConsoleCallback) -> Self {
        ConsoleSink { cb }
    }
}
impl Sink for ConsoleSink {
    fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError> {
        (self.cb)(ev.level, &ev.tag, &ev.message);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), LogPouchError> {
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::fs;

    fn cfg(name: &str) -> Config {
        let d = std::env::temp_dir().join(format!("lp_sink_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let mut c = Config::release_default(d);
        c.minimum_level = Level::Trace;
        c
    }

    #[test]
    fn jsonl_platform_reflects_config() {
        let mut c = cfg("platform");
        c.platform = "ios".into();
        let dir = c.log_directory.clone();
        let mut s = FileSink::new(c).unwrap();
        s.write(&LogEvent::new(1_776_297_600_000, Level::Info, "T", "hi", "S")).unwrap();
        s.flush().unwrap();
        let active = fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
        assert!(active.contains("\"platform\":\"ios\""), "expected configured platform: {active}");
    }

    #[test]
    fn writes_jsonl_line_to_active_file() {
        let c = cfg("write");
        let dir = c.log_directory.clone();
        let mut s = FileSink::new(c).unwrap();
        s.write(&LogEvent::new(
            1_776_297_600_000,
            Level::Info,
            "T",
            "hello",
            "S",
        ))
        .unwrap();
        s.flush().unwrap();
        let active = fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
        assert!(active.contains("\"message\":\"hello\""));
        assert!(active.ends_with('\n'));
    }

    #[test]
    fn oversize_record_is_truncated_not_panicked() {
        let mut c = cfg("oversize");
        c.journal_size_bytes = 128; // tiny; validate() requires > 64
        c.minimum_level = Level::Trace;
        c.compression_enabled = false;
        let dir = c.log_directory.clone();
        let mut s = FileSink::new(c).unwrap();
        let long = "x".repeat(500);
        s.write(&LogEvent::new(
            1_776_297_600_000,
            Level::Info,
            "T",
            &long,
            "S",
        ))
        .unwrap();
        s.flush().unwrap();
        let content = fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
        assert!(
            content.contains("[TRUNCATED]"),
            "expected truncated marker, got: {content}"
        );
    }

    fn rotated_names(dir: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| crate::naming::is_rotated_log(n, "logpouch", "jsonl"))
            .collect();
        v.sort();
        v
    }

    // Write `n` uniquely-tagged records (each large enough that the next write
    // trips `should_rotate`), flushing after each, then drain the trailing
    // active leftover into a final rotation so every record lands in a rotated
    // file. Each rotated file therefore holds unique content.
    fn rotate_unique(s: &mut FileSink, ts: u64, tag: &str, n: usize) {
        for i in 0..=n {
            let msg = format!("{tag}-record-{i:04}-padding-xxxxxxxxxxxx");
            s.write(&LogEvent::new(ts, Level::Info, "T", &msg, "S")).unwrap();
            s.flush().unwrap();
        }
    }

    #[test]
    fn seq_survives_restart_no_collision() {
        let mut c = cfg("seqrestart");
        c.max_file_size_bytes = 100; // tiny -> a rendered line (>100B) trips rotation
        c.compression_enabled = false;
        let dir = c.log_directory.clone();
        let ts = 1_776_297_600_000u64; // FIXED timestamp -> same-second rotated name

        // First session: produce several uniquely-tagged rotated files.
        {
            let mut s = FileSink::new(c.clone()).unwrap();
            rotate_unique(&mut s, ts, "sessionONE", 3);
        }
        let after_first = rotated_names(&dir);
        assert!(after_first.len() >= 2, "first session should rotate at least twice: {after_first:?}");
        // Capture content of each first-session rotated file to detect overwrite.
        let first_contents: Vec<(String, Vec<u8>)> = after_first
            .iter()
            .map(|n| (n.clone(), fs::read(dir.join(n)).unwrap()))
            .collect();

        // Restart: NEW sink on same dir, produce more rotations with the SAME ts.
        // With a hardcoded seq=1 the same-second names would be re-used,
        // silently overwriting the first session's rotated files.
        {
            let mut s = FileSink::new(c).unwrap();
            rotate_unique(&mut s, ts, "sessionTWO", 3);
        }
        // Every first-session rotated file must still exist with identical bytes.
        for (name, bytes) in &first_contents {
            assert!(dir.join(name).exists(), "rotated file {name} disappeared on restart");
            let now = fs::read(dir.join(name)).unwrap();
            assert_eq!(&now, bytes, "rotated file {name} was overwritten on restart");
        }
        let after_second = rotated_names(&dir);
        assert!(
            after_second.len() > after_first.len(),
            "restart should add new rotated file(s): before {after_first:?}, after {after_second:?}"
        );
    }

    #[test]
    fn rotates_when_active_exceeds_max() {
        let mut c = cfg("rotate");
        c.max_file_size_bytes = 300; // tiny
        c.compression_enabled = false;
        let dir = c.log_directory.clone();
        let mut s = FileSink::new(c).unwrap();
        for i in 0..20 {
            s.write(&LogEvent::new(
                1_776_297_600_000 + i * 1000,
                Level::Info,
                "T",
                "padding-message",
                "S",
            ))
            .unwrap();
            s.flush().unwrap();
        }
        let rotated = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("T"))
            .count();
        assert!(rotated >= 1, "expected at least one rotated file");
    }
}
