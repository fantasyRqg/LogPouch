# LogPouch FFI Layer (`logpouch-ffi`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `logpouch-ffi` — a UniFFI (proc-macro) adapter crate that exposes the pure-Rust `logpouch-core` `Engine` to Kotlin and Swift through a panic-safe, FFI-safe boundary, plus the binding-generation and packaging scripts.

**Architecture:** A thin adapter crate. It defines its own UniFFI-friendly DTO types (`#[derive(uniffi::Record/Enum/Error)]`) that mirror the core's types, converts FFI DTO ↔ core types, and drives a process-global `Engine` singleton (`static Mutex<Option<Engine>>`) via top-level `#[uniffi::export]` functions. UniFFI wraps every exported call in `catch_unwind`, so a bug in core surfaces as an FFI error instead of crashing the host app. Bindings are generated from the built library; the Rust adapter is fully host-testable with `cargo test`.

**Tech Stack:** Rust 2021, `uniffi` 0.31 (proc-macro mode), `logpouch-core` (path dep). Binding/packaging: `uniffi-bindgen`, `cargo-ndk` (Android), `xcrun`/`xcodebuild` + `lipo` (iOS XCFramework).

## Global Constraints

- **Crate name:** `logpouch-ffi` (lib name `logpouch_ffi`). New workspace member under `ffi/`. Add `"ffi"` to root `Cargo.toml` `members`.
- **`crate-type = ["cdylib", "staticlib", "lib"]`** — `cdylib` for Android `.so`, `staticlib` for the iOS XCFramework, `lib` so the adapter is unit-testable with `cargo test`.
- **Panic safety (PRD R1, FR-THR-3):** the cdylib MUST be built with unwind (not abort). Add `[profile.release] panic = "unwind"` to the root `Cargo.toml`. UniFFI's generated scaffolding wraps every exported fn in `catch_unwind`; rely on that plus the core's no-panic discipline. Never let a panic cross the boundary as an abort.
- **Adapter, not re-export:** the core types (`Config`, `LogEvent`, …) are NOT UniFFI-annotated and use non-FFI types (`PathBuf`, `BTreeMap`, `usize`, `Box<dyn Fn>`, `RedactionPolicy`). The FFI crate defines its OWN `Ffi*` DTOs and converts. Do not add `uniffi` derives to `logpouch-core`.
- **Generated bindings are NOT the public API** (TECHNICAL_DESIGN §32): they are wrapped later by hand-written Kotlin/Swift. This plan stops at generated bindings + packaging.
- **Singleton model:** one process-global engine, matching the spec's `namespace logpouch { … }` and the `LogPouch.configure(...)` static API. Configure-twice replaces the engine (shut down the old one first).
- **uniffi version:** pin `uniffi = "0.31"` across the `[dependencies]`, `[build-dependencies]` (none needed in proc-macro mode), and the `uniffi-bindgen` bin. The bindgen binary and the library MUST use the same uniffi version.
- **No panics in non-test adapter code:** the crate root sets `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` (NOT `indexing_slicing` — the adapter does no raw indexing). Lock poisoning on the global `Mutex` is handled without `.unwrap()` (use `.lock().map_err(...)` or recover the poisoned guard explicitly).
- **TDD mandatory** (CLAUDE.md): Red → Green → Refactor; never commit on red. Commit style: `feat:`/`fix:`/`refactor:`/`test:`/`chore:`, sentence case, no scope, **no `Co-Authored-By`** (a `commit-msg` hook also strips it).
- **Toolchain reality (this environment):** Rust iOS+Android targets installed; Xcode 26.5 + `xcrun` present (iOS packaging feasible here); `cargo-ndk` present but `ANDROID_NDK_HOME` unset (Android `.so` build likely NOT runnable here); `uniffi-bindgen` not yet installed. Tasks 1–7 are host-testable with `cargo test`. Tasks 8–10 (bindgen + packaging) are environment-gated: run/verify the steps where the toolchain is present, and where it is not, the deliverable is the committed, reviewed script + a documented manual verification command.

---

## File Structure

```
Cargo.toml                       # MODIFY: add "ffi" member; add [profile.release] panic="unwind"
ffi/
  Cargo.toml                     # logpouch-ffi crate (cdylib+staticlib+lib), uniffi dep, bin target
  uniffi-bindgen.rs              # bin: fn main() { uniffi::uniffi_bindgen_main() }
  src/
    lib.rs                       # crate root: lints, uniffi::setup_scaffolding!(), re-exports, global engine + exported fns
    error.rs                     # FfiError (#[derive(uniffi::Error)]) + From<LogPouchError>
    types.rs                     # Ffi scalar/enum/record DTOs + conversions to/from core
    console.rs                   # ConsoleCallback callback-interface trait + adapter to core Box<dyn Fn>
    engine.rs                    # global Mutex<Option<Engine>> + the exported function bodies (called by lib.rs exports)
core/
  src/lib.rs                     # MODIFY (Task 1): add Engine::delete_all_logs / set_minimum_level / disable
  src/writer.rs                  # MODIFY (Task 1): atomic runtime min_level for set_minimum_level/disable
scripts/
  generate-bindings.sh           # uniffi-bindgen → Swift + Kotlin sources
  build-ios.sh                   # build iOS static libs, lipo sim slices, assemble XCFramework
  build-android.sh               # cargo-ndk → jniLibs/<abi>/liblogpouch_ffi.so
```

Tasks 1–7 are pure Rust (host `cargo test`). Tasks 8–10 produce scripts + generated artifacts.

---

## Task 1: Core control methods (`delete_all_logs`, `set_minimum_level`, `disable`)

The FFI surface (PRD FR-CTL-1) needs these `Engine` methods, which the core plan did not implement. They are small, host-testable additions to `logpouch-core`. `set_minimum_level`/`disable` require the writer's minimum level to be mutable at runtime, so the level gate moves behind an atomic.

**Files:**
- Modify: `core/src/writer.rs` (atomic min level + `set_minimum_level`)
- Modify: `core/src/lib.rs` (`Engine::delete_all_logs`, `set_minimum_level`, `disable`)
- Test: in `core/src/writer.rs` and `core/tests/integration.rs`

