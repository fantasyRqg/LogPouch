# LogPouch — Technical Design

**Version:** 0.1 (draft)
**Status:** Proposed
**Last updated:** 2026-06-25
**Audience:** Engineers implementing the SDK. Build-ready blueprint.
**Companion doc:** [`PRD.md`](./PRD.md) (requirement IDs `FR-*` referenced throughout)

This design synthesizes the spec with two studied implementations:
- **`cm-logger`** (`/Users/qran/work/lg-chi-color-master-android/logger`) — source of the
  mmap-journal crash-safety design, startup reconciliation, two-phase retention,
  compress-on-rotation.
- **spdlog** (`/Users/qran/playground/spdlog`) — source of the sink abstraction,
  MPMC-queue + timeout-driven writer, overflow policies & counters, graceful
  terminate, backtracer ring buffer, dup-filter.

---

## 1. System architecture

```
┌─────────────────────────────────────────────────────────────────┐
│  Public API   (hand-written, idiomatic)                           │
│   Android: LogPouch.kt / Logger.kt (Kotlin, Java-compatible)      │
│   iOS:     LogPouch.swift / Logger.swift (Swift, async surface)   │
│     · level gate (skip disabled levels before any work)           │
│     · async/suspend wrappers dispatch blocking FFI to bg queue    │
├─────────────────────────────────────────────────────────────────┤
│  Platform wrapper                                                 │
│   · file-path resolution (filesDir / Application Support)         │
│   · console sink (Logcat / OSLog)                                 │
│   · device/app metadata collection for bundles                    │
├─────────────────────────────────────────────────────────────────┤
│  FFI layer  (UniFFI-generated; never the public API)              │
│   · catch_unwind on every entry · FFI-safe error enum             │
├─────────────────────────────────────────────────────────────────┤
│  Rust core  (logpouch-core)                                       │
│   config · event · level · redaction · formatter ─┐               │
│   bounded MPMC queue → writer thread:             │               │
│     redact → format → mmap journal → drain to file│               │
│     → rotation → retention → compression          │               │
│   sinks (file, console-callback) · bundle · session/crash         │
└─────────────────────────────────────────────────────────────────┘
```

**Design rule:** the core is fully synchronous and owns its own writer thread.
Async on the platforms is achieved by dispatching blocking FFI calls to a
background dispatcher/queue — **no async runtime crosses FFI.**

### Layered write path (the central data flow)

```
log(level, tag, msg, metadata, error?)
 1. WRAPPER level gate ........... disabled? return immediately (FR-LOG-6)
 2. FFI enqueue LogEvent ......... non-blocking; bounded queue + overflow policy
 3. WRITER THREAD (dequeue_for = flush_interval_ms):
      a. redact(event) .......... value-tags + optional regex body scan (core)
      b. format(event) .......... JSONL (default) or text
      c. journal.append(bytes) .. mmap ring + CRC32 (durable, no per-line fsync)
      d. drain → active file .... append + fsync, reset journal offset
      e. rotate? ................ size check → rename → compress old → .gz
      f. retention .............. age → count → total-bytes, oldest-first
      g. fan-out → console sink . Logcat/OSLog (redacted)
 4. expedited flush on error/critical/fault (FR-DUR-3)
 (breadcrumb ring buffer flushed on error/fault — optional, v0.2)
```

---

## 2. Repository layout

```
logpouch/
  Cargo.toml                 # workspace: core + ffi
  Package.swift              # SwiftPM: iOS sources + binary XCFramework target
  LogPouch.podspec
  core/                      # logpouch-core (no_std-friendly where practical)
    src/{lib,event,level,formatter,writer,journal,rotation,retention,
         redaction,bundle,sink,session,config,error,status}.rs
  ffi/                       # logpouch-ffi (cdylib/staticlib)
    src/lib.rs
    logpouch.udl             # UniFFI interface
  android/                   # io.logpouch:logpouch-android (AAR)
    src/main/java/io/logpouch/{LogPouch,Logger,LogLevel,LogPouchConfig,
                               Redaction,LogValue,SupportBundle,LogPouchStatus}.kt
    src/main/jniLibs/<abi>/  # bundled .so per ABI
  ios/Sources/LogPouch/{LogPouch,Logger,LogLevel,LogPouchConfig,
                        Redaction,LogValue,SupportBundle}.swift
  ios/Binary/LogPouchCore.xcframework
  examples/{android-demo,ios-demo}
  scripts/{build-core,build-android,build-ios,generate-bindings,
           package-xcframework,release}.sh
  docs/
```

