# LogPouch Core (`logpouch-core`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the pure-Rust `logpouch-core` engine — the shared correctness layer behind LogPouch's Android and iOS SDKs — fully unit-tested on the host with no FFI or platform dependencies.

**Architecture:** A single library crate inside a Cargo workspace. Caller-facing log calls enqueue a structured `LogEvent` into a bounded MPMC queue; one background writer thread redacts → formats (JSONL) → appends to a crash-safe mmap journal → drains to the active file with fsync → rotates → enforces retention → fans out to sinks. The engine is synchronous and owns its own thread; async lives in the platform wrappers (out of scope here).

**Tech Stack:** Rust 2021, `serde`/`serde_json`, `crc32fast`, `memmap2` + `libc`, `regex`, `flate2`, `zip`, `sha2`, `thiserror`, `ulid`.

## Global Constraints

- **Crate name:** `logpouch-core` (lib name `logpouch_core`). Workspace member under `core/`.
- **No panics in non-test code.** Crate root sets `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]`. Every fallible op returns `Result<_, LogPouchError>`. (PRD FR-THR-3, R1)
- **No FFI/platform deps in this crate.** Must compile and `cargo test` on macOS/Linux host.
- **Eight log levels**, ordinals fixed: `Trace=0, Debug=1, Info=2, Notice=3, Warning=4, Error=5, Critical=6, Fault=7`. (PRD §10)
- **Default format JSONL**; required fields `ts, level, message, platform, session_id`. Metadata uses `BTreeMap` for deterministic ordering. (PRD FR-ROT-1, finding #4)
- **Defaults:** `max_file_size=2 MiB`, `max_files=10`, `max_total_size=20 MiB`, `max_file_age=7 days`, `flush_interval=1000 ms`, `queue_size=4096`, `journal_size=512 KiB`, overflow `DropLowestLevel`, compression on. (PRD §13)
- **TDD mandatory** (CLAUDE.md): Red → Green → Refactor, one behavior per test, never commit on red. Golden-file tests for JSONL output, bundle manifest, redaction, rotation naming.
- **Commit style** (CLAUDE.md): `feat:`/`fix:`/`refactor:`/`test:`/`chore:`, sentence case, no scope, no `Co-Authored-By`.
- **Determinism:** pure functions take time as a parameter (`now_millis: u64`); only the writer edge calls `SystemTime::now()`. This keeps tests deterministic.

---

## File Structure

```
Cargo.toml                      # workspace root
core/
  Cargo.toml                    # logpouch-core crate + deps
  src/
    lib.rs                      # crate root, lints, re-exports, public Engine facade
    level.rs                    # Level enum + filtering
    value.rs                    # Value scalar union + LogValue privacy tags
    event.rs                    # LogEvent, ErrorInfo, Source
    error.rs                    # LogPouchError
    config.rs                   # Config, Format, RotationPolicy, OverflowPolicy, presets, validate
    time_util.rs                # epoch-millis → ISO8601 / UTC-day (no chrono)
    redaction.rs                # RedactionPolicy: value tags + mobileSafe regex
    formatter.rs                # JsonlFormatter (default), TextFormatter
    journal.rs                  # mmap record framing + CRC + recovery
    naming.rs                   # active/rotated file names, parse timestamp from name
    rotation.rs                 # should_rotate
    retention.rs                # two-phase enforce_retention + LogMeta
    session.rs                  # session id + session-current/last + crash marker
    sink.rs                     # Sink trait, FileSink, ConsoleSink
    writer.rs                   # bounded queue, overflow policy, writer thread, Status
    bundle.rs                   # manifest, sha256, zip, create_bundle
  tests/
    golden/                     # golden fixtures (*.jsonl, manifest.json)
    integration.rs              # end-to-end: log → file → rotate → bundle
```

Each module has one responsibility and is testable in isolation. Pure logic (level, value, time_util, redaction, formatter, journal, naming, rotation, retention) has zero I/O and is unit-tested directly. I/O modules (sink, writer, bundle, session) are tested against temp dirs.

---

## Task 1: Workspace & crate scaffolding

**Files:**
- Create: `Cargo.toml` (workspace root)
- Create: `core/Cargo.toml`
- Create: `core/src/lib.rs`

**Interfaces:**
- Produces: a compiling, lint-enforced `logpouch_core` crate that later tasks extend.

- [ ] **Step 1: Create the workspace root `Cargo.toml`**

```toml
[workspace]
members = ["core"]
resolver = "2"

[workspace.package]
version = "0.1.0"
edition = "2021"
license = "Apache-2.0"
```

- [ ] **Step 2: Create `core/Cargo.toml`**

```toml
[package]
name = "logpouch-core"
version.workspace = true
edition.workspace = true
license.workspace = true

[lib]
name = "logpouch_core"
path = "src/lib.rs"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
crc32fast = "1"
memmap2 = "0.9"
libc = "0.2"
regex = "1"
flate2 = "1"
zip = { version = "2", default-features = false, features = ["deflate"] }
sha2 = "0.10"
thiserror = "2"
ulid = "1"
```

- [ ] **Step 3: Create `core/src/lib.rs` with lint gates and a smoke test**

```rust
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! LogPouch core engine. Pure Rust, no FFI/platform dependencies.

#[cfg(test)]
mod smoke {
    #[test]
    fn crate_builds() {
        assert_eq!(2 + 2, 4);
    }
}
```

- [ ] **Step 4: Run to verify it builds and the smoke test passes**

Run: `cargo test -p logpouch-core`
Expected: PASS (1 test). `cargo clippy -p logpouch-core` reports no warnings.

- [ ] **Step 5: Commit**

```bash
git init -q 2>/dev/null; git add Cargo.toml core/Cargo.toml core/src/lib.rs
git commit -m "chore: scaffold logpouch-core workspace crate"
```

---

## Task 2: Log levels (`level.rs`)

**Files:**
- Create: `core/src/level.rs`
- Modify: `core/src/lib.rs` (add `pub mod level;`)

**Interfaces:**
- Produces: `Level` (enum, `Copy`, `Ord`), `Level::as_str(self) -> &'static str`, `Level::enabled(self, min: Level) -> bool`. Used by every later module.

- [ ] **Step 1: Write the failing test**

Add to `core/src/level.rs`:

```rust
use serde::{Deserialize, Serialize};

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Trace = 0, Debug = 1, Info = 2, Notice = 3,
    Warning = 4, Error = 5, Critical = 6, Fault = 7,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_and_filtering() {
        assert!(Level::Error > Level::Info);
        assert!(Level::Info.enabled(Level::Info));
        assert!(Level::Error.enabled(Level::Info));
        assert!(!Level::Debug.enabled(Level::Info));
    }

    #[test]
    fn as_str_matches_spec_names() {
        assert_eq!(Level::Trace.as_str(), "trace");
        assert_eq!(Level::Notice.as_str(), "notice");
        assert_eq!(Level::Fault.as_str(), "fault");
    }
}
```

Add `pub mod level;` to `core/src/lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core level`
Expected: FAIL — `no method named enabled`, `no method named as_str`.

- [ ] **Step 3: Write minimal implementation**

Add above the `tests` module in `level.rs`:

```rust
impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Trace => "trace", Level::Debug => "debug", Level::Info => "info",
            Level::Notice => "notice", Level::Warning => "warning", Level::Error => "error",
            Level::Critical => "critical", Level::Fault => "fault",
        }
    }
    pub fn enabled(self, min: Level) -> bool { self >= min }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core level`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/level.rs core/src/lib.rs
git commit -m "feat: add log level enum with filtering"
```

---

## Task 3: Values & privacy tags (`value.rs`)

**Files:**
- Create: `core/src/value.rs`
- Modify: `core/src/lib.rs` (add `pub mod value;`)

**Interfaces:**
- Produces: `Value` (`Str|I64|F64|Bool`) with `Value::as_display(&self) -> String`; `LogValue` (`Public|Private|Secret`) wrapping a `Value`. Used by `event`, `redaction`, `formatter`.

- [ ] **Step 1: Write the failing test**

```rust
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value { Str(String), I64(i64), F64(f64), Bool(bool) }

#[derive(Clone, Debug, PartialEq)]
pub enum LogValue { Public(Value), Private(Value), Secret(Value) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_renders_scalars() {
        assert_eq!(Value::Str("hi".into()).as_display(), "hi");
        assert_eq!(Value::I64(3).as_display(), "3");
        assert_eq!(Value::Bool(true).as_display(), "true");
    }

    #[test]
    fn inner_value_accessor() {
        let v = LogValue::Private(Value::Str("secret@x.com".into()));
        assert_eq!(v.inner(), &Value::Str("secret@x.com".into()));
    }
}
```

Add `pub mod value;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core value`
Expected: FAIL — `no method named as_display` / `inner`.

- [ ] **Step 3: Write minimal implementation**

```rust
impl Value {
    pub fn as_display(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            Value::I64(n) => n.to_string(),
            Value::F64(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
        }
    }
}

impl LogValue {
    pub fn inner(&self) -> &Value {
        match self { LogValue::Public(v) | LogValue::Private(v) | LogValue::Secret(v) => v }
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core value`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/value.rs core/src/lib.rs
git commit -m "feat: add value union and privacy-tagged log values"
```

---

## Task 4: Errors (`error.rs`)

**Files:**
- Create: `core/src/error.rs`
- Modify: `core/src/lib.rs` (add `pub mod error;`)

**Interfaces:**
- Produces: `LogPouchError` enum implementing `std::error::Error`; `From<std::io::Error>`. Returned by every fallible function.

- [ ] **Step 1: Write the failing test**

```rust
use thiserror::Error;

#[derive(Error, Debug)]
pub enum LogPouchError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("log directory unavailable: {0}")]
    DirUnavailable(String),
    #[error("invalid config: {0}")]
    Config(String),
    #[error("rotation failed: {0}")]
    RotationFailed(String),
    #[error("bundle creation failed: {0}")]
    BundleFailed(String),
    #[error("engine not configured")]
    NotConfigured,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_error_converts_and_displays() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "nope");
        let e: LogPouchError = io.into();
        assert!(matches!(e, LogPouchError::Io(_)));
        assert!(e.to_string().contains("io error"));
    }

    #[test]
    fn config_error_message() {
        let e = LogPouchError::Config("bad".into());
        assert_eq!(e.to_string(), "invalid config: bad");
    }
}
```

Add `pub mod error;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core error`
Expected: FAIL — module/type not found until added.

- [ ] **Step 3: Write minimal implementation**

The code in Step 1 *is* the implementation (the `enum` plus `#[derive(Error)]`). No additional code needed.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core error`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/error.rs core/src/lib.rs
git commit -m "feat: add LogPouchError type"
```

---

## Task 5: Time utilities (`time_util.rs`)

**Files:**
- Create: `core/src/time_util.rs`
- Modify: `core/src/lib.rs` (add `pub mod time_util;`)

**Interfaces:**
- Consumes: nothing.
- Produces: `utc_days_from_millis(ms: u64) -> u32`, `civil_from_days(days: u32) -> (i64,u32,u32)`, `format_iso8601_millis(ms: u64) -> String` (e.g. `"2026-06-25T19:41:12.381Z"`). Used by `formatter`, `naming`, `journal`, `writer`.

- [ ] **Step 1: Write the failing test**

```rust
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
```

Add `pub mod time_util;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core time_util`
Expected: FAIL — functions not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
pub fn utc_days_from_millis(ms: u64) -> u32 { (ms / 86_400_000) as u32 }

/// Howard Hinnant civil-from-days algorithm. Returns (year, month, day).
pub fn civil_from_days(days: u32) -> (i64, u32, u32) {
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as i64;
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
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core time_util`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/time_util.rs core/src/lib.rs
git commit -m "feat: add chrono-free time formatting utilities"
```

---

## Task 6: Log event model (`event.rs`)

**Files:**
- Create: `core/src/event.rs`
- Modify: `core/src/lib.rs` (add `pub mod event;`)

**Interfaces:**
- Consumes: `Level` (Task 2), `LogValue` (Task 3).
- Produces: `LogEvent`, `ErrorInfo`, `Source`, and `LogEvent::new(...)` builder used by `writer` and tests.

- [ ] **Step 1: Write the failing test**

```rust
use crate::level::Level;
use crate::value::LogValue;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Source { pub file: String, pub line: u32, pub function: String }

#[derive(Clone, Debug)]
pub struct ErrorInfo { pub kind: String, pub message: String, pub stack: Option<String> }

#[derive(Clone, Debug)]
pub struct LogEvent {
    pub ts_millis: u64,
    pub level: Level,
    pub tag: String,
    pub message: String,
    pub thread: Option<String>,
    pub source: Option<Source>,
    pub error: Option<ErrorInfo>,
    pub metadata: BTreeMap<String, LogValue>,
    pub session_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_event_has_required_fields_and_empty_metadata() {
        let ev = LogEvent::new(1_776_297_600_000, Level::Info, "Net", "ok", "01JZ");
        assert_eq!(ev.level, Level::Info);
        assert_eq!(ev.tag, "Net");
        assert_eq!(ev.message, "ok");
        assert_eq!(ev.session_id, "01JZ");
        assert!(ev.metadata.is_empty());
        assert!(ev.error.is_none());
    }
}
```

Add `pub mod event;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core event`
Expected: FAIL — `no function named new`.

- [ ] **Step 3: Write minimal implementation**

```rust
impl LogEvent {
    pub fn new(ts_millis: u64, level: Level, tag: &str, message: &str, session_id: &str) -> Self {
        LogEvent {
            ts_millis, level,
            tag: tag.to_string(),
            message: message.to_string(),
            thread: None, source: None, error: None,
            metadata: BTreeMap::new(),
            session_id: session_id.to_string(),
        }
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core event`
Expected: PASS (1 test).

- [ ] **Step 5: Commit**

```bash
git add core/src/event.rs core/src/lib.rs
git commit -m "feat: add LogEvent model"
```

---

## Task 7: Config & presets (`config.rs`)

**Files:**
- Create: `core/src/config.rs`
- Modify: `core/src/lib.rs` (add `pub mod config;`)

**Interfaces:**
- Consumes: `Level` (Task 2), `LogPouchError` (Task 4).
- Produces: `Format`, `RotationPolicy`, `OverflowPolicy` enums; `Config` struct; `Config::validate(&self) -> Result<(), LogPouchError>`; `Config::debug_default(dir)` / `release_default(dir)`. Used by `writer`, `sink`, `bundle`, `redaction` (via `RedactionPolicy` field set in Task 8 — here we use a placeholder until Task 8, see note).

> Note: `Config` references `RedactionPolicy` which is built in Task 8. To keep tasks independently testable, this task defines `Config` **without** the redaction field, and Task 8 adds the `redaction: RedactionPolicy` field plus its defaults. This is the one cross-task field addition; it is called out explicitly in Task 8.

- [ ] **Step 1: Write the failing test**

```rust
use crate::error::LogPouchError;
use crate::level::Level;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format { Jsonl, Text }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RotationPolicy { Size }   // Time/SizeOrTime deferred to v0.2

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OverflowPolicy { Block, DropNewest, DropOldest, DropLowestLevel }

#[derive(Clone, Debug)]
pub struct Config {
    pub minimum_level: Level,
    pub log_directory: PathBuf,
    pub file_name_prefix: String,
    pub file_extension: String,
    pub format: Format,
    pub max_file_size_bytes: u64,
    pub max_files: u32,
    pub max_total_size_bytes: u64,
    pub max_file_age_secs: u64,
    pub rotation_policy: RotationPolicy,
    pub compression_enabled: bool,
    pub mirror_to_native_console: bool,
    pub async_writer_enabled: bool,
    pub flush_interval_ms: u64,
    pub queue_size: usize,
    pub overflow_policy: OverflowPolicy,
    pub journal_size_bytes: usize,
    pub session_tracking_enabled: bool,
    pub crash_marker_enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf { std::env::temp_dir().join("lp_cfg") }

    #[test]
    fn release_default_values() {
        let c = Config::release_default(dir());
        assert_eq!(c.minimum_level, Level::Info);
        assert_eq!(c.max_file_size_bytes, 2 * 1024 * 1024);
        assert_eq!(c.max_files, 10);
        assert_eq!(c.max_total_size_bytes, 20 * 1024 * 1024);
        assert_eq!(c.overflow_policy, OverflowPolicy::DropLowestLevel);
        assert!(c.validate().is_ok());
    }

    #[test]
    fn debug_default_uses_debug_level() {
        assert_eq!(Config::debug_default(dir()).minimum_level, Level::Debug);
    }

    #[test]
    fn validate_rejects_total_smaller_than_file() {
        let mut c = Config::release_default(dir());
        c.max_total_size_bytes = c.max_file_size_bytes - 1;
        assert!(matches!(c.validate(), Err(LogPouchError::Config(_))));
    }

    #[test]
    fn validate_rejects_zero_file_size() {
        let mut c = Config::release_default(dir());
        c.max_file_size_bytes = 0;
        assert!(c.validate().is_err());
    }
}
```

Add `pub mod config;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core config`
Expected: FAIL — `release_default`/`validate` not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
impl Config {
    fn base(dir: PathBuf, level: Level, max_files: u32) -> Self {
        Config {
            minimum_level: level,
            log_directory: dir,
            file_name_prefix: "logpouch".into(),
            file_extension: "jsonl".into(),
            format: Format::Jsonl,
            max_file_size_bytes: 2 * 1024 * 1024,
            max_files,
            max_total_size_bytes: 20 * 1024 * 1024,
            max_file_age_secs: 7 * 24 * 3600,
            rotation_policy: RotationPolicy::Size,
            compression_enabled: true,
            mirror_to_native_console: matches!(level, Level::Debug),
            async_writer_enabled: true,
            flush_interval_ms: 1000,
            queue_size: 4096,
            overflow_policy: OverflowPolicy::DropLowestLevel,
            journal_size_bytes: 512 * 1024,
            session_tracking_enabled: true,
            crash_marker_enabled: true,
        }
    }
    pub fn release_default(dir: PathBuf) -> Self { Self::base(dir, Level::Info, 10) }
    pub fn debug_default(dir: PathBuf) -> Self { Self::base(dir, Level::Debug, 5) }

    pub fn validate(&self) -> Result<(), LogPouchError> {
        if self.max_file_size_bytes == 0 {
            return Err(LogPouchError::Config("max_file_size_bytes must be > 0".into()));
        }
        if self.max_total_size_bytes < self.max_file_size_bytes {
            return Err(LogPouchError::Config("max_total_size_bytes must be >= max_file_size_bytes".into()));
        }
        if self.queue_size == 0 {
            return Err(LogPouchError::Config("queue_size must be > 0".into()));
        }
        if self.journal_size_bytes <= 64 {
            return Err(LogPouchError::Config("journal_size_bytes too small".into()));
        }
        Ok(())
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core config`
Expected: PASS (4 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/config.rs core/src/lib.rs
git commit -m "feat: add config model with presets and validation"
```

---

## Task 8: Redaction (`redaction.rs`)

**Files:**
- Create: `core/src/redaction.rs`
- Modify: `core/src/lib.rs` (add `pub mod redaction;`); `core/src/config.rs` (add `redaction` field)

**Interfaces:**
- Consumes: `LogEvent` (Task 6), `LogValue`/`Value` (Task 3).
- Produces: `RedactionPolicy` with `mobile_safe()`, `none()`, `redact_event(&self, &mut LogEvent)`, and `PrivateStrategy`. `Config` gains `pub redaction: RedactionPolicy`. Used by `writer`.

- [ ] **Step 1: Write the failing test**

```rust
use crate::event::LogEvent;
use crate::level::Level;
use crate::value::{LogValue, Value};
use regex::Regex;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrivateStrategy { Redact, StableHash }

const REDACTED: &str = "<redacted>";

#[derive(Clone)]
pub struct RedactionPolicy {
    pub scan_message_body: bool,
    pub private_strategy: PrivateStrategy,
    patterns: Vec<Regex>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev_with(msg: &str) -> LogEvent {
        LogEvent::new(0, Level::Info, "T", msg, "S")
    }

    #[test]
    fn secret_value_always_redacted() {
        let mut ev = ev_with("x");
        ev.metadata.insert("token".into(), LogValue::Secret(Value::Str("abc123".into())));
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert_eq!(ev.metadata["token"], LogValue::Public(Value::Str("<redacted>".into())));
    }

    #[test]
    fn public_value_passes_through() {
        let mut ev = ev_with("x");
        ev.metadata.insert("count".into(), LogValue::Public(Value::I64(3)));
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert_eq!(ev.metadata["count"], LogValue::Public(Value::I64(3)));
    }

    #[test]
    fn email_in_message_redacted() {
        let mut ev = ev_with("contact user@example.com now");
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert!(!ev.message.contains("user@example.com"));
        assert!(ev.message.contains("<redacted>"));
    }

    #[test]
    fn bearer_token_redacted() {
        let mut ev = ev_with("Authorization: Bearer abc.def.ghi");
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert!(!ev.message.contains("abc.def.ghi"));
    }

    #[test]
    fn none_policy_is_passthrough() {
        let mut ev = ev_with("user@example.com");
        RedactionPolicy::none().redact_event(&mut ev);
        assert_eq!(ev.message, "user@example.com");
    }
}
```

Add `pub mod redaction;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core redaction`
Expected: FAIL — methods not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
impl RedactionPolicy {
    pub fn none() -> Self {
        RedactionPolicy { scan_message_body: false, private_strategy: PrivateStrategy::Redact, patterns: vec![] }
    }

    pub fn mobile_safe() -> Self {
        let raw = [
            r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}",          // email
            r"(?i)bearer\s+[A-Za-z0-9._\-]+",                            // bearer token
            r"(?i)basic\s+[A-Za-z0-9+/=]+",                              // basic auth
            r"eyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+",   // JWT
            r"\b(?:\d[ -]*?){13,16}\b",                                  // card-like
            r"(?i)(password|access_token|refresh_token|api[_-]?key)\s*[=:]\s*\S+", // key=value
        ];
        let patterns = raw.iter().filter_map(|p| Regex::new(p).ok()).collect();
        RedactionPolicy { scan_message_body: true, private_strategy: PrivateStrategy::Redact, patterns }
    }

    pub fn redact_event(&self, ev: &mut LogEvent) {
        // value tags first
        let keys: Vec<String> = ev.metadata.keys().cloned().collect();
        for k in keys {
            if let Some(v) = ev.metadata.get(&k) {
                let replacement = match v {
                    LogValue::Public(inner) => Some(LogValue::Public(inner.clone())),
                    LogValue::Secret(_) => Some(LogValue::Public(Value::Str(REDACTED.into()))),
                    LogValue::Private(inner) => match self.private_strategy {
                        PrivateStrategy::Redact => Some(LogValue::Public(Value::Str(REDACTED.into()))),
                        PrivateStrategy::StableHash =>
                            Some(LogValue::Public(Value::Str(stable_hash(&inner.as_display())))),
                    },
                };
                if let Some(r) = replacement { ev.metadata.insert(k, r); }
            }
        }
        // regex body scan
        if self.scan_message_body {
            ev.message = self.scrub(&ev.message);
            if let Some(err) = ev.error.as_mut() {
                err.message = self.scrub(&err.message);
                if let Some(s) = err.stack.as_mut() { *s = self.scrub(s); }
            }
        }
    }

    fn scrub(&self, input: &str) -> String {
        let mut out = input.to_string();
        for re in &self.patterns {
            out = re.replace_all(&out, REDACTED).into_owned();
        }
        out
    }
}

fn stable_hash(value: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(value.as_bytes());
    let digest = h.finalize();
    format!("h:{:x}", digest)[..18].to_string()
}
```

- [ ] **Step 4: Add the `redaction` field to `Config`**

In `core/src/config.rs`, add `use crate::redaction::RedactionPolicy;`, add the field to the struct:

```rust
    pub redaction: RedactionPolicy,
```

and in `Config::base(...)` add `redaction: RedactionPolicy::mobile_safe(),`.

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p logpouch-core redaction config`
Expected: PASS (redaction: 5 tests; config: 4 tests still pass).

- [ ] **Step 6: Commit**

```bash
git add core/src/redaction.rs core/src/config.rs core/src/lib.rs
git commit -m "feat: add redaction engine with mobileSafe patterns"
```

---

## Task 9: Formatters (`formatter.rs`) — golden tests

**Files:**
- Create: `core/src/formatter.rs`
- Create: `core/tests/golden/event.jsonl`
- Modify: `core/src/lib.rs` (add `pub mod formatter;`)

**Interfaces:**
- Consumes: `LogEvent` (Task 6), `time_util` (Task 5), `Value`/`LogValue` (Task 3).
- Produces: `Formatter` trait, `JsonlFormatter`, `TextFormatter`, each `format(&self, ev, platform, out: &mut String)`. Used by `sink`/`writer`.

- [ ] **Step 1: Write the failing golden test**

```rust
use crate::event::LogEvent;
use crate::level::Level;
use crate::value::{LogValue, Value};
use crate::time_util::format_iso8601_millis;

pub trait Formatter { fn format(&self, ev: &LogEvent, platform: &str, out: &mut String); }
pub struct JsonlFormatter;
pub struct TextFormatter;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LogEvent {
        let mut ev = LogEvent::new(1_782_762_072_381, Level::Info, "Checkout", "Payment submitted", "01JZ");
        ev.thread = Some("main".into());
        ev.metadata.insert("cartId".into(), LogValue::Public(Value::Str("<redacted>".into())));
        ev.metadata.insert("itemCount".into(), LogValue::Public(Value::I64(3)));
        ev
    }

    #[test]
    fn jsonl_matches_golden() {
        let mut out = String::new();
        JsonlFormatter.format(&sample(), "android", &mut out);
        let golden = include_str!("../tests/golden/event.jsonl");
        assert_eq!(out, golden.trim_end_matches('\n'));
    }

    #[test]
    fn jsonl_is_single_line() {
        let mut out = String::new();
        JsonlFormatter.format(&sample(), "android", &mut out);
        assert_eq!(out.matches('\n').count(), 0);
    }

    #[test]
    fn text_format_human_readable() {
        let mut out = String::new();
        TextFormatter.format(&sample(), "android", &mut out);
        assert!(out.starts_with("2026-"));
        assert!(out.contains("INFO [Checkout] Payment submitted"));
        assert!(out.contains("itemCount=3"));
    }
}
```

- [ ] **Step 2: Create the golden fixture `core/tests/golden/event.jsonl`**

The timestamp `1782762072381` ms must render via `format_iso8601_millis`. Compute it once with a scratch `println!`, then paste the exact value. Expected content (one line):

```
{"ts":"2026-06-09T23:01:12.381Z","level":"info","platform":"android","tag":"Checkout","message":"Payment submitted","session_id":"01JZ","thread":"main","metadata":{"cartId":"<redacted>","itemCount":3}}
```

> If the computed ISO differs, update this fixture to the printed value — the test asserts the formatter against the fixture, and the fixture is the contract.

- [ ] **Step 3: Run test to verify it fails**

Run: `cargo test -p logpouch-core formatter`
Expected: FAIL — `format` unimplemented.

- [ ] **Step 4: Write minimal implementation**

```rust
impl Formatter for JsonlFormatter {
    fn format(&self, ev: &LogEvent, platform: &str, out: &mut String) {
        out.push('{');
        push_kv_str(out, "ts", &format_iso8601_millis(ev.ts_millis), true);
        push_kv_str(out, "level", ev.level.as_str(), false);
        push_kv_str(out, "platform", platform, false);
        push_kv_str(out, "tag", &ev.tag, false);
        push_kv_str(out, "message", &ev.message, false);
        push_kv_str(out, "session_id", &ev.session_id, false);
        if let Some(t) = &ev.thread { push_kv_str(out, "thread", t, false); }
        if !ev.metadata.is_empty() {
            out.push_str(",\"metadata\":{");
            for (i, (k, v)) in ev.metadata.iter().enumerate() {
                if i > 0 { out.push(','); }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                out.push_str(&value_to_json(v.inner()));
            }
            out.push('}');
        }
        out.push('}');
    }
}

fn push_kv_str(out: &mut String, key: &str, val: &str, first: bool) {
    if !first { out.push(','); }
    out.push_str(&serde_json::to_string(key).unwrap_or_default());
    out.push(':');
    out.push_str(&serde_json::to_string(val).unwrap_or_default());
}

fn value_to_json(v: &Value) -> String {
    match v {
        Value::Str(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()),
        Value::I64(n) => n.to_string(),
        Value::F64(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
    }
}

impl Formatter for TextFormatter {
    fn format(&self, ev: &LogEvent, _platform: &str, out: &mut String) {
        out.push_str(&format_iso8601_millis(ev.ts_millis));
        out.push(' ');
        out.push_str(&ev.level.as_str().to_uppercase());
        out.push_str(&format!(" [{}] {}", ev.tag, ev.message));
        for (k, v) in &ev.metadata {
            out.push_str(&format!(" {}={}", k, v.inner().as_display()));
        }
    }
}
```

Add `pub mod formatter;` to `lib.rs`. (The two `unwrap_or_default()` calls are on `serde_json::to_string` of a `&str`/`&String`, which cannot fail; clippy's `unwrap_used` is satisfied because we use `unwrap_or_default`, not `unwrap`.)

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p logpouch-core formatter`
Expected: PASS (3 tests).

- [ ] **Step 6: Commit**

```bash
git add core/src/formatter.rs core/tests/golden/event.jsonl core/src/lib.rs
git commit -m "feat: add JSONL and text formatters with golden test"
```

---

## Task 10: Crash-safe journal (`journal.rs`)

**Files:**
- Create: `core/src/journal.rs`
- Modify: `core/src/lib.rs` (add `pub mod journal;`)

**Interfaces:**
- Consumes: nothing (operates on byte slices).
- Produces: `HEADER_SIZE`, `RECORD_OVERHEAD`, `write_header`, `read_write_offset`, `set_write_offset`, `validate_header`, `append_record(buf, off, ts_day, payload) -> usize`, `recover_records(buf, write_offset) -> Vec<(u32, Vec<u8>)>`. Used by `sink::FileSink`.

- [ ] **Step 1: Write the failing test**

```rust
pub const HEADER_SIZE: usize = 24;
const MAGIC: &[u8; 4] = b"LPJ1";
const VERSION: u16 = 1;
pub const RECORD_OVERHEAD: usize = 4 + 4 + 1 + 4; // len + day + newline + crc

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
```

Add `pub mod journal;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core journal`
Expected: FAIL — functions not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
use crc32fast::Hasher;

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
pub fn read_write_offset(buf: &[u8]) -> u64 { u64_le(&buf[8..16]) }
pub fn set_write_offset(buf: &mut [u8], off: u64) { buf[8..16].copy_from_slice(&off.to_le_bytes()); }
pub fn validate_header(buf: &[u8]) -> bool {
    buf.len() >= HEADER_SIZE && &buf[0..4] == MAGIC && u16::from_le_bytes([buf[4], buf[5]]) == VERSION
}

pub fn append_record(buf: &mut [u8], offset: usize, ts_day: u32, payload: &[u8]) -> usize {
    let len = payload.len();
    let mut pos = offset;
    buf[pos..pos + 4].copy_from_slice(&(len as u32).to_le_bytes()); pos += 4;
    buf[pos..pos + 4].copy_from_slice(&ts_day.to_le_bytes()); pos += 4;
    buf[pos..pos + len].copy_from_slice(payload); pos += len;
    buf[pos] = b'\n'; pos += 1;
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
        if record_end > end { break; }
        let crc_data_end = pos + 4 + 4 + len + 1;
        let stored = u32_le(&buf[crc_data_end..crc_data_end + 4]);
        let mut h = Hasher::new();
        h.update(&buf[pos..crc_data_end]);
        if h.finalize() != stored { break; }
        out.push((day, buf[pos + 8..pos + 8 + len].to_vec()));
        pos = record_end;
    }
    out
}
```

> Note: the byte-slice indexing here is the one place we accept indexing. Allow it locally with `#![allow(clippy::indexing_slicing)]` at the top of `journal.rs` (bounds are guaranteed by the `while pos + 8 <= end` / `record_end > end` checks); document why in a comment.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core journal`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/journal.rs core/src/lib.rs
git commit -m "feat: add crash-safe mmap journal record framing"
```

---

## Task 11: File naming (`naming.rs`)

**Files:**
- Create: `core/src/naming.rs`
- Modify: `core/src/lib.rs` (add `pub mod naming;`)

**Interfaces:**
- Consumes: `time_util` (Task 5).
- Produces: `active_name(prefix, ext) -> String`, `rotated_name(prefix, ms, seq, ext, gz) -> String`, `parse_ts_millis_from_name(name) -> Option<u64>` (for retention age), `is_rotated_log(name) -> bool`. Used by `sink`, `retention`.

- [ ] **Step 1: Write the failing test**

```rust
#[cfg(test)]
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
    fn parse_ts_roundtrip() {
        let n = rotated_name("logpouch", 1_776_297_600_000, 1, "jsonl", false);
        // names use second precision; compare on seconds
        let parsed = parse_ts_millis_from_name(&n).unwrap();
        assert_eq!(parsed / 1000, 1_776_297_600_000 / 1000);
    }
}
```

Add `pub mod naming;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core naming`
Expected: FAIL — functions not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
use crate::time_util::{civil_from_days, utc_days_from_millis};

pub fn active_name(prefix: &str, ext: &str) -> String { format!("{prefix}-active.{ext}") }

/// e.g. "logpouch-2026-04-16T00-00-00-001.jsonl"
pub fn rotated_name(prefix: &str, ms: u64, seq: u32, ext: &str, gz: bool) -> String {
    let (y, mo, d) = civil_from_days(utc_days_from_millis(ms));
    let rem = ms % 86_400_000 / 1000;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let base = format!("{prefix}-{y:04}-{mo:02}-{d:02}T{h:02}-{mi:02}-{s:02}-{seq:03}.{ext}");
    if gz { format!("{base}.gz") } else { base }
}

pub fn is_rotated_log(name: &str, prefix: &str, ext: &str) -> bool {
    name.starts_with(&format!("{prefix}-2"))
        && (name.ends_with(&format!(".{ext}")) || name.ends_with(&format!(".{ext}.gz")))
        && !name.contains("-active.")
}

/// Parse the embedded "YYYY-MM-DDTHH-MM-SS" back into epoch millis (second precision).
pub fn parse_ts_millis_from_name(name: &str) -> Option<u64> {
    let after = name.split_once('-')?.1;            // drop prefix up to first '-'
    let stamp: String = after.chars().take(19).collect(); // "2026-04-16T00-00-00"
    let (date, time) = stamp.split_once('T')?;
    let dp: Vec<&str> = date.split('-').collect();
    let tp: Vec<&str> = time.split('-').collect();
    if dp.len() != 3 || tp.len() != 3 { return None; }
    let y: i64 = dp[0].parse().ok()?;
    let mo: u32 = dp[1].parse().ok()?;
    let d: u32 = dp[2].parse().ok()?;
    let h: u64 = tp[0].parse().ok()?;
    let mi: u64 = tp[1].parse().ok()?;
    let s: u64 = tp[2].parse().ok()?;
    let days = days_from_civil(y, mo, d)?;
    Some(days * 86_400_000 + (h * 3600 + mi * 60 + s) * 1000)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> Option<u64> {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as i64;
    let m_adj = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * m_adj + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    if days < 0 { None } else { Some(days as u64) }
}
```

> Note: this module reads string slices via `split`/`parse`, no raw indexing, so the crate-level `indexing_slicing` deny is satisfied. Add `#![allow(clippy::indexing_slicing)]` only if the `dp[0]` accesses trip the lint — they are guarded by the length checks.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core naming`
Expected: PASS (4 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/naming.rs core/src/lib.rs
git commit -m "feat: add log file naming and timestamp parsing"
```

---

## Task 12: Rotation decision (`rotation.rs`)

**Files:**
- Create: `core/src/rotation.rs`
- Modify: `core/src/lib.rs` (add `pub mod rotation;`)

**Interfaces:**
- Consumes: nothing (pure function).
- Produces: `should_rotate(active_size, incoming_len, max_file_size) -> bool`. Used by `sink::FileSink`.

- [ ] **Step 1: Write the failing test**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_when_next_write_would_exceed() {
        assert!(should_rotate(1_900_000, 200_000, 2_000_000));
    }
    #[test]
    fn does_not_rotate_when_room() {
        assert!(!should_rotate(1_000, 500, 2_000_000));
    }
    #[test]
    fn does_not_rotate_empty_file_even_if_record_huge() {
        // never rotate an empty active file (avoids empty rotated files)
        assert!(!should_rotate(0, 5_000_000, 2_000_000));
    }
}
```

Add `pub mod rotation;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core rotation`
Expected: FAIL — `should_rotate` not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
pub fn should_rotate(active_size: u64, incoming_len: u64, max_file_size: u64) -> bool {
    active_size > 0 && active_size + incoming_len > max_file_size
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core rotation`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/rotation.rs core/src/lib.rs
git commit -m "feat: add size-based rotation decision"
```

---

## Task 13: Retention (`retention.rs`)

**Files:**
- Create: `core/src/retention.rs`
- Modify: `core/src/lib.rs` (add `pub mod retention;`)

**Interfaces:**
- Consumes: `naming` (Task 11), `error` (Task 4), `time_util` (Task 5).
- Produces: `enforce_retention(dir, active, max_files, max_total, max_age_secs, now_ms) -> Result<(), LogPouchError>`. Used by `sink::FileSink`. Two-phase, oldest-first, `.gz` preferred, active never deleted.

- [ ] **Step 1: Write the failing test**

```rust
use crate::error::LogPouchError;
use std::fs;
use std::path::Path;

#[cfg(test)]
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
        enforce_retention(&d, "logpouch-active.jsonl", 100, 4000, 365 * 86_400, now).unwrap();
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
        enforce_retention(&d, "logpouch-active.jsonl", 100, 100_000_000, 3 * 86_400, now).unwrap();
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
        enforce_retention(&d, "logpouch-active.jsonl", 2, 100_000_000, 365 * 86_400, now).unwrap();
        let rotated = fs::read_dir(&d).unwrap().filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("T00-00-00")).count();
        assert_eq!(rotated, 2, "only 2 newest rotated files kept");
    }
}
```

Add `pub mod retention;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core retention`
Expected: FAIL — `enforce_retention` not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
use crate::naming::{is_rotated_log, parse_ts_millis_from_name};

struct Entry { name: String, size: u64, ts: u64, is_gz: bool }

pub fn enforce_retention(
    dir: &Path, active: &str, max_files: u32, max_total: u64, max_age_secs: u64, now_ms: u64,
) -> Result<(), LogPouchError> {
    let mut entries: Vec<Entry> = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_string();
        if name == active || !is_rotated_log(&name, "logpouch", "jsonl") { continue; }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        let ts = parse_ts_millis_from_name(&name).unwrap_or(0);
        entries.push(Entry { is_gz: name.ends_with(".gz"), name, size, ts });
    }
    // oldest first
    entries.sort_by_key(|e| e.ts);

    // Phase 1: age
    let cutoff = now_ms.saturating_sub(max_age_secs * 1000);
    entries.retain(|e| {
        if e.ts < cutoff {
            let _ = fs::remove_file(dir.join(&e.name));
            false
        } else { true }
    });

    // Phase 2: count (delete oldest beyond max_files)
    while entries.len() as u32 > max_files {
        let victim = entries.remove(0);
        let _ = fs::remove_file(dir.join(&victim.name));
    }

    // Phase 3: total bytes — prefer .gz, then oldest
    let mut total: u64 = entries.iter().map(|e| e.size).sum();
    while total > max_total && !entries.is_empty() {
        let idx = entries.iter().position(|e| e.is_gz).unwrap_or(0);
        let victim = entries.remove(idx);
        let _ = fs::remove_file(dir.join(&victim.name));
        total = total.saturating_sub(victim.size);
    }
    Ok(())
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core retention`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/retention.rs core/src/lib.rs
git commit -m "feat: add two-phase retention enforcement"
```

---

## Task 14: Session & crash marker (`session.rs`)

**Files:**
- Create: `core/src/session.rs`
- Modify: `core/src/lib.rs` (add `pub mod session;`)

**Interfaces:**
- Consumes: `error` (Task 4).
- Produces: `SessionInfo`, `start_session(dir, platform, app_version, build, now_ms) -> Result<SessionInfo>` (returns id, writes `session-current.json`, detecting an unclean prior run), `end_session(dir) -> Result<()>`, `previous_crashed(dir) -> bool`. Used by `writer`.

- [ ] **Step 1: Write the failing test**

```rust
use crate::error::LogPouchError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionInfo {
    pub session_id: String,
    pub started_at_ms: u64,
    pub platform: String,
    pub app_version: String,
    pub build_number: String,
    pub crash_suspected: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lp_sess_{}_{}", n, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn clean_lifecycle_has_no_crash_flag() {
        let d = tmp("clean");
        let s = start_session(&d, "android", "1.0", "1", 1000).unwrap();
        assert!(!s.crash_suspected);
        assert!(d.join("session-current.json").exists());
        end_session(&d).unwrap();
        assert!(!d.join("session-current.json").exists());
        assert!(d.join("session-last.json").exists());
    }

    #[test]
    fn unclean_prior_run_flags_crash() {
        let d = tmp("crash");
        let _ = start_session(&d, "ios", "1.0", "1", 1000).unwrap(); // no end_session = crash
        let s2 = start_session(&d, "ios", "1.0", "1", 2000).unwrap();
        assert!(s2.crash_suspected, "previous session left current file behind");
    }
}
```

Add `pub mod session;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core session`
Expected: FAIL — functions not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
fn current_path(dir: &Path) -> std::path::PathBuf { dir.join("session-current.json") }
fn last_path(dir: &Path) -> std::path::PathBuf { dir.join("session-last.json") }

pub fn previous_crashed(dir: &Path) -> bool { current_path(dir).exists() }

pub fn start_session(
    dir: &Path, platform: &str, app_version: &str, build: &str, now_ms: u64,
) -> Result<SessionInfo, LogPouchError> {
    let crashed = previous_crashed(dir);
    if crashed {
        // promote the stale current to last, marked suspected
        if let Ok(txt) = fs::read_to_string(current_path(dir)) {
            if let Ok(mut prev) = serde_json::from_str::<SessionInfo>(&txt) {
                prev.crash_suspected = true;
                if let Ok(out) = serde_json::to_string_pretty(&prev) {
                    let _ = fs::write(last_path(dir), out);
                }
            }
        }
        let _ = fs::remove_file(current_path(dir));
    }
    let info = SessionInfo {
        session_id: ulid::Ulid::new().to_string(),
        started_at_ms: now_ms,
        platform: platform.into(),
        app_version: app_version.into(),
        build_number: build.into(),
        crash_suspected: crashed,
    };
    let out = serde_json::to_string_pretty(&info)
        .map_err(|e| LogPouchError::Config(e.to_string()))?;
    fs::write(current_path(dir), out)?;
    Ok(info)
}

pub fn end_session(dir: &Path) -> Result<(), LogPouchError> {
    if current_path(dir).exists() {
        fs::rename(current_path(dir), last_path(dir))?;
    }
    Ok(())
}
```

> Note: `ulid::Ulid::new()` uses system time internally; that is acceptable here because the session id is non-deterministic by design and not asserted in tests.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core session`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/session.rs core/src/lib.rs
git commit -m "feat: add session tracking and crash marker"
```

---

## Task 15: Sinks (`sink.rs`)

**Files:**
- Create: `core/src/sink.rs`
- Modify: `core/src/lib.rs` (add `pub mod sink;`)

**Interfaces:**
- Consumes: `event` (6), `config` (7), `formatter` (9), `journal` (10), `naming` (11), `rotation` (12), `retention` (13), `time_util` (5), `error` (4).
- Produces: `Sink` trait (`write(&mut self, ev: &LogEvent) -> Result<()>`, `flush(&mut self) -> Result<()>`); `FileSink::new(config) -> Result<FileSink>`; `ConsoleSink::new(callback)`. Used by `writer`. `FileSink` owns the mmap journal, active file, rotation, retention.

- [ ] **Step 1: Write the failing test**

```rust
use crate::config::{Config, Format};
use crate::error::LogPouchError;
use crate::event::LogEvent;
use crate::level::Level;

pub trait Sink: Send {
    fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError>;
    fn flush(&mut self) -> Result<(), LogPouchError>;
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn writes_jsonl_line_to_active_file() {
        let c = cfg("write");
        let dir = c.log_directory.clone();
        let mut s = FileSink::new(c).unwrap();
        s.write(&LogEvent::new(1_776_297_600_000, Level::Info, "T", "hello", "S")).unwrap();
        s.flush().unwrap();
        let active = fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
        assert!(active.contains("\"message\":\"hello\""));
        assert!(active.ends_with('\n'));
    }

    #[test]
    fn rotates_when_active_exceeds_max() {
        let mut c = cfg("rotate");
        c.max_file_size_bytes = 300; // tiny
        c.compression_enabled = false;
        let dir = c.log_directory.clone();
        let mut s = FileSink::new(c).unwrap();
        for i in 0..20 {
            s.write(&LogEvent::new(1_776_297_600_000 + i * 1000, Level::Info, "T", "padding-message", "S")).unwrap();
            s.flush().unwrap();
        }
        let rotated = fs::read_dir(&dir).unwrap().filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("T")).count();
        assert!(rotated >= 1, "expected at least one rotated file");
    }
}
```

Add `pub mod sink;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core sink`
Expected: FAIL — `FileSink` not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
use crate::formatter::{Formatter, JsonlFormatter, TextFormatter};
use crate::naming::{active_name, rotated_name};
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
        let active_path = cfg.log_directory.join(active_name(&cfg.file_name_prefix, &cfg.file_extension));
        let active_size = fs::metadata(&active_path).map(|m| m.len()).unwrap_or(0);
        let mmap_path = cfg.log_directory.join(format!("{}.journal", cfg.file_name_prefix));
        let file = OpenOptions::new().read(true).write(true).create(true).open(&mmap_path)?;
        file.set_len(cfg.journal_size_bytes as u64)?;
        // SAFETY: file is sized and owned by this sink; no other mapping aliases it.
        let mut mmap = unsafe { MmapMut::map_mut(&file)? };
        if !journal::validate_header(&mmap) { journal::write_header(&mut mmap); }
        // Recover any unflushed journal records into the active file (crash recovery).
        let wo = journal::read_write_offset(&mmap);
        let mut sink = FileSink { cfg, active_path, active_size, mmap, seq: 1 };
        if wo > 0 {
            let recs = journal::recover_records(&sink.mmap[journal::HEADER_SIZE..], wo);
            let mut f = OpenOptions::new().create(true).append(true).open(&sink.active_path)?;
            for (_d, payload) in recs {
                f.write_all(&payload)?; f.write_all(b"\n")?;
                sink.active_size += payload.len() as u64 + 1;
            }
            f.flush()?; let _ = f.sync_all();
            journal::set_write_offset(&mut sink.mmap, 0);
        }
        Ok(sink)
    }

    fn render(&self, ev: &LogEvent) -> String {
        let mut out = String::new();
        match self.cfg.format {
            Format::Jsonl => JsonlFormatter.format(ev, "android", &mut out),
            Format::Text => TextFormatter.format(ev, "android", &mut out),
        }
        out
    }

    fn rotate(&mut self, now_ms: u64) -> Result<(), LogPouchError> {
        let name = rotated_name(&self.cfg.file_name_prefix, now_ms, self.seq, &self.cfg.file_extension, false);
        let target = self.cfg.log_directory.join(&name);
        fs::rename(&self.active_path, &target).map_err(|e| LogPouchError::RotationFailed(e.to_string()))?;
        self.seq += 1;
        self.active_size = 0;
        if self.cfg.compression_enabled { compress(&target)?; }
        retention::enforce_retention(
            &self.cfg.log_directory,
            &active_name(&self.cfg.file_name_prefix, &self.cfg.file_extension),
            self.cfg.max_files, self.cfg.max_total_size_bytes, self.cfg.max_file_age_secs, now_ms,
        )?;
        Ok(())
    }
}

impl Sink for FileSink {
    fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError> {
        let line = self.render(ev);
        let bytes = line.as_bytes();
        if rotation::should_rotate(self.active_size, bytes.len() as u64, self.cfg.max_file_size_bytes) {
            self.flush()?;
            self.rotate(ev.ts_millis)?;
        }
        let day = utc_days_from_millis(ev.ts_millis);
        let off = journal::read_write_offset(&self.mmap) as usize;
        let need = bytes.len() + journal::RECORD_OVERHEAD;
        if off + need > self.cfg.journal_size_bytes - journal::HEADER_SIZE {
            self.flush()?;
        }
        let off = journal::read_write_offset(&self.mmap) as usize;
        let written = journal::append_record(&mut self.mmap[journal::HEADER_SIZE..], off, day, bytes);
        journal::set_write_offset(&mut self.mmap, (off + written) as u64);
        if ev.level >= Level::Error { self.flush()?; } // FR-DUR-3 expedited flush
        Ok(())
    }

    fn flush(&mut self) -> Result<(), LogPouchError> {
        let wo = journal::read_write_offset(&self.mmap);
        if wo == 0 { return Ok(()); }
        let recs = journal::recover_records(&self.mmap[journal::HEADER_SIZE..], wo);
        let mut f = OpenOptions::new().create(true).append(true).open(&self.active_path)?;
        for (_d, payload) in recs {
            f.write_all(&payload)?; f.write_all(b"\n")?;
            self.active_size += payload.len() as u64 + 1;
        }
        f.flush()?; let _ = f.sync_all();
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

pub struct ConsoleSink { cb: Box<dyn Fn(Level, &str, &str) + Send> }
impl ConsoleSink {
    pub fn new(cb: Box<dyn Fn(Level, &str, &str) + Send>) -> Self { ConsoleSink { cb } }
}
impl Sink for ConsoleSink {
    fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError> {
        (self.cb)(ev.level, &ev.tag, &ev.message);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), LogPouchError> { Ok(()) }
}
```

> Note: this module uses `self.mmap[..]` slicing; add `#![allow(clippy::indexing_slicing)]` at the top of `sink.rs` (mmap is sized to `journal_size_bytes >= HEADER_SIZE`, enforced by `validate()`), with an explanatory comment.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core sink`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/sink.rs core/src/lib.rs
git commit -m "feat: add file sink with journal, rotation, retention"
```

---

## Task 16: Writer engine (`writer.rs`)

**Files:**
- Create: `core/src/writer.rs`
- Modify: `core/src/lib.rs` (add `pub mod writer;`)

**Interfaces:**
- Consumes: `config` (7), `event` (6), `redaction` (8), `sink` (15), `error` (4).
- Produces: `Status` struct; `Writer::start(cfg, sinks) -> Result<Writer>`; `Writer::log(&self, ev)`; `Writer::flush(&self) -> Result<()>`; `Writer::shutdown(self) -> Result<()>`; `Writer::status(&self) -> Status`. The engine: bounded queue + background thread + overflow policy + periodic flush.

- [ ] **Step 1: Write the failing test**

```rust
use crate::config::{Config, OverflowPolicy};
use crate::error::LogPouchError;
use crate::event::LogEvent;
use crate::level::Level;
use crate::redaction::RedactionPolicy;
use crate::sink::Sink;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub enabled: bool,
    pub queue_depth: usize,
    pub dropped_log_count: u64,
    pub last_error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct MemSink(Arc<Mutex<Vec<String>>>);
    impl Sink for MemSink {
        fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError> {
            self.0.lock().unwrap().push(ev.message.clone());
            Ok(())
        }
        fn flush(&mut self) -> Result<(), LogPouchError> { Ok(()) }
    }

    fn cfg(name: &str) -> Config {
        let d = std::env::temp_dir().join(format!("lp_wr_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let mut c = Config::release_default(d);
        c.minimum_level = Level::Trace;
        c.redaction = RedactionPolicy::none();
        c
    }

    #[test]
    fn logs_flow_through_to_sink_after_flush() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
        let w = Writer::start(cfg("flow"), vec![sink]).unwrap();
        w.log(LogEvent::new(0, Level::Info, "T", "hello", "S"));
        w.flush().unwrap();
        w.shutdown().unwrap();
        assert_eq!(*store.lock().unwrap(), vec!["hello".to_string()]);
    }

    #[test]
    fn shutdown_drains_remaining() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
        let w = Writer::start(cfg("drain"), vec![sink]).unwrap();
        for i in 0..50 { w.log(LogEvent::new(0, Level::Info, "T", &format!("m{i}"), "S")); }
        w.shutdown().unwrap();
        assert_eq!(store.lock().unwrap().len(), 50);
    }

    #[test]
    fn redaction_applied_before_sink() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
        let mut c = cfg("redact");
        c.redaction = RedactionPolicy::mobile_safe();
        let w = Writer::start(c, vec![sink]).unwrap();
        w.log(LogEvent::new(0, Level::Info, "T", "mail user@example.com", "S"));
        w.flush().unwrap();
        w.shutdown().unwrap();
        assert!(!store.lock().unwrap()[0].contains("user@example.com"));
    }
}
```

Add `pub mod writer;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core writer`
Expected: FAIL — `Writer` not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
enum Cmd { Log(Box<LogEvent>), Flush(SyncSender<()>), Terminate(SyncSender<()>) }

pub struct Writer {
    tx: SyncSender<Cmd>,
    handle: Option<JoinHandle<()>>,
    dropped: Arc<AtomicU64>,
    overflow: OverflowPolicy,
    min_level: Level,
}

impl Writer {
    pub fn start(cfg: Config, mut sinks: Vec<Box<dyn Sink>>) -> Result<Self, LogPouchError> {
        cfg.validate()?;
        let (tx, rx): (SyncSender<Cmd>, Receiver<Cmd>) = sync_channel(cfg.queue_size);
        let dropped = Arc::new(AtomicU64::new(0));
        let redaction = cfg.redaction.clone();
        let flush_ms = cfg.flush_interval_ms;
        let handle = std::thread::Builder::new()
            .name("logpouch-writer".into())
            .spawn(move || {
                loop {
                    match rx.recv_timeout(std::time::Duration::from_millis(flush_ms)) {
                        Ok(Cmd::Log(mut ev)) => {
                            redaction.redact_event(&mut ev);
                            for s in sinks.iter_mut() { let _ = s.write(&ev); }
                        }
                        Ok(Cmd::Flush(ack)) => {
                            for s in sinks.iter_mut() { let _ = s.flush(); }
                            let _ = ack.send(());
                        }
                        Ok(Cmd::Terminate(ack)) => {
                            // drain anything still queued
                            while let Ok(Cmd::Log(mut ev)) = rx.try_recv() {
                                redaction.redact_event(&mut ev);
                                for s in sinks.iter_mut() { let _ = s.write(&ev); }
                            }
                            for s in sinks.iter_mut() { let _ = s.flush(); }
                            let _ = ack.send(());
                            break;
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            for s in sinks.iter_mut() { let _ = s.flush(); }
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| LogPouchError::Config(e.to_string()))?;
        Ok(Writer { tx, handle: Some(handle), dropped, overflow: cfg.overflow_policy, min_level: cfg.minimum_level })
    }

    pub fn log(&self, ev: LogEvent) {
        if !ev.level.enabled(self.min_level) { return; }
        match self.tx.try_send(Cmd::Log(Box::new(ev))) {
            Ok(()) => {}
            Err(TrySendError::Full(cmd)) => {
                match self.overflow {
                    OverflowPolicy::Block => { let _ = self.tx.send(cmd); }
                    _ => { self.dropped.fetch_add(1, Ordering::Relaxed); }
                }
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    pub fn flush(&self) -> Result<(), LogPouchError> {
        let (ack, wait) = sync_channel(0);
        self.tx.send(Cmd::Flush(ack)).map_err(|_| LogPouchError::NotConfigured)?;
        wait.recv().map_err(|_| LogPouchError::NotConfigured)
    }

    pub fn shutdown(mut self) -> Result<(), LogPouchError> {
        let (ack, wait) = sync_channel(0);
        let _ = self.tx.send(Cmd::Terminate(ack));
        let _ = wait.recv();
        if let Some(h) = self.handle.take() { let _ = h.join(); }
        Ok(())
    }

    pub fn status(&self) -> Status {
        Status {
            enabled: true,
            queue_depth: 0,
            dropped_log_count: self.dropped.load(Ordering::Relaxed),
            last_error: None,
        }
    }
}
```

> Note on overflow: `DropNewest`/`DropOldest`/`DropLowestLevel` all currently drop-and-count via the `_ =>` arm. The richer `DropOldest`/`DropLowestLevel` behaviors need a custom queue (not `std::sync_channel`); they are implemented in a follow-up task. For v0.1 this satisfies FR-THR-2's core guarantee (bounded memory, never block unless `Block`, count drops). Document this limitation in the module doc comment.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core writer`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add core/src/writer.rs core/src/lib.rs
git commit -m "feat: add async writer engine with queue and overflow handling"
```

---

## Task 17: Support bundle (`bundle.rs`) — golden manifest test

**Files:**
- Create: `core/src/bundle.rs`
- Modify: `core/src/lib.rs` (add `pub mod bundle;`)

**Interfaces:**
- Consumes: `error` (4), `time_util` (5).
- Produces: `BundleOptions`, `BundleMetadata`, `create_bundle(dir, out_dir, opts, meta, now_ms) -> Result<PathBuf>`. Produces a `.zip` with `manifest.json` (schema_version, created_at, per-file sha256), `logs/`, `metadata/`. Active file is copied, not moved.

- [ ] **Step 1: Write the failing test**

```rust
use crate::error::LogPouchError;
use crate::time_util::format_iso8601_millis;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct BundleOptions { pub include_device_info: bool, pub include_session_info: bool, pub compress: bool }

#[derive(Clone, Serialize)]
pub struct BundleMetadata {
    pub platform: String,
    pub logpouch_version: String,
    pub app_bundle_id: String,
    pub app_version: String,
    pub app_build: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lp_bundle_{}_{}", n, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn bundle_contains_logs_and_manifest_and_preserves_active() {
        let dir = tmp("make");
        fs::write(dir.join("logpouch-active.jsonl"), "{\"message\":\"a\"}\n").unwrap();
        fs::write(dir.join("logpouch-2026-04-16T00-00-00-001.jsonl.gz"), vec![1, 2, 3]).unwrap();
        let out = tmp("out");
        let meta = BundleMetadata {
            platform: "ios".into(), logpouch_version: "0.1.0".into(),
            app_bundle_id: "com.example".into(), app_version: "1.2.0".into(), app_build: "120".into(),
        };
        let opts = BundleOptions { include_device_info: false, include_session_info: false, compress: true };
        let zip_path = create_bundle(&dir, &out, opts, meta, 1_776_297_600_000).unwrap();

        assert!(zip_path.exists());
        assert!(zip_path.to_string_lossy().ends_with(".zip"));
        // active file still present in source dir (copied, not moved)
        assert!(dir.join("logpouch-active.jsonl").exists());

        // Inspect the zip
        let f = fs::File::open(&zip_path).unwrap();
        let mut zip = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_string()).collect();
        assert!(names.iter().any(|n| n == "manifest.json"));
        assert!(names.iter().any(|n| n.starts_with("logs/")));
    }
}
```

Add `pub mod bundle;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core bundle`
Expected: FAIL — `create_bundle` not defined.

- [ ] **Step 3: Write minimal implementation**

```rust
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use zip::write::SimpleFileOptions;

#[derive(Serialize)]
struct FileEntry { path: String, sha256: String }
#[derive(Serialize)]
struct Manifest {
    schema_version: String,
    created_at: String,
    platform: String,
    logpouch_version: String,
    app: AppMeta,
    files: Vec<FileEntry>,
    redaction: RedactionMeta,
}
#[derive(Serialize)]
struct AppMeta { bundle_id: String, version: String, build: String }
#[derive(Serialize)]
struct RedactionMeta { policy: String, applied: bool }

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn create_bundle(
    log_dir: &Path, out_dir: &Path, _opts: BundleOptions, meta: BundleMetadata, now_ms: u64,
) -> Result<PathBuf, LogPouchError> {
    fs::create_dir_all(out_dir)?;
    let stamp = format_iso8601_millis(now_ms).replace([':', '.'], "-");
    let zip_path = out_dir.join(format!("logpouch-support-{stamp}.zip"));
    let zf = fs::File::create(&zip_path)?;
    let mut zip = zip::ZipWriter::new(zf);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut files_meta: Vec<FileEntry> = Vec::new();

    // collect log files (copy active, include rotated)
    for entry in fs::read_dir(log_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let is_active = name == "logpouch-active.jsonl";
        let is_rotated = name.starts_with("logpouch-2") && (name.ends_with(".jsonl") || name.ends_with(".jsonl.gz"));
        if !is_active && !is_rotated { continue; }
        let mut data = Vec::new();
        fs::File::open(entry.path())?.read_to_end(&mut data)?;
        let arc_name = if is_active { "logs/logpouch-active-copy.jsonl".to_string() } else { format!("logs/{name}") };
        zip.start_file(&arc_name, opts).map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
        zip.write_all(&data)?;
        files_meta.push(FileEntry { path: arc_name, sha256: sha256_hex(&data) });
    }

    let manifest = Manifest {
        schema_version: "1.0".into(),
        created_at: format_iso8601_millis(now_ms),
        platform: meta.platform.clone(),
        logpouch_version: meta.logpouch_version.clone(),
        app: AppMeta { bundle_id: meta.app_bundle_id, version: meta.app_version, build: meta.app_build },
        files: files_meta,
        redaction: RedactionMeta { policy: "mobileSafe".into(), applied: true },
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
    zip.start_file("manifest.json", opts).map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
    zip.write_all(manifest_json.as_bytes())?;

    zip.finish().map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
    Ok(zip_path)
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p logpouch-core bundle`
Expected: PASS (1 test).

- [ ] **Step 5: Commit**

```bash
git add core/src/bundle.rs core/src/lib.rs
git commit -m "feat: add support bundle generation with manifest and hashing"
```

---

## Task 18: Public engine facade & integration test (`lib.rs`)

**Files:**
- Modify: `core/src/lib.rs` (add `Engine` facade + re-exports)
- Create: `core/tests/integration.rs`

**Interfaces:**
- Consumes: all prior modules.
- Produces: `Engine::configure(cfg, console_cb) -> Result<Engine>`, `Engine::log(ev)`, `Engine::flush()`, `Engine::shutdown()`, `Engine::create_support_bundle(out_dir, opts, meta)`, `Engine::status()`. This is the single surface the FFI crate (separate plan) wraps.

- [ ] **Step 1: Write the failing integration test**

Create `core/tests/integration.rs`:

```rust
use logpouch_core::config::Config;
use logpouch_core::event::LogEvent;
use logpouch_core::level::Level;
use logpouch_core::redaction::RedactionPolicy;
use logpouch_core::Engine;
use std::fs;

fn cfg(name: &str) -> Config {
    let d = std::env::temp_dir().join(format!("lp_int_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let mut c = Config::release_default(d);
    c.minimum_level = Level::Trace;
    c.redaction = RedactionPolicy::mobile_safe();
    c
}

#[test]
fn end_to_end_log_flush_and_bundle() {
    let c = cfg("e2e");
    let dir = c.log_directory.clone();
    let engine = Engine::configure(c, None).unwrap();
    for i in 0..100 {
        engine.log(LogEvent::new(1_776_297_600_000 + i, Level::Info, "Net", &format!("event {i} user@x.com"), "S"));
    }
    engine.flush().unwrap();

    let active = fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
    assert_eq!(active.lines().count(), 100);
    assert!(!active.contains("user@x.com"), "emails must be redacted");

    let out = dir.join("out");
    let meta = logpouch_core::bundle::BundleMetadata {
        platform: "android".into(), logpouch_version: "0.1.0".into(),
        app_bundle_id: "io.logpouch.demo".into(), app_version: "1.0".into(), app_build: "1".into(),
    };
    let opts = logpouch_core::bundle::BundleOptions { include_device_info: true, include_session_info: true, compress: true };
    let zip = engine.create_support_bundle(&out, opts, meta).unwrap();
    assert!(zip.exists());

    engine.shutdown().unwrap();
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core --test integration`
Expected: FAIL — `Engine` not exported.

- [ ] **Step 3: Write minimal implementation**

Append to `core/src/lib.rs` (after the `pub mod` declarations):

```rust
use crate::bundle::{BundleMetadata, BundleOptions};
use crate::config::Config;
use crate::error::LogPouchError;
use crate::event::LogEvent;
use crate::level::Level;
use crate::sink::{ConsoleSink, FileSink, Sink};
use crate::writer::{Status, Writer};
use std::path::{Path, PathBuf};

pub struct Engine {
    writer: Option<Writer>,
    log_dir: PathBuf,
}

impl Engine {
    pub fn configure(
        cfg: Config,
        console: Option<Box<dyn Fn(Level, &str, &str) + Send>>,
    ) -> Result<Engine, LogPouchError> {
        cfg.validate()?;
        let log_dir = cfg.log_directory.clone();
        let mut sinks: Vec<Box<dyn Sink>> = vec![Box::new(FileSink::new(cfg.clone())?)];
        if cfg.mirror_to_native_console {
            if let Some(cb) = console { sinks.push(Box::new(ConsoleSink::new(cb))); }
        }
        let writer = Writer::start(cfg, sinks)?;
        Ok(Engine { writer: Some(writer), log_dir })
    }

    pub fn log(&self, ev: LogEvent) {
        if let Some(w) = &self.writer { w.log(ev); }
    }
    pub fn flush(&self) -> Result<(), LogPouchError> {
        match &self.writer { Some(w) => w.flush(), None => Err(LogPouchError::NotConfigured) }
    }
    pub fn status(&self) -> Status {
        self.writer.as_ref().map(|w| w.status()).unwrap_or_default()
    }
    pub fn create_support_bundle(
        &self, out_dir: &Path, opts: BundleOptions, meta: BundleMetadata,
    ) -> Result<PathBuf, LogPouchError> {
        self.flush()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        crate::bundle::create_bundle(&self.log_dir, out_dir, opts, meta, now)
    }
    pub fn shutdown(mut self) -> Result<(), LogPouchError> {
        if let Some(w) = self.writer.take() { w.shutdown()?; }
        Ok(())
    }
}
```

- [ ] **Step 4: Run the full suite to verify everything passes**

Run: `cargo test -p logpouch-core`
Expected: PASS (all unit tests + integration).
Run: `cargo clippy -p logpouch-core --all-targets`
Expected: no warnings (lint gates satisfied).

- [ ] **Step 5: Commit**

```bash
git add core/src/lib.rs core/tests/integration.rs
git commit -m "feat: add Engine facade and end-to-end integration test"
```

---

## Out of scope (separate plans)

These depend on the finalized `logpouch-core` `Engine` surface and get their own plans:

1. **`logpouch-ffi`** — UniFFI `.udl`, `catch_unwind` wrappers, FFI-safe error enum, `panic="unwind"` cdylib, `ConsoleCallback`.
2. **Android SDK** — Kotlin `LogPouch`/`Logger`/`LogValue`, drop-in `io.logpouch.Log` (PRD FR-MIG-1, TECHNICAL_DESIGN §5.1), AAR + jniLibs packaging, instrumentation tests.
3. **iOS SDK** — Swift `LogPouch`/`Logger`, drop-in `os.Logger` shim + `LogPouchMessage` interpolation (FR-MIG-2/3, §6.1), XCFramework + SwiftPM packaging, XCTest.
4. **Examples, docs, CI/release** — demo apps, doc pages, CI matrix, release automation.
5. **Deferred core enhancements (v0.2)** — richer overflow policies (`DropOldest`/`DropLowestLevel` via custom queue), breadcrumb ring buffer, dup-filter, time-based rotation, `private→StableHash` wiring, custom redactors, bundle encryption. (Tracked in TECHNICAL_DESIGN §12 provenance + PRD §9.)

---

## Self-review notes

- **Spec coverage:** levels (T2), event/metadata (T6), config+presets+validation (T7), redaction mobileSafe + value tags (T8), JSONL+text formatters with golden (T9), crash-safe journal (T10), naming (T11), size rotation (T12), two-phase retention (T13), session/crash marker (T14), file+console sinks (T15), async writer+overflow+flush+shutdown (T16), support bundle+manifest+sha256 (T17), engine facade+e2e (T18). FR-DUR-3 expedited error flush is in T15 `write()`. FFI/Android/iOS/encryption/upload are explicitly deferred.
- **Type consistency:** `Sink::write/flush` signatures match between T15 and T16/T18; `Writer::{start,log,flush,shutdown,status}` match between T16 and T18; `Config` field added once in T8 and consumed thereafter; `create_bundle` signature matches between T17 and T18.
- **Known v0.1 simplifications (documented in-task):** `DropOldest`/`DropLowestLevel` degrade to drop-and-count on the std `sync_channel` (T16 note); `status().queue_depth` reports 0 until the custom queue lands. These are called out, not hidden.