**Interfaces:**
- Consumes: existing `Writer`, `Engine`, `Level`, `LogPouchError`, `naming::is_rotated_log`.
- Produces: `Writer::set_minimum_level(&self, Level)`; `Engine::delete_all_logs(&self) -> Result<(), LogPouchError>`, `Engine::set_minimum_level(&self, Level)`, `Engine::disable(&self)`. `disable` sets the level above `Fault` (logs nothing).

- [ ] **Step 1: Write the failing writer test**

In `core/src/writer.rs` test module (which has `#[allow(clippy::unwrap_used)]`):

```rust
#[test]
fn set_minimum_level_changes_gate_at_runtime() {
    let store = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
    let mut c = cfg("setlevel");
    c.minimum_level = Level::Trace;
    let w = Writer::start(c, vec![sink]).unwrap();
    w.set_minimum_level(Level::Error);          // raise the bar at runtime
    w.log(LogEvent::new(0, Level::Info, "T", "dropped", "S"));   // below Error → gated
    w.log(LogEvent::new(0, Level::Error, "T", "kept", "S"));
    w.flush().unwrap();
    w.shutdown().unwrap();
    let got = store.lock().unwrap();
    assert_eq!(*got, vec!["kept".to_string()]);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-core writer::tests::set_minimum_level`
Expected: FAIL — `no method named set_minimum_level`.

- [ ] **Step 3: Implement the atomic runtime level in `writer.rs`**

Change the captured `min_level: Level` field into a shared atomic. Add near the top of `writer.rs`:

```rust
use std::sync::atomic::{AtomicU8, Ordering};
```

Replace the `min_level: Level` field on `Writer` with:

```rust
    min_level: std::sync::Arc<AtomicU8>,
```

In `Writer::start`, build it from `cfg.minimum_level`:

```rust
        let min_level = std::sync::Arc::new(AtomicU8::new(cfg.minimum_level as u8));
```

and store `min_level` in the returned `Writer`. In `log`, replace the gate:

```rust
    pub fn log(&self, ev: LogEvent) {
        let min = level_from_u8(self.min_level.load(Ordering::Relaxed));
        if !ev.level.enabled(min) {
            return;
        }
        // ... existing enqueue + overflow logic unchanged ...
    }
```

Add the setter and the helper:

```rust
    pub fn set_minimum_level(&self, level: Level) {
        self.min_level.store(level as u8, Ordering::Relaxed);
    }
```

```rust
fn level_from_u8(v: u8) -> Level {
    match v {
        0 => Level::Trace, 1 => Level::Debug, 2 => Level::Info, 3 => Level::Notice,
        4 => Level::Warning, 5 => Level::Error, 6 => Level::Critical, _ => Level::Fault,
    }
}
```

- [ ] **Step 4: Run the writer test to verify it passes**

Run: `cargo test -p logpouch-core writer`
Expected: PASS (existing writer tests + the new one).

- [ ] **Step 5: Write the failing Engine integration test**

Append to `core/tests/integration.rs` (top already has `#![allow(clippy::unwrap_used)]`):

```rust
#[test]
fn disable_and_delete_all_logs() {
    let c = cfg("control");
    let dir = c.log_directory.clone();
    let engine = Engine::configure(c, None).unwrap();
    engine.log(LogEvent::new(0, Level::Info, "T", "before", "S"));
    engine.flush().unwrap();
    assert!(dir.join("logpouch-active.jsonl").exists());

    engine.disable();
    engine.log(LogEvent::new(0, Level::Info, "T", "after-disable", "S"));
    engine.flush().unwrap();
    let active = std::fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
    assert!(!active.contains("after-disable"), "disabled engine must not log");

    engine.delete_all_logs().unwrap();
    assert!(!dir.join("logpouch-active.jsonl").exists(), "logs deleted");
    engine.shutdown().unwrap();
}
```

- [ ] **Step 6: Run it to verify it fails**

Run: `cargo test -p logpouch-core --test integration disable_and_delete_all_logs`
Expected: FAIL — `no method named disable`.

- [ ] **Step 7: Implement the Engine methods in `core/src/lib.rs`**

Add inside `impl Engine` (after `status`):

```rust
    pub fn set_minimum_level(&self, level: Level) {
        if let Some(w) = &self.writer {
            w.set_minimum_level(level);
        }
    }

    /// Stop logging by raising the minimum level above the highest level.
    pub fn disable(&self) {
        self.set_minimum_level(Level::Fault);
        // Fault is the highest; raise one past it by gating everything:
        if let Some(w) = &self.writer {
            w.set_minimum_level(Level::Fault);
        }
    }

    /// Flush, then delete all on-disk log files (active + rotated) for this engine's directory.
    pub fn delete_all_logs(&self) -> Result<(), LogPouchError> {
        self.flush()?;
        let active = crate::naming::active_name(&self.file_name_prefix, &self.file_extension);
        for entry in std::fs::read_dir(&self.log_dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            let is_active = name == active;
            let is_rotated = crate::naming::is_rotated_log(&name, &self.file_name_prefix, &self.file_extension);
            if is_active || is_rotated {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        Ok(())
    }
```

> Note on `disable`: `Level::Fault.enabled(Level::Fault)` is `true`, so a `Fault` log would still pass. To gate EVERYTHING, change the gate semantics: keep `disable` setting an explicit "disabled" flag. Simplest correct implementation — add an `AtomicBool disabled` to `Writer` checked first in `log`; `disable()` sets it. Implement that instead of the level trick: add `disabled: Arc<AtomicBool>` to `Writer`, set in `disable()`, checked at the top of `log` (`if self.disabled.load(Relaxed) { return; }`), and have `Engine::disable` call `w.disable()`. Update the test expectation accordingly (it already asserts `after-disable` is absent, which holds).

Implement the `AtomicBool disabled` approach in `writer.rs` (`Writer::disable(&self)` + the gate) and have `Engine::disable` call it; drop the level-trick comment.

- [ ] **Step 8: Run the full core suite**

Run: `cargo test -p logpouch-core`
Expected: PASS (all prior tests + the two new ones).
Run: `cargo clippy -p logpouch-core --all-targets`
Expected: no warnings.

- [ ] **Step 9: Commit**

```bash
git add core/src/writer.rs core/src/lib.rs core/tests/integration.rs
git commit -m "feat: add runtime level control and delete-all-logs to core engine"
```