A single Cargo workspace builds `core` (pure logic, fully unit-testable on the
host) and `ffi` (the binding shim). The `core` crate has **no FFI or platform
dependencies** so it runs and tests natively on macOS/Linux.

---

## 3. Rust core module contracts

Concrete signatures below are the contract; bodies are implementation detail.
Everything returns `Result<_, LogPouchError>` — **no `unwrap`/`expect`/`panic!`
in non-test code** (enforced by `#![deny(clippy::unwrap_used, clippy::expect_used,
clippy::panic)]`).

### 3.1 `level.rs`

```rust
#[repr(u8)]
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level { Trace=0, Debug=1, Info=2, Notice=3, Warning=4, Error=5, Critical=6, Fault=7 }

impl Level {
    pub fn as_str(self) -> &'static str;            // "info", "fault", ...
    pub fn enabled(self, min: Level) -> bool { self >= min }
}
```

Level filtering is an integer comparison. The wrapper caches `min_level` to gate
*before* the FFI call (FR-LOG-6).

### 3.2 `event.rs`

```rust
pub struct LogEvent {
    pub ts_millis: u64,          // wall clock, captured at enqueue
    pub level: Level,
    pub tag: String,             // tag (Android) / category (iOS)
    pub message: String,
    pub thread: Option<String>,
    pub source: Option<Source>,  // {file, line, function}
    pub error: Option<ErrorInfo>,// {type, message, stack}
    pub metadata: BTreeMap<String, LogValue>,   // BTreeMap → deterministic order
    pub session_id: String,
}

pub enum LogValue {
    Public(Value),   // raw
    Private(Value),  // <redacted> or stable hash
    Secret(Value),   // always <redacted>
}
// Value = String | I64 | F64 | Bool  (FFI-representable scalar union)
```