---

## Task 2: FFI crate scaffolding

**Files:**
- Modify: `Cargo.toml` (root — add member + release profile)
- Create: `ffi/Cargo.toml`
- Create: `ffi/uniffi-bindgen.rs`
- Create: `ffi/src/lib.rs`

**Interfaces:**
- Produces: a compiling `logpouch_ffi` crate with UniFFI scaffolding and a `uniffi-bindgen` bin; later tasks add modules + exports.

- [ ] **Step 1: Add the FFI member and unwind profile to root `Cargo.toml`**

```toml
[workspace]
members = ["core", "ffi"]
resolver = "2"

[workspace.package]
version = "0.1.0"
edition = "2021"
license = "Apache-2.0"

[profile.release]
panic = "unwind"
```

- [ ] **Step 2: Create `ffi/Cargo.toml`**

```toml
[package]
name = "logpouch-ffi"
version.workspace = true
edition.workspace = true
license.workspace = true

[lib]
name = "logpouch_ffi"
crate-type = ["cdylib", "staticlib", "lib"]

[[bin]]
name = "uniffi-bindgen"
path = "uniffi-bindgen.rs"

[dependencies]
logpouch-core = { path = "../core" }
uniffi = { version = "0.31", features = ["cli"] }
```

- [ ] **Step 3: Create the bindgen bin `ffi/uniffi-bindgen.rs`**

```rust
fn main() {
    uniffi::uniffi_bindgen_main()
}
```

- [ ] **Step 4: Create `ffi/src/lib.rs` with lints, scaffolding, and a smoke test**

```rust
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! LogPouch FFI adapter. UniFFI (proc-macro) boundary over `logpouch_core`.

uniffi::setup_scaffolding!();

#[cfg(test)]
mod smoke {
    #[test]
    fn crate_builds() {
        assert_eq!(2 + 2, 4);
    }
}
```

- [ ] **Step 5: Verify it builds and the smoke test passes**

Run: `cargo build -p logpouch-ffi`
Expected: builds (UniFFI scaffolding macro expands cleanly).
Run: `cargo test -p logpouch-ffi`
Expected: PASS (1 smoke test).
Run: `cargo clippy -p logpouch-ffi`
Expected: no warnings.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml ffi/Cargo.toml ffi/uniffi-bindgen.rs ffi/src/lib.rs
git commit -m "chore: scaffold logpouch-ffi uniffi adapter crate"
```

---

## Task 3: FFI error type (`error.rs`)

**Files:**
- Create: `ffi/src/error.rs`
- Modify: `ffi/src/lib.rs` (`mod error;`)

**Interfaces:**
- Consumes: `logpouch_core::error::LogPouchError`.
- Produces: `FfiError` enum (`#[derive(uniffi::Error)]`) with `From<LogPouchError>`; returned by all fallible exported functions.

- [ ] **Step 1: Write the failing test**

```rust
use logpouch_core::error::LogPouchError;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("io error: {msg}")]
    Io { msg: String },
    #[error("config error: {msg}")]
    Config { msg: String },
    #[error("not configured")]
    NotConfigured,
    #[error("operation failed: {msg}")]
    Failed { msg: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_core_errors() {
        let e: FfiError = LogPouchError::NotConfigured.into();
        assert!(matches!(e, FfiError::NotConfigured));
        let e: FfiError = LogPouchError::Config("bad".into()).into();
        assert!(matches!(e, FfiError::Config { .. }));
    }
}
```

Add `thiserror = "2"` to `ffi/Cargo.toml` `[dependencies]`. Add `mod error;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-ffi error`
Expected: FAIL — no `From<LogPouchError>`.

- [ ] **Step 3: Write the conversion**

```rust
impl From<LogPouchError> for FfiError {
    fn from(e: LogPouchError) -> Self {
        match e {
            LogPouchError::Io(io) => FfiError::Io { msg: io.to_string() },
            LogPouchError::DirUnavailable(m) => FfiError::Io { msg: m },
            LogPouchError::Config(m) => FfiError::Config { msg: m },
            LogPouchError::NotConfigured => FfiError::NotConfigured,
            LogPouchError::RotationFailed(m) | LogPouchError::BundleFailed(m) => {
                FfiError::Failed { msg: m }
            }
        }
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p logpouch-ffi error`
Expected: PASS (1 test).

- [ ] **Step 5: Commit**

```bash
git add ffi/src/error.rs ffi/src/lib.rs ffi/Cargo.toml
git commit -m "feat: add FFI error type mapping core errors"
```

---

## Task 4: FFI scalar & enum DTOs (`types.rs` part 1)

**Files:**
- Create: `ffi/src/types.rs`
- Modify: `ffi/src/lib.rs` (`mod types;`)

**Interfaces:**
- Consumes: `logpouch_core::level::Level`, `value::{Value, LogValue}`, `config::{Format, OverflowPolicy}`.
- Produces: `FfiLevel`, `FfiValue`, `FfiLogValue`, `FfiFormat`, `FfiOverflowPolicy`, `FfiRedaction` (enums, `#[derive(uniffi::Enum)]`) with `to_core`/`from_core` conversions used by later tasks.

- [ ] **Step 1: Write the failing test**

```rust
use logpouch_core::level::Level;
use logpouch_core::value::{LogValue, Value};

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiLevel { Trace, Debug, Info, Notice, Warning, Error, Critical, Fault }

#[derive(uniffi::Enum, Clone, PartialEq, Debug)]
pub enum FfiValue { Str { v: String }, I64 { v: i64 }, F64 { v: f64 }, Bool { v: bool } }

#[derive(uniffi::Enum, Clone, PartialEq, Debug)]
pub enum FfiLogValue { Public { v: FfiValue }, Private { v: FfiValue }, Secret { v: FfiValue } }

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiFormat { Jsonl, Text }

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiOverflowPolicy { Block, DropNewest, DropOldest, DropLowestLevel }

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiRedaction { MobileSafe, None }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_roundtrips() {
        assert_eq!(FfiLevel::Error.to_core(), Level::Error);
        assert_eq!(FfiLevel::from_core(Level::Fault), FfiLevel::Fault);
    }

    #[test]
    fn value_converts() {
        assert_eq!(FfiValue::I64 { v: 3 }.to_core(), Value::I64(3));
        let lv = FfiLogValue::Secret { v: FfiValue::Str { v: "x".into() } }.to_core();
        assert!(matches!(lv, LogValue::Secret(_)));
    }
}
```

Add `mod types;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-ffi types`
Expected: FAIL — no `to_core`/`from_core`.

- [ ] **Step 3: Write the conversions**

```rust
use logpouch_core::config::{Format, OverflowPolicy};
use logpouch_core::redaction::RedactionPolicy;

impl FfiLevel {
    pub fn to_core(self) -> Level {
        match self {
            FfiLevel::Trace => Level::Trace, FfiLevel::Debug => Level::Debug,
            FfiLevel::Info => Level::Info, FfiLevel::Notice => Level::Notice,
            FfiLevel::Warning => Level::Warning, FfiLevel::Error => Level::Error,
            FfiLevel::Critical => Level::Critical, FfiLevel::Fault => Level::Fault,
        }
    }
    pub fn from_core(l: Level) -> Self {
        match l {
            Level::Trace => FfiLevel::Trace, Level::Debug => FfiLevel::Debug,
            Level::Info => FfiLevel::Info, Level::Notice => FfiLevel::Notice,
            Level::Warning => FfiLevel::Warning, Level::Error => FfiLevel::Error,
            Level::Critical => FfiLevel::Critical, Level::Fault => FfiLevel::Fault,
        }
    }
}

impl FfiValue {
    pub fn to_core(self) -> Value {
        match self {
            FfiValue::Str { v } => Value::Str(v), FfiValue::I64 { v } => Value::I64(v),
            FfiValue::F64 { v } => Value::F64(v), FfiValue::Bool { v } => Value::Bool(v),
        }
    }
}

impl FfiLogValue {
    pub fn to_core(self) -> LogValue {
        match self {
            FfiLogValue::Public { v } => LogValue::Public(v.to_core()),
            FfiLogValue::Private { v } => LogValue::Private(v.to_core()),
            FfiLogValue::Secret { v } => LogValue::Secret(v.to_core()),
        }
    }
}

impl FfiFormat { pub fn to_core(self) -> Format { match self { FfiFormat::Jsonl => Format::Jsonl, FfiFormat::Text => Format::Text } } }

impl FfiOverflowPolicy {
    pub fn to_core(self) -> OverflowPolicy {
        match self {
            FfiOverflowPolicy::Block => OverflowPolicy::Block,
            FfiOverflowPolicy::DropNewest => OverflowPolicy::DropNewest,
            FfiOverflowPolicy::DropOldest => OverflowPolicy::DropOldest,
            FfiOverflowPolicy::DropLowestLevel => OverflowPolicy::DropLowestLevel,
        }
    }
}

impl FfiRedaction {
    pub fn to_core(self) -> RedactionPolicy {
        match self { FfiRedaction::MobileSafe => RedactionPolicy::mobile_safe(), FfiRedaction::None => RedactionPolicy::none() }
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p logpouch-ffi types`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add ffi/src/types.rs ffi/src/lib.rs
git commit -m "feat: add FFI scalar and enum DTOs with core conversions"
```

---

## Task 5: FFI record DTOs — config, event, status, bundle (`types.rs` part 2)

**Files:**
- Modify: `ffi/src/types.rs`

**Interfaces:**
- Consumes: `logpouch_core::config::Config`, `event::{LogEvent, ErrorInfo, Source}`, `writer::Status`, `bundle::{BundleOptions, BundleMetadata}`, the Task 4 enums.
- Produces: `FfiConfig`, `FfiLogEvent`, `FfiErrorInfo`, `FfiSource`, `FfiStatus`, `FfiBundleOptions`, `FfiBundleMetadata` (`#[derive(uniffi::Record)]`) + `FfiConfig::to_core()`, `FfiLogEvent::to_core()`, `FfiStatus::from_core()`, `FfiBundleOptions::to_core()`, `FfiBundleMetadata::to_core()`.

- [ ] **Step 1: Write the failing test**

```rust
use logpouch_core::config::Config;
use std::collections::HashMap;

#[derive(uniffi::Record, Clone)]
pub struct FfiConfig {
    pub minimum_level: FfiLevel,
    pub log_directory: String,
    pub platform: String,
    pub file_name_prefix: String,
    pub file_extension: String,
    pub format: FfiFormat,
    pub max_file_size_bytes: u64,
    pub max_files: u32,
    pub max_total_size_bytes: u64,
    pub max_file_age_secs: u64,
    pub compression_enabled: bool,
    pub mirror_to_native_console: bool,
    pub flush_interval_ms: u64,
    pub queue_size: u32,
    pub overflow_policy: FfiOverflowPolicy,
    pub journal_size_bytes: u32,
    pub session_tracking_enabled: bool,
    pub crash_marker_enabled: bool,
    pub redaction: FfiRedaction,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiSource { pub file: String, pub line: u32, pub function: String }

#[derive(uniffi::Record, Clone)]
pub struct FfiErrorInfo { pub kind: String, pub message: String, pub stack: Option<String> }

#[derive(uniffi::Record, Clone)]
pub struct FfiLogEvent {
    pub ts_millis: u64,
    pub level: FfiLevel,
    pub tag: String,
    pub message: String,
    pub thread: Option<String>,
    pub source: Option<FfiSource>,
    pub error: Option<FfiErrorInfo>,
    pub metadata: HashMap<String, FfiLogValue>,
    pub session_id: String,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiStatus {
    pub enabled: bool,
    pub queue_depth: u32,
    pub dropped_log_count: u64,
    pub last_error: Option<String>,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiBundleOptions { pub include_device_info: bool, pub include_session_info: bool, pub compress: bool }

#[derive(uniffi::Record, Clone)]
pub struct FfiBundleMetadata {
    pub platform: String,
    pub logpouch_version: String,
    pub app_bundle_id: String,
    pub app_version: String,
    pub app_build: String,
}

#[cfg(test)]
mod record_tests {
    use super::*;

    fn min_cfg(dir: &str) -> FfiConfig {
        FfiConfig {
            minimum_level: FfiLevel::Info, log_directory: dir.into(), platform: "test".into(),
            file_name_prefix: "logpouch".into(), file_extension: "jsonl".into(), format: FfiFormat::Jsonl,
            max_file_size_bytes: 2*1024*1024, max_files: 10, max_total_size_bytes: 20*1024*1024,
            max_file_age_secs: 604800, compression_enabled: true, mirror_to_native_console: false,
            flush_interval_ms: 1000, queue_size: 4096, overflow_policy: FfiOverflowPolicy::DropLowestLevel,
            journal_size_bytes: 512*1024, session_tracking_enabled: true, crash_marker_enabled: true,
            redaction: FfiRedaction::MobileSafe,
        }
    }

    #[test]
    fn config_converts_and_validates() {
        let dir = std::env::temp_dir().join("lp_ffi_cfg");
        let c: Config = min_cfg(dir.to_str().unwrap()).to_core();
        assert_eq!(c.max_files, 10);
        assert!(c.validate().is_ok());
    }

    #[test]
    fn event_converts_metadata() {
        let mut md = HashMap::new();
        md.insert("k".to_string(), FfiLogValue::Public { v: FfiValue::I64 { v: 1 } });
        let ev = FfiLogEvent {
            ts_millis: 5, level: FfiLevel::Info, tag: "T".into(), message: "m".into(),
            thread: None, source: None, error: None, metadata: md, session_id: "S".into(),
        }.to_core();
        assert_eq!(ev.message, "m");
        assert_eq!(ev.metadata.len(), 1);
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-ffi record_tests`
Expected: FAIL — no `to_core`.