`BTreeMap` (not `HashMap`) guarantees stable key ordering for golden-file tests
(validation finding #4).

### 3.3 `config.rs`

```rust
pub struct Config {
    pub minimum_level: Level,
    pub log_directory: PathBuf,
    pub file_name_prefix: String,        // "logpouch"
    pub file_extension: String,          // "jsonl"
    pub format: Format,                  // Jsonl | Text
    pub max_file_size_bytes: u64,        // default 2 MiB
    pub max_files: u32,                  // default 10
    pub max_total_size_bytes: u64,       // default 20 MiB
    pub max_file_age_secs: u64,          // default 7 days
    pub rotation_policy: RotationPolicy, // Size (v1) | Time | SizeOrTime (v0.2)
    pub redaction: RedactionPolicy,
    pub compression_enabled: bool,       // rotated files → .gz (default true)
    pub mirror_to_native_console: bool,
    pub async_writer_enabled: bool,      // default true
    pub flush_interval_ms: u64,          // default 1000
    pub queue_size: usize,               // default 4096
    pub overflow_policy: OverflowPolicy, // default DropLowestLevel
    pub journal_size_bytes: usize,       // default 512 KiB
    pub breadcrumbs: Option<BreadcrumbConfig>,  // optional, off by default
    pub session_tracking_enabled: bool,
    pub crash_marker_enabled: bool,
}
impl Config { pub fn validate(&self) -> Result<(), LogPouchError>; }
```

`validate()` enforces invariants: `max_file_size_bytes > 0`,
`max_total_size_bytes >= max_file_size_bytes`,
`journal_size_bytes > HEADER_SIZE + max single record`, `queue_size > 0`.
`debug_default()` / `release_default()` constructors encode the build-aware
presets from PRD §9.

### 3.4 `redaction.rs`

```rust
pub struct RedactionPolicy {
    pub scan_message_body: bool,         // FR-RED-5 toggle
    pub private_strategy: PrivateStrategy,  // Redact | StableHash
    patterns: Vec<CompiledRedactor>,     // compiled once
}
impl RedactionPolicy {
    pub fn mobile_safe() -> Self;        // FR-RED-1 pattern set
    pub fn none() -> Self;
    pub fn redact_event(&self, ev: &mut LogEvent);   // mutates in place
    pub fn redact_for_console(&self, ev: &LogEvent) -> RedactedView;
}
```

- **Value tags** (cheap, always on): `Public` passes through; `Private` →
  `<redacted>` or `hash(salt, value)` (HMAC-SHA256 truncated, stable per install);
  `Secret` → always `<redacted>`.
- **Regex body scan** (the expensive part): runs on `message`, `error.message`,
  `error.stack`, and string-typed `public` values only — `private`/`secret` are
  already resolved. Compiled patterns shared via the policy. Toggleable per
  FR-RED-5.
- **`mobile_safe` pattern set** (FR-RED-1): email, E.164 phone, `Bearer <token>`,
  `Basic <b64>`, JWT (`eyJ...\.eyJ...\.`), URL query string values, Luhn-shaped
  card numbers, and key-based redaction for `password|access_token|refresh_token|
  api_key|authorization|set-cookie|cookie` keys.

Redaction runs **in the core on the writer thread** (FR-RED-4) so file and console
sinks see consistent results and the format can never leak around it.

### 3.5 `formatter.rs`

```rust
pub trait Formatter { fn format(&self, ev: &LogEvent, out: &mut Vec<u8>); }
pub struct JsonlFormatter;   // default
pub struct TextFormatter;
```

JSONL is emitted from a fixed-order serialization (a struct, not ad-hoc map
writes) so field order is stable for golden tests. Field order:
`ts, level, platform, tag, message, session_id, thread, source, error, metadata,
app_version, build_number, device_id_hash, user_id_hash`. Required fields always
present: `ts, level, message, platform, session_id` (FR-ROT-1).

### 3.6 `journal.rs` (durable staging — adapted from cm-logger)

Memory-mapped append buffer that survives process crash without per-line fsync
(FR-DUR-1/2). Layout:

```
[ 24-byte header ][ record ][ record ] ...
header  = MAGIC "LPJ1"(4) | version(2) | reserved(2) | write_offset(8) | reserved(8)
record  = len(u32) | ts_day(u32) | payload(len) | '\n'(1) | crc32(u32)
```

```rust
pub fn write_header(buf: &mut [u8]);
pub fn read_write_offset(buf: &[u8]) -> u64;
pub fn set_write_offset(buf: &mut [u8], off: u64);
pub fn validate_header(buf: &[u8]) -> bool;
pub fn append_record(buf: &mut [u8], off: usize, ts_day: u32, payload: &[u8]) -> usize;
pub fn recover_records(buf: &[u8], write_offset: u64) -> Vec<(u32, Vec<u8>)>;
```

- **Recovery stops at the first CRC mismatch** (a torn final write), so a crash
  mid-append cannot corrupt earlier records.
- The writer appends to the journal, then drains to the active `.jsonl` and
  `fsync`s, then resets `write_offset` to 0, then `msync`s the journal. The reset
  happens **only after** the file fsync, so a crash between drain and reset
  re-appends already-persisted records — at-least-once, never-lost.
- Oversized single records are truncated with a `[TRUNCATED]` suffix rather than
  dropped (preserves the journal invariant).

**Improvement over cm-logger:** all journal ops return `Result`; no `unwrap` on
slice conversions; header validation failure reinitializes rather than panics.

### 3.7 `rotation.rs` & `retention.rs`

```rust
pub fn should_rotate(active_size: u64, max_file_size: u64,
                     now_day: u32, segment_day: u32, policy: RotationPolicy) -> bool;

pub fn enforce_retention(dir: &Path, cfg: &Config, active: &str,
                         meta: &mut LogMeta, now_day: u32) -> Result<(), LogPouchError>;
```

- **Rotation (v1 = size-based):** when `active_size + next_record > max_file_size`,
  flush + close, rename active → timestamped immutable file, compress it to `.gz`
  if enabled, open a fresh active file.
- **Retention — two-phase, oldest-first, active never touched** (from cm-logger):
  1. **Age:** delete files older than `max_file_age_secs` (date parsed from name).
  2. **Count / total bytes:** delete oldest until under `max_files` and
     `max_total_size_bytes`, preferring already-compressed `.gz` first.
- **Naming:** active = `logpouch-active.jsonl`; rotated =
  `logpouch-<ISO8601-with-dashes>-<NNN>.jsonl[.gz]`, lexically sortable by time.

### 3.8 `writer.rs` (the engine — adapted from spdlog async model)

```rust
enum Command { Log(LogEvent), Flush(ack), Terminate(ack) }

pub struct Writer {        // owns the background thread
    queue: BoundedQueue<Command>,   // mpmc, condvar-based (spdlog mpmc_blocking_q)
    handle: JoinHandle<()>,
}
impl Writer {
    pub fn start(cfg: Config) -> Result<Self, LogPouchError>;  // startup reconcile, spawn thread
    pub fn log(&self, ev: LogEvent);          // non-blocking enqueue + overflow policy
    pub fn flush(&self) -> Result<(), _>;     // post Flush, await ack
    pub fn shutdown(self) -> Result<(), _>;   // post Terminate, drain, join
    pub fn status(&self) -> Status;
}
```

Worker loop (mirrors spdlog `dequeue_for`):

```
loop {
    match queue.dequeue_for(flush_interval_ms) {
        Some(Log(ev))   => { process(ev); if ev.level >= Error { flush_now(); } }
        Some(Flush(a))  => { flush_now(); a.signal(); }
        Some(Terminate(a)) => { drain_all(); flush_now(); a.signal(); break; }
        None /*timeout*/ => { flush_now(); }   // periodic flush
    }
}
```

**Overflow policies** (spdlog-derived, FR-THR-2), applied on enqueue when the queue
is full:

| Policy | Behavior |
| --- | --- |
| `Block` | caller waits for room (only if explicitly chosen) |
| `DropNewest` | discard the incoming event |
| `DropOldest` | overrun the oldest queued event |
| `DropLowestLevel` *(default)* | discard the lowest-severity queued event; if none lower, drop newest |

Each drop increments a counter surfaced via `status().dropped_log_count`
(spdlog's `overrun_counter`/`discard_counter` pattern).

### 3.9 `sink.rs` (spdlog sink abstraction)

```rust
pub trait Sink: Send {
    fn write(&mut self, ev: &LogEvent, redacted: &RedactedView, formatted: &[u8]);
    fn flush(&mut self);
}
pub struct FileSink { /* journal + active file + rotation + retention */ }
pub struct ConsoleSink { callback: Box<dyn Fn(Level, &str, &str) + Send> }
```

The writer fans each processed event out to its sinks. v1 ships `FileSink` (always)
and `ConsoleSink` (optional, mirrors to Logcat/OSLog via a wrapper-provided
callback — the core never links platform logging APIs directly). Future sinks
(callback/upload) slot in without touching the writer. The console callback is the
**only** platform code the core depends on, injected at `start()`.

### 3.10 `session.rs` & crash marker

On `start()`: generate `session_id` (ULID-style, monotonic), write
`session-current.json` (`{session_id, started_at, platform, app_version,
build_number, logpouch_version}`). On clean `shutdown()`: move current → `last`.
On next `start()`: if `session-current.json` still exists, the previous run did not
close cleanly → mark `possibly_crashed`, then rotate it to `last`. (FR-DUR-5.)

### 3.11 `bundle.rs`

```rust
pub fn create_bundle(cfg: &Config, opts: BundleOptions,
                     meta: BundleMetadata) -> Result<PathBuf, LogPouchError>;
```

Steps (FR-BUN-1/2/3): flush writer → **copy** (never move) active file → collect
rotated files → optional final redaction pass → write `metadata/{app,device,
session,logpouch}.json` → compute per-file SHA-256 → write `manifest.json` →
zip → return path. Heavy work; the wrapper calls this off the main thread.

### 3.12 `error.rs` & `status.rs`

```rust
#[derive(thiserror::Error, Debug)]
pub enum LogPouchError { Io(..), DirUnavailable(..), Config(..),
                         RotationFailed(..), BundleFailed(..), NotConfigured }
pub struct Status { enabled: bool, current_file_path: String, current_file_size: u64,
                    rotated_file_count: u32, queue_depth: usize,
                    dropped_log_count: u64, last_error: Option<String> }
```

All public FFI calls map errors to an FFI-safe enum; the last error is also latched
into `Status.last_error` so a never-throwing path (logging) still surfaces problems
(FR-THR-3, FR-CTL-2).

---

## 4. FFI layer

**Choice: UniFFI** for v0.1 (generates Kotlin + Swift from `logpouch.udl`),
keeping a single source of truth. The generated bindings are wrapped, never
public (validation: §32 of spec).

- **Panic safety (validation finding #1):** the FFI cdylib is built with
  `panic = "unwind"`; UniFFI wraps every exported call in `catch_unwind`, turning
  any escaped panic into an internal error instead of aborting the app. This
  resolves the spec's `panic=abort` vs "never crash" contradiction (PRD R1).
- **No async across FFI (finding #3):** exported functions are synchronous and
  fast (`log` = enqueue). `flush` / `createSupportBundle` are blocking; the Swift
  `async` / Kotlin `suspend` wrappers run them on a background
  dispatcher/`Dispatchers.IO`.
- **JNA note (PRD R2):** UniFFI's Kotlin runtime uses JNA. Accepted for v0.1;
  cm-logger demonstrates a hand-written direct-JNI path (`Java_..._nativeWrite`)
  as the v0.2 size/startup optimization if needed.

Exported FFI surface (conceptual `.udl`):

```
namespace logpouch {
  void configure(Config config, ConsoleCallback? console);
  void log(LogEvent event);
  void set_minimum_level(Level level);
  [Throws=LogPouchError] void flush();
  [Throws=LogPouchError] string create_support_bundle(BundleOptions o, BundleMetadata m);
  [Throws=LogPouchError] void delete_all_logs();
  Status status();
  void shutdown();
}
callback interface ConsoleCallback { void write(Level level, string tag, string message); };
```

---

## 5. Android binding & packaging

- **API (`LogPouch.kt`):** static `v/d/i/w/e(tag, msg[, throwable])`,
  `logger(tag): Logger`, `configure(context, config)`, `flush()`, `shutdown()`,
  `createSupportBundle(...)`, `deleteAllLogs()`, `disable()`,
  `setMinimumLevel(level)`, `status()`. `LogValue.public/private/secret(...)`.
- **Level gate in Kotlin** before any FFI call (FR-LOG-6).
- **Paths:** default `context.filesDir/logpouch/`; alternatives `cacheDir`,
  `noBackupFilesDir`, custom. Resolved in the wrapper, passed to core as a path.
- **Console sink:** wrapper supplies a `ConsoleCallback` that calls
  `android.util.Log.{d,i,w,e}` (FR-MIR-1/3).
- **Lifecycle:** register a `ProcessLifecycleOwner`/`ActivityLifecycleCallbacks`
  hook to `flush()` on background.
- **Packaging:** AAR with `jniLibs/<abi>/liblogpouch.so` for `arm64-v8a`,
  `x86_64`, optional `armeabi-v7a`. Ship `consumer-rules.pro` so R8/ProGuard keeps
  JNI entry points. Publish to Maven Central as `io.logpouch:logpouch-android`.
- **Java compatibility:** `@JvmStatic`, `@JvmOverloads`, no Kotlin-only types on
  the public boundary.

### 5.1 Drop-in `android.util.Log` shim (FR-MIG-1)

A class named **`io.logpouch.Log`** mirrors `android.util.Log` exactly so migration
is a find-and-replace of the import only:

```kotlin
package io.logpouch

object Log {
    const val VERBOSE = 2; const val DEBUG = 3; const val INFO = 4
    const val WARN = 5; const val ERROR = 6; const val ASSERT = 7

    @JvmStatic fun v(tag: String, msg: String): Int = emit(LogLevel.Trace, tag, msg, null)
    @JvmStatic fun v(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.Trace, tag, msg, tr)
    @JvmStatic fun d(tag: String, msg: String): Int = emit(LogLevel.Debug, tag, msg, null)
    @JvmStatic fun d(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.Debug, tag, msg, tr)
    @JvmStatic fun i(tag: String, msg: String): Int = emit(LogLevel.Info, tag, msg, null)
    @JvmStatic fun i(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.Info, tag, msg, tr)
    @JvmStatic fun w(tag: String, msg: String): Int = emit(LogLevel.Warning, tag, msg, null)
    @JvmStatic fun w(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.Warning, tag, msg, tr)
    @JvmStatic fun w(tag: String, tr: Throwable?): Int = emit(LogLevel.Warning, tag, "", tr)
    @JvmStatic fun e(tag: String, msg: String): Int = emit(LogLevel.Error, tag, msg, null)
    @JvmStatic fun e(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.Error, tag, msg, tr)
    @JvmStatic fun wtf(tag: String, msg: String): Int = emit(LogLevel.Fault, tag, msg, null)
    @JvmStatic fun wtf(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.Fault, tag, msg, tr)
    @JvmStatic fun println(priority: Int, tag: String, msg: String): Int =
        emit(levelFromPriority(priority), tag, msg, null)

    private fun emit(level: LogLevel, tag: String, msg: String, tr: Throwable?): Int {
        if (!level.enabled(LogPouch.minimumLevel)) return 0   // FR-LOG-6 gate
        LogPouch.log(level, tag, msg, throwable = tr)
        return msg.length
    }
}
```

Notes: matches the real API's `Int` return (callers almost always ignore it);
`isLoggable(tag, level)` is provided for completeness. Because the class is
`io.logpouch.Log`, `import android.util.Log` → `import io.logpouch.Log` is the
entire migration. The shim is a thin forwarder over the branded `LogPouch` API
(FR-MIG-5).

## 6. iOS binding & packaging

- **API (`LogPouch.swift`):** `logger(category:) -> Logger`, global
  `debug/info/warning/error(_, error:)`, `configure(_:)`, `try await flush()`,
  `try await createSupportBundle(...) -> URL`, `try await deleteAllLogs()`,
  `shutdown()`, `disable()`, `setMinimumLevel(_:)`, `status()`.
  `LogValue.public/private/secret(...)`.
- **Async surface** wraps blocking FFI on a background queue / `Task.detached`.
- **Paths:** default `Library/Application Support/LogPouch/`; alternatives
  `Caches`, `Documents`, custom.
- **Console sink:** `ConsoleCallback` maps to
  `os.Logger(subsystem: bundleId, category:)`.
- **Packaging:** Rust core → static libs for `arm64` (device), `arm64`+`x86_64`
  (sim, `lipo`'d), assembled into `LogPouchCore.xcframework` with the UniFFI
  modulemap/header. `Package.swift` exposes a Swift target depending on a
  `binaryTarget` (local path in-repo; remote zip + checksum for releases).
  CocoaPods podspec optional (v0.2).

### 6.1 Drop-in `os.Logger` shim (FR-MIG-2/3/4)

LogPouch exports a `Logger` type API-compatible with Apple's `os.Logger`, so
`import os` → `import LogPouch` is the only migration edit:

```swift
public struct Logger {
    private let category: String
    public init(subsystem: String = Bundle.main.bundleIdentifier ?? "app",
                category: String) { self.category = category /* subsystem → OSLog mirror */ }

    public func trace(_ m: LogPouchMessage)    { emit(.trace,   m) }
    public func debug(_ m: LogPouchMessage)    { emit(.debug,   m) }
    public func info(_ m: LogPouchMessage)     { emit(.info,    m) }
    public func notice(_ m: LogPouchMessage)   { emit(.notice,  m) }
    public func warning(_ m: LogPouchMessage)  { emit(.warning, m) }
    public func error(_ m: LogPouchMessage)    { emit(.error,   m) }
    public func critical(_ m: LogPouchMessage) { emit(.critical,m) }
    public func fault(_ m: LogPouchMessage)    { emit(.fault,   m) }
    public func log(level: OSLogType = .default, _ m: LogPouchMessage) { /* map */ }

    private func emit(_ level: LogLevel, _ m: LogPouchMessage) {
        guard level.enabled(LogPouch.minimumLevel) else { return }   // FR-LOG-6 gate
        LogPouch.log(level, category, m.redactedMessage, metadata: m.fields)
    }
}
```

**`LogPouchMessage` — the privacy-aware interpolation type (FR-MIG-3).** It conforms
to `ExpressibleByStringInterpolation`, replicating `os.Logger`'s
`"\(value, privacy: .private)"` syntax and routing each interpolation segment into
LogPouch redaction:

```swift
public struct LogPouchMessage: ExpressibleByStringInterpolation {
    public struct StringInterpolation: StringInterpolationProtocol {
        // appendInterpolation(_:privacy:) for String/Int/Double/Bool,
        // mapping .public → public, .private → private, .sensitive → secret.
    }
    var redactedMessage: String          // assembled, with redacted segments
    var fields: [String: LogValue]       // structured capture of interpolated values
}
```

This means a migrated call like
`logger.info("user \(email, privacy: .private) checked out")` not only compiles
unchanged — it now feeds LogPouch's redaction engine automatically, turning the
compatibility shim into a feature.

**`NSLog`/`print` shims (FR-MIG-4):** provide `LogPouch.nslog(_:)` and a
`logPrint(_:)` global as lightweight forwarders for older codebases (we do not
shadow Foundation's global `NSLog`, to avoid symbol ambiguity).

**Documented limitation (FR-MIG-6):** plain strings and `privacy:` specifiers are
covered; C-style `OSLogMessage` format specifiers (e.g. `%{public}d`) may need a
small per-site edit.

---

## 7. Data formats

### 7.1 JSONL log line (default)

```json
{"ts":"2026-06-25T19:41:12.381Z","level":"info","platform":"android","tag":"Checkout","message":"Payment submitted","session_id":"01JZ...","thread":"main","metadata":{"cartId":"<redacted>","itemCount":3}}
```

Required: `ts, level, message, platform, session_id`. Optional per event:
`tag, thread, source{file,line,function}, error{type,message,stack}, metadata,
app_version, build_number, device_id_hash, user_id_hash`. No raw user identifiers
by default.

### 7.2 Plain text (opt-in)

```
2026-06-25T19:41:12.381Z INFO [Checkout] Payment submitted cartId=<redacted> itemCount=3
```

### 7.3 Support bundle

```
logpouch-support-2026-06-25T19-41-12Z.zip
├── manifest.json          # schema_version, created_at, platform, version, app{}, files[]{path,sha256}, redaction{policy,applied}
├── logs/
│   ├── logpouch-active-copy.jsonl
│   └── logpouch-<ts>-NNN.jsonl[.gz]
└── metadata/{app,device,session,logpouch}.json
```

### 7.4 Session files

`session-current.json` / `session-last.json` (see §3.10). `last` may carry
`"crash_suspected": true`.

---

## 8. Threading & failure model

- **Caller threads** only enqueue (a move into the bounded queue) — no I/O, no
  locks held across syscalls (FR-THR-1).
- **One writer thread** per process owns the journal, active file, sinks, rotation,
  and retention — so file state needs no cross-thread locking beyond the queue.
- **Failure handling (FR-THR-3):** every I/O result is checked; on disk-full /
  permission / rename failure the writer latches `last_error`, drops the event if
  necessary, and continues. Corrupted journal header → reinitialize. Corrupted
  active file → rotate it aside and open fresh. Invalid config → rejected at
  `configure()` with a returned error; logging stays disabled. **Nothing in this
  path can panic or block the app.**

---

## 9. Testing strategy

### Rust core (host-native, no device)
- **rotation:** size triggers, boundary (`size + record == max`), naming order.
- **retention:** age eviction, count cap, total-bytes cap, `.gz`-first, active
  never deleted (port cm-logger's `enforce_storage` tests).
- **journal:** write/recover round-trip; **stop-at-corrupt-CRC**; partial trailing
  record; crash-between-drain-and-reset → at-least-once.
- **redaction:** each `mobile_safe` pattern; value-tag matrix
  (public/private/secret × file/console); message-body toggle; hash stability.
- **formatter:** deterministic field order; escaping; **golden files**.
- **writer/queue:** each overflow policy; drop counters; flush ack; terminate
  drains.
- **config:** validation rejects bad invariants.
- **concurrency:** N producer threads → single writer, no loss under `Block`, no
  corruption.
- **bundle:** manifest golden file; SHA-256 correctness; copy-not-move of active.

### Golden-file tests
JSONL output, bundle `manifest.json`, redaction output, rotation naming — guarding
the schema commitment (PRD R6).

### Android (instrumentation)
config + path resolution; Logcat mirror smoke; rotation on device; bundle creation;
Java-API compatibility; R8/ProGuard release build keeps JNI symbols.

### iOS (XCTest)
config + path resolution; OSLog mirror smoke; rotation; bundle; Swift-concurrency
flush/bundle; device + simulator.

---

## 10. Build, CI & release

**CI jobs:** `rust-test`, `rust-clippy` (with the no-unwrap/panic denies),
`rust-format`, `android-build`, `android-test`, `ios-build`, `ios-test`,
`build-xcframework`, `generate-bindings`, `package-check`, `docs-check`.
**Matrix:** Linux runner for Rust + Android; macOS runner for iOS + XCFramework.

**Release (`scripts/release.sh`):** run all tests → build AAR + XCFramework →
generate SwiftPM artifacts (+ checksum) → changelog → tag `vX.Y.Z` → publish Maven
Central → GitHub release → (optional) CocoaPods. One synchronized version across
all deliverables.

---

## 11. Decision log (validation findings, resolved)

| # | Finding | Decision |
| --- | --- | --- |
| 1 | `panic=abort` vs never-crash | `panic="unwind"` + `catch_unwind` at FFI; clippy denies `unwrap/expect/panic` in core. |
| 2 | UniFFI ↔ JNA dependency | Accept for v0.1; direct-JNI (cm-logger style) as v0.2 option. |
| 3 | Async runtime across FFI | Core synchronous; async lives in Swift/Kotlin wrappers via bg dispatch. |
| 4 | Golden-test determinism | `BTreeMap` metadata + struct-ordered serialization. |
| 5 | Redaction cost/placement | Core writer thread; value-tags always on; regex body scan toggleable. |
| 6 | Flush interval vs crash loss | mmap journal makes pre-crash logs recoverable; error+ expedites flush. |
| 7 | `regex`/`zip`/`sha2` binary size | Tracked metric; `regex-lite`/curated matchers if over budget. |
| 8 | Rotation crash recovery | Startup reconciliation rebuilds segment list from disk; journal replay. |
| 9 | Format default | JSONL default (redaction/bundle/multiline wins); text opt-in; logfmt rejected. |
| 10 | Console mirroring shape | Modeled as a `Sink` + injected callback, not a hard-coded bool. |

## 12. Provenance of adopted ideas

| Idea | Source | Module |
| --- | --- | --- |
| mmap journal + CRC32 records, recover-stop-at-corrupt | cm-logger | `journal.rs` |
| Startup reconciliation, rebuild-from-disk | cm-logger | `writer.rs` |
| Two-phase retention, `.gz`-first, civil-date naming | cm-logger | `retention.rs` |
| Compress-on-rotation; `[TRUNCATED]` marker | cm-logger | `rotation.rs`/`journal.rs` |
| Sink abstraction & multi-sink fan-out | spdlog | `sink.rs` |
| MPMC blocking queue + `dequeue_for(timeout)` = flush loop | spdlog | `writer.rs` |
| Overflow policies + drop/overrun counters | spdlog | `writer.rs`/`status.rs` |
| Graceful `terminate` message, drain-then-join | spdlog | `writer.rs` |
| Backtracer breadcrumb ring buffer (optional, v0.2) | spdlog | `writer.rs` |
| Dup-filter "skipped N duplicates" (optional, v0.2) | spdlog | `sink.rs` |
| Level-gate-before-work lazy evaluation | spdlog | Kotlin/Swift wrappers |