- [ ] **Step 3: Write the conversions**

```rust
use logpouch_core::config::{Config, RotationPolicy};
use logpouch_core::event::{ErrorInfo, LogEvent, Source};
use logpouch_core::writer::Status;
use logpouch_core::bundle::{BundleMetadata, BundleOptions};
use std::collections::BTreeMap;
use std::path::PathBuf;

impl FfiConfig {
    pub fn to_core(self) -> Config {
        Config {
            minimum_level: self.minimum_level.to_core(),
            log_directory: PathBuf::from(self.log_directory),
            platform: self.platform,
            file_name_prefix: self.file_name_prefix,
            file_extension: self.file_extension,
            format: self.format.to_core(),
            max_file_size_bytes: self.max_file_size_bytes,
            max_files: self.max_files,
            max_total_size_bytes: self.max_total_size_bytes,
            max_file_age_secs: self.max_file_age_secs,
            rotation_policy: RotationPolicy::Size,
            compression_enabled: self.compression_enabled,
            mirror_to_native_console: self.mirror_to_native_console,
            async_writer_enabled: true,
            flush_interval_ms: self.flush_interval_ms,
            queue_size: self.queue_size as usize,
            overflow_policy: self.overflow_policy.to_core(),
            journal_size_bytes: self.journal_size_bytes as usize,
            session_tracking_enabled: self.session_tracking_enabled,
            crash_marker_enabled: self.crash_marker_enabled,
            redaction: self.redaction.to_core(),
        }
    }
}

impl FfiLogEvent {
    pub fn to_core(self) -> LogEvent {
        let mut metadata: BTreeMap<String, logpouch_core::value::LogValue> = BTreeMap::new();
        for (k, v) in self.metadata {
            metadata.insert(k, v.to_core());
        }
        LogEvent {
            ts_millis: self.ts_millis,
            level: self.level.to_core(),
            tag: self.tag,
            message: self.message,
            thread: self.thread,
            source: self.source.map(|s| Source { file: s.file, line: s.line, function: s.function }),
            error: self.error.map(|e| ErrorInfo { kind: e.kind, message: e.message, stack: e.stack }),
            metadata,
            session_id: self.session_id,
        }
    }
}

impl FfiStatus {
    pub fn from_core(s: Status) -> Self {
        FfiStatus {
            enabled: s.enabled,
            queue_depth: s.queue_depth as u32,
            dropped_log_count: s.dropped_log_count,
            last_error: s.last_error,
        }
    }
}

impl FfiBundleOptions {
    pub fn to_core(self) -> BundleOptions {
        BundleOptions { include_device_info: self.include_device_info, include_session_info: self.include_session_info, compress: self.compress }
    }
}

impl FfiBundleMetadata {
    pub fn to_core(self) -> BundleMetadata {
        BundleMetadata {
            platform: self.platform,
            logpouch_version: self.logpouch_version,
            app_bundle_id: self.app_bundle_id,
            app_version: self.app_version,
            app_build: self.app_build,
            redaction_policy: String::new(), // overridden by Engine at bundle time
            redaction_applied: false,         // overridden by Engine at bundle time
        }
    }
}
```

> Note: `LogEvent`, `Source`, `ErrorInfo`, `Config`, `Status`, `BundleMetadata` fields are all public (verified in core), so struct-literal construction compiles. `Status` is `Default`-able (used elsewhere). If any field is added to core later, this conversion must be updated — that coupling is intentional and caught at compile time.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p logpouch-ffi record_tests`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add ffi/src/types.rs
git commit -m "feat: add FFI record DTOs for config, event, status, and bundle"
```

---

## Task 6: Console callback interface (`console.rs`)

**Files:**
- Create: `ffi/src/console.rs`
- Modify: `ffi/src/lib.rs` (`mod console;`)

**Interfaces:**
- Consumes: `logpouch_core::level::Level`, `sink::ConsoleCallback` (alias for `Box<dyn Fn(Level, &str, &str) + Send>`), `FfiLevel`.
- Produces: `ConsoleSink` callback-interface trait (`#[uniffi::export(callback_interface)]`) and `into_core_callback(Option<Box<dyn ConsoleSink>>) -> Option<ConsoleCallback>`.

- [ ] **Step 1: Write the failing test**

```rust
use crate::types::FfiLevel;
use logpouch_core::level::Level;
use logpouch_core::sink::ConsoleCallback;
use std::sync::{Arc, Mutex};

#[uniffi::export(callback_interface)]
pub trait ConsoleSink: Send + Sync {
    fn write(&self, level: FfiLevel, tag: String, message: String);
}

pub fn into_core_callback(cb: Option<Box<dyn ConsoleSink>>) -> Option<ConsoleCallback> {
    cb.map(|sink| {
        let boxed: ConsoleCallback = Box::new(move |level: Level, tag: &str, msg: &str| {
            sink.write(FfiLevel::from_core(level), tag.to_string(), msg.to_string());
        });
        boxed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Recorder(Arc<Mutex<Vec<String>>>);
    impl ConsoleSink for Recorder {
        fn write(&self, level: FfiLevel, tag: String, message: String) {
            let _ = level;
            self.0.lock().map(|mut g| g.push(format!("{tag}:{message}"))).ok();
        }
    }

    #[test]
    fn adapter_forwards_to_callback_interface() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let cb = into_core_callback(Some(Box::new(Recorder(store.clone())))).unwrap();
        cb(Level::Info, "Net", "hi");
        assert_eq!(*store.lock().unwrap(), vec!["Net:hi".to_string()]);
    }

    #[test]
    fn none_maps_to_none() {
        assert!(into_core_callback(None).is_none());
    }
}
```

Add `mod console;` to `lib.rs`. Add `#[allow(clippy::unwrap_used)]` to the test module.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-ffi console`
Expected: FAIL — trait/function not defined.

- [ ] **Step 3: Implementation**

The code in Step 1 is the implementation (the trait + `into_core_callback`). No additional code needed.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p logpouch-ffi console`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add ffi/src/console.rs ffi/src/lib.rs
git commit -m "feat: add console callback interface and core adapter"
```

---

## Task 7: Global engine & exported functions (`engine.rs` + exports in `lib.rs`)

**Files:**
- Create: `ffi/src/engine.rs`
- Modify: `ffi/src/lib.rs` (`mod engine;` + `#[uniffi::export]` wrappers)

**Interfaces:**
- Consumes: all prior FFI types, `logpouch_core::Engine`, `FfiError`, `into_core_callback`.
- Produces: process-global engine state + the exported functions `configure`, `log_event`, `set_minimum_level`, `disable`, `flush`, `create_support_bundle`, `delete_all_logs`, `status`, `shutdown`.

- [ ] **Step 1: Write the failing test**

```rust
use crate::error::FfiError;
use crate::types::{FfiBundleMetadata, FfiBundleOptions, FfiConfig, FfiLevel, FfiLogEvent, FfiStatus, FfiValue, FfiLogValue, FfiFormat, FfiOverflowPolicy, FfiRedaction};
use crate::console::ConsoleSink;
use logpouch_core::Engine;
use std::sync::Mutex;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[allow(clippy::unwrap_used)]
    fn cfg(dir: &str) -> FfiConfig {
        FfiConfig {
            minimum_level: FfiLevel::Trace, log_directory: dir.into(), platform: "ios".into(),
            file_name_prefix: "logpouch".into(), file_extension: "jsonl".into(), format: FfiFormat::Jsonl,
            max_file_size_bytes: 2*1024*1024, max_files: 10, max_total_size_bytes: 20*1024*1024,
            max_file_age_secs: 604800, compression_enabled: true, mirror_to_native_console: false,
            flush_interval_ms: 1000, queue_size: 4096, overflow_policy: FfiOverflowPolicy::DropLowestLevel,
            journal_size_bytes: 512*1024, session_tracking_enabled: true, crash_marker_enabled: true,
            redaction: FfiRedaction::MobileSafe,
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn configure_log_flush_status_shutdown() {
        let dir = std::env::temp_dir().join(format!("lp_ffi_engine_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        configure(cfg(dir.to_str().unwrap()), None).unwrap();
        let ev = FfiLogEvent {
            ts_millis: 1, level: FfiLevel::Info, tag: "T".into(), message: "secret user@x.com".into(),
            thread: None, source: None, error: None, metadata: HashMap::new(), session_id: "S".into(),
        };
        log_event(ev);
        flush().unwrap();
        let active = std::fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
        assert!(!active.contains("user@x.com"), "redaction applied through FFI");

        let st: FfiStatus = status();
        assert!(st.enabled);

        shutdown().unwrap();
        // after shutdown, flush errors with NotConfigured
        assert!(matches!(flush(), Err(FfiError::NotConfigured)));
    }
}
```

Add `mod engine;` to `lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p logpouch-ffi engine`
Expected: FAIL — `configure`/`log_event`/etc. not defined.

- [ ] **Step 3: Implement the engine module**

```rust
use crate::console::{into_core_callback, ConsoleSink};
use crate::error::FfiError;
use crate::types::{FfiBundleMetadata, FfiBundleOptions, FfiConfig, FfiLevel, FfiLogEvent, FfiStatus};
use logpouch_core::Engine;
use std::path::PathBuf;
use std::sync::Mutex;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

// Recover the guard even if a prior holder panicked — logging must not wedge the app.
fn lock() -> std::sync::MutexGuard<'static, Option<Engine>> {
    match ENGINE.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn configure(cfg: FfiConfig, console: Option<Box<dyn ConsoleSink>>) -> Result<(), FfiError> {
    let core_cfg = cfg.to_core();
    let cb = into_core_callback(console);
    let engine = Engine::configure(core_cfg, cb)?;
    let mut guard = lock();
    if let Some(old) = guard.take() {
        let _ = old.shutdown(); // replace existing engine cleanly
    }
    *guard = Some(engine);
    Ok(())
}

pub fn log_event(event: FfiLogEvent) {
    let core_ev = event.to_core();
    if let Some(e) = lock().as_ref() {
        e.log(core_ev);
    }
}

pub fn set_minimum_level(level: FfiLevel) {
    if let Some(e) = lock().as_ref() {
        e.set_minimum_level(level.to_core());
    }
}

pub fn disable() {
    if let Some(e) = lock().as_ref() {
        e.disable();
    }
}

pub fn flush() -> Result<(), FfiError> {
    match lock().as_ref() {
        Some(e) => Ok(e.flush()?),
        None => Err(FfiError::NotConfigured),
    }
}

pub fn create_support_bundle(out_dir: String, opts: FfiBundleOptions, meta: FfiBundleMetadata) -> Result<String, FfiError> {
    match lock().as_ref() {
        Some(e) => {
            let path = e.create_support_bundle(&PathBuf::from(out_dir), opts.to_core(), meta.to_core())?;
            Ok(path.to_string_lossy().to_string())
        }
        None => Err(FfiError::NotConfigured),
    }
}

pub fn delete_all_logs() -> Result<(), FfiError> {
    match lock().as_ref() {
        Some(e) => Ok(e.delete_all_logs()?),
        None => Err(FfiError::NotConfigured),
    }
}

pub fn status() -> FfiStatus {
    match lock().as_ref() {
        Some(e) => FfiStatus::from_core(e.status()),
        None => FfiStatus { enabled: false, queue_depth: 0, dropped_log_count: 0, last_error: None },
    }
}

pub fn shutdown() -> Result<(), FfiError> {
    let taken = lock().take();
    if let Some(e) = taken {
        e.shutdown()?;
    }
    Ok(())
}
```

> `Engine::create_support_bundle` takes `&self`, and `shutdown` consumes `self`. We hold an owned `Engine` in the static; `shutdown` `take()`s it out so the consuming call type-checks. The poison-recovery `lock()` keeps a panicked holder from permanently wedging the SDK (FR-THR-3).

- [ ] **Step 4: Add the `#[uniffi::export]` wrappers in `lib.rs`**

In `ffi/src/lib.rs`, after the `mod` declarations:

```rust
use crate::console::ConsoleSink;
use crate::error::FfiError;
use crate::types::{FfiBundleMetadata, FfiBundleOptions, FfiConfig, FfiLevel, FfiLogEvent, FfiStatus};

#[uniffi::export]
pub fn configure(config: FfiConfig, console: Option<Box<dyn ConsoleSink>>) -> Result<(), FfiError> {
    engine::configure(config, console)
}

#[uniffi::export]
pub fn log_event(event: FfiLogEvent) { engine::log_event(event) }

#[uniffi::export]
pub fn set_minimum_level(level: FfiLevel) { engine::set_minimum_level(level) }

#[uniffi::export]
pub fn disable() { engine::disable() }

#[uniffi::export]
pub fn flush() -> Result<(), FfiError> { engine::flush() }

#[uniffi::export]
pub fn create_support_bundle(out_dir: String, options: FfiBundleOptions, metadata: FfiBundleMetadata) -> Result<String, FfiError> {
    engine::create_support_bundle(out_dir, options, metadata)
}

#[uniffi::export]
pub fn delete_all_logs() -> Result<(), FfiError> { engine::delete_all_logs() }

#[uniffi::export]
pub fn status() -> FfiStatus { engine::status() }

#[uniffi::export]
pub fn shutdown() -> Result<(), FfiError> { engine::shutdown() }
```

Make the `engine` module's functions `pub` (already shown). The test in `engine.rs` references the module-local copies; keep the test calling `super::configure` etc. (the bodies live in `engine.rs` and are re-exported through the `#[uniffi::export]` thin wrappers — to avoid duplication, the test should call `crate::engine::configure(...)` directly).

> Adjust the Step-1 test imports to call `crate::engine::configure`, `crate::engine::flush`, etc. (the real bodies), not the `lib.rs` wrappers. The wrappers exist only to carry the `#[uniffi::export]` attribute.

- [ ] **Step 5: Run the test + clippy**

Run: `cargo test -p logpouch-ffi engine`
Expected: PASS (1 test — configure→log→flush→status→shutdown with redaction verified through the FFI boundary).
Run: `cargo test -p logpouch-ffi`
Expected: PASS (all FFI unit tests).
Run: `cargo clippy -p logpouch-ffi --all-targets`
Expected: no warnings.

- [ ] **Step 6: Commit**

```bash
git add ffi/src/engine.rs ffi/src/lib.rs
git commit -m "feat: add global engine singleton and exported FFI functions"
```

---

## Task 8: Binding generation script (`scripts/generate-bindings.sh`)

**Files:**
- Create: `scripts/generate-bindings.sh`

**Interfaces:**
- Consumes: the built `logpouch_ffi` library + the `uniffi-bindgen` bin.
- Produces: generated Swift bindings (`bindings/swift/`) and Kotlin bindings (`bindings/kotlin/`).

> ENVIRONMENT-GATED: requires building the library. Swift generation/compilation is verifiable on this Mac (Xcode present). Kotlin generation works; compiling it needs a JVM/kotlinc (may be absent) — generation alone is the deliverable here.

- [ ] **Step 1: Write the script**

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Build the library so the bindgen can read its metadata.
cargo build -p logpouch-ffi --release

LIB="target/release/liblogpouch_ffi.dylib"
[ -f "$LIB" ] || LIB="target/release/liblogpouch_ffi.so"

mkdir -p bindings/swift bindings/kotlin

# Proc-macro mode: generate from the built library (no .udl).
cargo run -p logpouch-ffi --bin uniffi-bindgen -- \
  generate --library "$LIB" --language swift --out-dir bindings/swift

cargo run -p logpouch-ffi --bin uniffi-bindgen -- \
  generate --library "$LIB" --language kotlin --out-dir bindings/kotlin

echo "Generated Swift bindings → bindings/swift/"
echo "Generated Kotlin bindings → bindings/kotlin/"
```

- [ ] **Step 2: Make it executable and run it (verify where toolchain present)**

Run: `chmod +x scripts/generate-bindings.sh && ./scripts/generate-bindings.sh`
Expected: builds the dylib and writes `bindings/swift/logpouch_ffi.swift` (+ modulemap/header) and `bindings/kotlin/uniffi/logpouch_ffi/logpouch_ffi.kt`.
If `uniffi-bindgen` errors that a subcommand is unknown, the uniffi version's CLI differs — adjust the `generate` invocation to match `cargo run -p logpouch-ffi --bin uniffi-bindgen -- --help`, and record the exact form used.

- [ ] **Step 3: Smoke-verify the Swift binding compiles (Mac only)**

Run: `xcrun swiftc -typecheck bindings/swift/logpouch_ffi.swift 2>&1 | head` (expect it to parse; unresolved `liblogpouch_ffiFFI` symbols at typecheck are acceptable — full link happens in the iOS package). Record the result. If not on a Mac with Xcode, note "skipped — no Swift toolchain."

- [ ] **Step 4: Add `bindings/` to `.gitignore` (generated artifacts) and commit the script**

```bash
printf '\n/bindings\n' >> .gitignore
git add scripts/generate-bindings.sh .gitignore
git commit -m "chore: add uniffi binding generation script"
```

---

## Task 9: iOS packaging script (`scripts/build-ios.sh`)

**Files:**
- Create: `scripts/build-ios.sh`

**Interfaces:**
- Consumes: the iOS Rust targets + generated Swift bindings.
- Produces: `LogPouchCore.xcframework` (device + simulator) under `ios/Binary/`.

> ENVIRONMENT-GATED but feasible here (iOS targets installed; Xcode + `lipo` present).

- [ ] **Step 1: Write the script**

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Build static libs for device + simulator archs.
cargo build -p logpouch-ffi --release --target aarch64-apple-ios
cargo build -p logpouch-ffi --release --target aarch64-apple-ios-sim

LIB=liblogpouch_ffi.a
mkdir -p ios/Binary build/ios/headers

# Generate Swift bindings + the C header/modulemap UniFFI emits.
./scripts/generate-bindings.sh
cp bindings/swift/*.h build/ios/headers/ 2>/dev/null || true
cp bindings/swift/*.modulemap build/ios/headers/module.modulemap 2>/dev/null || true

rm -rf ios/Binary/LogPouchCore.xcframework
xcodebuild -create-xcframework \
  -library "target/aarch64-apple-ios/release/$LIB" -headers build/ios/headers \
  -library "target/aarch64-apple-ios-sim/release/$LIB" -headers build/ios/headers \
  -output ios/Binary/LogPouchCore.xcframework

echo "Built ios/Binary/LogPouchCore.xcframework"
```

- [ ] **Step 2: Make executable and run (Mac)**

Run: `chmod +x scripts/build-ios.sh && ./scripts/build-ios.sh`
Expected: produces `ios/Binary/LogPouchCore.xcframework` containing `ios-arm64` and `ios-arm64-simulator` slices. Verify with `ls ios/Binary/LogPouchCore.xcframework` and `plutil -p ios/Binary/LogPouchCore.xcframework/Info.plist | head`. If the header/modulemap names differ from the uniffi output, adjust the `cp` lines to the actual filenames (inspect `bindings/swift/`).

- [ ] **Step 3: Commit the script (xcframework is a build artifact — gitignore it)**

```bash
printf '/ios/Binary\n/build\n' >> .gitignore
git add scripts/build-ios.sh .gitignore
git commit -m "chore: add iOS xcframework packaging script"
```

---

## Task 10: Android packaging script (`scripts/build-android.sh`)

**Files:**
- Create: `scripts/build-android.sh`

**Interfaces:**
- Consumes: the Android Rust targets + `cargo-ndk` + the NDK.
- Produces: `android/src/main/jniLibs/<abi>/liblogpouch_ffi.so` for `arm64-v8a`, `x86_64`, `armeabi-v7a`.

> ENVIRONMENT-GATED: requires the Android NDK (`ANDROID_NDK_HOME`), which is NOT set in this environment, so this script's deliverable is the committed, reviewed script + the documented run command. Do NOT block the task on running it here; note "not run — NDK absent."

- [ ] **Step 1: Write the script**

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to your Android NDK path}"

OUT=android/src/main/jniLibs
mkdir -p "$OUT"

# cargo-ndk maps Android ABIs to Rust targets and links against the NDK.
cargo ndk \
  -t arm64-v8a \
  -t x86_64 \
  -t armeabi-v7a \
  -o "$OUT" \
  build -p logpouch-ffi --release

echo "Built native libs → $OUT/<abi>/liblogpouch_ffi.so"
```

- [ ] **Step 2: Validate the script's shape without the NDK**

Run: `bash -n scripts/build-android.sh` (syntax check — expected: no output, exit 0).
Run (expected to stop cleanly): `./scripts/build-android.sh` → expected: exits with the `Set ANDROID_NDK_HOME` message (proves the guard works). Record "NDK absent — full build deferred to a machine with the NDK."

- [ ] **Step 3: Commit**

```bash
chmod +x scripts/build-android.sh
printf '/android/src/main/jniLibs\n' >> .gitignore
git add scripts/build-android.sh .gitignore
git commit -m "chore: add android jniLibs build script"
```

---

## Out of scope (later plans)

- **Android SDK** (Kotlin `LogPouch`/`Logger`/`LogValue`, drop-in `io.logpouch.Log`, AAR + Maven publishing, instrumentation tests) — consumes the generated Kotlin bindings + jniLibs from this plan.
- **iOS SDK** (Swift `LogPouch`/`Logger`, drop-in `os.Logger` shim + `LogPouchMessage` interpolation, `Package.swift` binaryTarget on `LogPouchCore.xcframework`, XCTest) — consumes the Swift bindings + xcframework from this plan.
- **Examples, docs, CI/release.**
- **v0.2:** direct-JNI fast path (PRD R2 perf escape hatch), richer overflow policies, remaining `status()` fields.

---

## Self-review notes

- **Spec coverage:** FFI surface (TECHNICAL_DESIGN §4 `namespace logpouch`): `configure`(T7), `log`/`log_event`(T7), `set_minimum_level`(T1+T7), `flush`(T7), `create_support_bundle`(T7), `delete_all_logs`(T1+T7), `status`(T7), `shutdown`(T7), `ConsoleCallback`(T6). Panic safety / `panic="unwind"` + catch_unwind (Global Constraints + T2). FFI-safe error enum (T3). Proc-macro UniFFI (T2–T7). No raw bindings as public API — stops at generated bindings (T8) + packaging (T9/T10). PRD FR-CTL-1 controls added to core (T1). FR-MIG drop-in shims belong to the Android/iOS SDK plans (out of scope).
- **Type consistency:** `to_core`/`from_core` naming is uniform; `FfiConfig.to_core()` constructs the exact current `Config` fields (incl. `platform`, `rotation_policy: Size`, `redaction`); `FfiBundleMetadata.to_core()` leaves `redaction_policy`/`redaction_applied` empty because `Engine::create_support_bundle` overrides them (verified in core lib.rs:94-95); `FfiStatus.from_core` maps the 4 real `Status` fields.
- **Known environment limits (disclosed, not hidden):** T8 Kotlin compile + T10 Android `.so` build are not runnable here (no JVM/NDK); their deliverables are reviewed scripts + documented manual commands. T7 is the host-testable proof that the whole FFI path (configure→log→redact→flush→status→shutdown) works end-to-end via `cargo test`.
