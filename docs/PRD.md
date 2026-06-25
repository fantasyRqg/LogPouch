# LogPouch — Product Requirements Document

**Version:** 0.1 (draft)
**Status:** Proposed
**Last updated:** 2026-06-25
**Owner:** ranqingguo318@gmail.com
**Companion doc:** [`TECHNICAL_DESIGN.md`](./TECHNICAL_DESIGN.md)

---

## 1. Summary

LogPouch is a production-safe logging and diagnostics SDK for Android and iOS. It
stores app-owned, rotated log files locally through a shared Rust core, redacts
sensitive data by default, mirrors logs to the native system console
(Logcat / OSLog), and generates a single-call **support bundle** that a user or
support team can export to debug real production issues.

> **Native API outside, shared correctness inside.**

The guiding principle: LogPouch is *a mobile SDK with a Rust engine inside*, not
*a Rust library with mobile bindings*. Kotlin and Swift developers should never
see, configure, or build the Rust toolchain.

---

## 2. Problem statement

> "A user reports a bug in production, but we cannot reproduce it. We need a safe
> diagnostic log bundle from the device."

Mobile teams today face a gap:

- **Logcat/OSLog are ephemeral.** They are not reliably retrievable from a user's
  device after the fact, and are not app-owned.
- **Ad-hoc file logging is unsafe.** Hand-rolled file loggers leak PII, never
  rotate, fill the disk, block the UI thread, or corrupt on crash.
- **Crash reporters capture the crash, not the lead-up.** Teams need the
  *breadcrumbs* around an incident, redacted and exportable, without standing up
  a backend.

LogPouch closes that gap with a small, safe, native-feeling SDK on both platforms.

---

## 3. Goals

1. Give mobile apps reliable, app-owned local file logs.
2. Treat Android and iOS as equal first-class targets.
3. Provide APIs that feel idiomatic on each platform (Android ≈ `android.util.Log`;
   iOS ≈ Apple `Logger`).
4. Automatic log rotation and retention with hard storage ceilings.
5. Safe-by-default logging through structured redaction.
6. One-call diagnostic **support bundle** export (and developer-provided upload).
7. Never block the UI thread; never crash the host app because of logging.
8. Survive a crash with the logs that led up to it intact.
9. Work for production apps, SDK vendors, and enterprise/regulated teams.

## 4. Non-goals (v1)

LogPouch v1 is deliberately *local mobile diagnostics* only. Explicitly **out of
scope**:

- Cloud log dashboard or hosted backend
- Real-time remote log streaming
- Crash-reporting replacement (LogPouch provides logs *around* a crash, it is not
  a crash reporter)
- Analytics / event tracking
- Full OpenTelemetry implementation
- Complex query engine
- Logcat/syslog replacement
- React Native / Flutter / Unity wrappers

LogPouch *integrates with* crash reporters and upload endpoints; it does not
replace them.

---

## 5. Target users

| Segment | Primary need |
| --- | --- |
| Mobile app developers | Reliable local logs they can pull from a real device |
| Mobile SDK vendors | Diagnostics that don't pollute the host app's console |
| B2B / enterprise mobile teams | Privacy-safe, policy-controlled diagnostics |
| Offline-first / field-service apps | Durable logs with no network dependency |
| Fintech / healthcare / logistics | Redaction and retention as compliance levers |
| IoT companion app developers | Bounded on-device log storage |

### Personas & jobs-to-be-done

- **Maya, senior Android dev at a fintech.** "When support escalates a ticket, I
  want a one-tap 'export diagnostics' that produces a redacted bundle I can attach
  — without shipping raw PII off the device."
- **Diego, iOS SDK vendor.** "My SDK needs its own durable logs that don't spam the
  host app's OSLog and that I can ask integrators to export when they file a bug."
- **Priya, platform lead.** "I need a hard guarantee that logging can't fill the
  disk, can't block the main thread, and can't crash the app."

---

## 6. Product principles

1. **Safe by default.** Redaction on in release templates; no raw identifiers; no
   world-readable files; app-private storage only.
2. **Native ergonomics.** The public API is hand-designed per platform. Generated
   FFI bindings are never the public surface.
3. **Never the cause of an outage.** Any logging failure degrades gracefully (drop
   a log, record an internal error) — it never crashes or blocks the app.
4. **Diagnostics-first.** Every feature is justified by "does this help debug a
   real user issue?"
5. **One version, one schema.** A single version number and a stable, documented
   log + bundle schema across all deliverables.

---

## 7. Functional requirements

Requirements use **MUST / SHOULD / MAY** (RFC 2119). IDs are referenced by the
technical design and test plan.

### 7.1 Logging API

- **FR-LOG-1 (MUST)** Provide level-specific calls on both platforms across eight
  levels: `trace, debug, info, notice, warning, error, critical, fault`.
- **FR-LOG-2 (MUST)** Android MUST offer tag-based static calls
  (`LogPouch.i(tag, msg)`) and instance loggers (`LogPouch.logger(tag)`), feeling
  like `android.util.Log`.
- **FR-LOG-3 (MUST)** iOS MUST offer category loggers
  (`LogPouch.logger(category:)`) and simple global calls, feeling like Apple
  `Logger`.
- **FR-LOG-4 (MUST)** Support structured metadata as key → tagged value, with
  privacy tags `public` / `private` / `secret` (see §7.4).
- **FR-LOG-5 (MUST)** Support attaching an error/throwable, captured as structured
  `{type, message, stack}`.
- **FR-LOG-6 (MUST)** A disabled-level log call MUST be near-zero cost (gated
  before any allocation or FFI crossing).
- **FR-LOG-7 (SHOULD)** Provide `LogPouchConfig.debugDefault()` /
  `releaseDefault()` build-aware presets.

### 7.2 Storage, rotation & retention

- **FR-ROT-1 (MUST)** Default format is **JSON Lines** (one JSON object per line);
  plain text is a supported opt-in format.
- **FR-ROT-2 (MUST)** Size-based rotation: when the active file exceeds
  `maxFileSizeBytes`, close and rotate it; open a new active file.
- **FR-ROT-3 (MUST)** Retention MUST enforce, in order: max age → max file count →
  max total bytes, deleting oldest first and **never** the active file.
- **FR-ROT-4 (MUST)** Rotated files are immutable and named to sort
  chronologically.
- **FR-ROT-5 (SHOULD)** Rotated files SHOULD be gzip-compressed; the active file is
  never compressed.
- **FR-ROT-6 (MUST)** Logs MUST be written only to app-private storage by default
  (Android `filesDir/logpouch/`, iOS `Application Support/LogPouch/`); no storage
  permission required.
- **FR-ROT-7 (MAY)** Time-based and size-or-time rotation MAY ship in v0.2.

### 7.3 Durability & crash safety

- **FR-DUR-1 (MUST)** Logging MUST NOT fsync on every call in normal operation.
- **FR-DUR-2 (MUST)** Logs written before an app crash MUST be recoverable on the
  next launch (durable staging layer; see technical design §journal).
- **FR-DUR-3 (MUST)** `error` / `critical` / `fault` events SHOULD trigger an
  expedited flush so the highest-severity logs are persisted promptly.
- **FR-DUR-4 (MUST)** On startup, LogPouch MUST reconcile on-disk state
  (recover staged records, re-enumerate segments, enforce retention) without
  trusting potentially stale metadata.
- **FR-DUR-5 (SHOULD)** Maintain per-launch session metadata and a crash marker; if
  the previous session did not close cleanly, mark it `possibly_crashed`.

### 7.4 Redaction (headline feature)

- **FR-RED-1 (MUST)** Provide a built-in `mobileSafe` redactor covering: email,
  phone, bearer tokens, basic-auth headers, JWTs, URL query params, credit-card-like
  numbers, `access_token`/`refresh_token`/`password`/`api_key` fields,
  authorization headers, session cookies.
- **FR-RED-2 (MUST)** Metadata values carry a privacy tag with this behavior:

  | Tag | Stored in file | Native console |
  | --- | --- | --- |
  | `public` | raw | raw |
  | `private` | `<redacted>` (or stable hash if configured) | `<redacted>` |
  | `secret` | always `<redacted>` | always `<redacted>` |

- **FR-RED-3 (MUST)** Redaction MUST also apply to free-text messages and error
  messages/stacks.
- **FR-RED-4 (MUST)** Redaction MUST run in the Rust core (not the platform
  wrapper) so behavior is identical across platforms and cannot be bypassed by the
  format.
- **FR-RED-5 (SHOULD)** Message-body regex scanning SHOULD be toggleable for
  high-throughput apps that rely on value tagging alone (value-tag redaction stays
  always-on).
- **FR-RED-6 (MAY)** Custom developer-supplied redactors MAY ship in v0.2.

### 7.5 Native console mirroring

- **FR-MIR-1 (MUST)** Optionally mirror each event to Logcat (Android) / OSLog
  (iOS) as an *additional sink*; file logs remain app-owned regardless.
- **FR-MIR-2 (SHOULD)** Mirroring defaults on in debug builds, configurable in
  release.
- **FR-MIR-3 (MUST)** Console mirror MUST honor redaction rules (private/secret
  redacted).

### 7.6 Support bundles

- **FR-BUN-1 (MUST)** `createSupportBundle(...)` MUST produce a single compressed
  archive containing a `manifest.json`, the (copied, not moved) active log, rotated
  logs, and metadata (`app`, `device`, `session`, `logpouch`).
- **FR-BUN-2 (MUST)** Bundle creation MUST flush pending logs, copy (never move)
  the active file, apply a final redaction pass if configured, compress, and return
  a local file path/URL.
- **FR-BUN-3 (MUST)** The manifest MUST include a schema version, creation time,
  platform, app metadata, per-file SHA-256, and the redaction policy applied.
- **FR-BUN-4 (MUST)** Bundle generation MUST NOT block the UI thread (async/suspend
  on the wrapper).
- **FR-BUN-5 (MUST)** Bundles are app-private until the developer explicitly shares
  or uploads them.
- **FR-BUN-6 (SHOULD)** Provide a developer-supplied uploader hook; LogPouch does
  not embed a backend or HTTP client in v1.

### 7.7 Lifecycle, control & privacy

- **FR-CTL-1 (MUST)** `flush()`, `shutdown()` (drains queue), `disable()`,
  `setMinimumLevel(...)`, and `deleteAllLogs()` MUST be provided on both platforms.
- **FR-CTL-2 (MUST)** `status()` MUST report: `enabled`, `current_file_path`,
  `current_file_size`, `rotated_file_count`, `queue_depth`, `dropped_log_count`,
  `last_error`.
- **FR-CTL-3 (MUST)** Documentation MUST cover what is recorded, where, rotation,
  redaction, how to disable sensitive fields, and how to delete logs / create a
  privacy-safe bundle.

### 7.8 Threading & failure behavior

- **FR-THR-1 (MUST)** Log calls enqueue and return; all file I/O happens off the
  caller's thread.
- **FR-THR-2 (MUST)** A bounded queue with a configurable overflow policy
  (`block` / `drop_newest` / `drop_oldest` / `drop_lowest_level`; default
  `drop_lowest_level`) MUST prevent unbounded memory growth.
- **FR-THR-3 (MUST)** LogPouch MUST survive — without crashing the host app — disk
  full, directory unavailable, permission errors, rename failures, corrupted active
  file, queue overflow, and invalid config; it records the condition in
  `status().last_error` and continues.

### 7.9 Drop-in migration compatibility

The dominant adoption cost for a logging SDK is editing thousands of existing call
sites. LogPouch MUST make switching an **import change**, not a rewrite.

- **FR-MIG-1 (MUST)** Android MUST provide a class `io.logpouch.Log` whose static
  methods match `android.util.Log` *exactly* (`v/d/i/w/e/wtf/println`, the
  `(tag, msg)`, `(tag, msg, throwable)`, `(tag, throwable)` overloads, and `int`
  return type). Migrating an existing codebase MUST require only replacing
  `import android.util.Log` with `import io.logpouch.Log` — call sites compile and
  run unchanged, now routed through LogPouch (and still mirrored to Logcat if
  enabled).
- **FR-MIG-2 (MUST)** iOS MUST provide a `Logger` type drop-in compatible with
  Apple's `os.Logger`: same `init(subsystem:category:)` and method names
  (`trace/debug/info/notice/warning/error/critical/fault/log`). Migrating MUST
  require only replacing `import os` with `import LogPouch`.
- **FR-MIG-3 (SHOULD)** The iOS `Logger` message argument SHOULD accept
  `os.Logger`-style string interpolation including the `privacy:` specifier
  (`"\(value, privacy: .private)"`), mapping `.private`/`.sensitive` →
  LogPouch `private`/`secret` redaction and `.public` → `public`. This makes the
  compatibility shim also drive redaction.
- **FR-MIG-4 (SHOULD)** Provide lightweight `NSLog`/`print`-style global shims for
  older iOS codebases.
- **FR-MIG-5 (MUST)** The drop-in shims are a thin layer *over* the branded
  `LogPouch` / `Logger` API, which remains the recommended surface for new code.
- **FR-MIG-6 (MUST)** Limitations MUST be documented: the iOS shim covers plain
  strings and the `privacy:` specifier; C-style `OSLogMessage` format specifiers
  (e.g. `%{public}d`) may require a small per-site edit. Migration guides
  (`docs/migration-from-android-log.md`, `docs/migration-from-nslog-oslog.md`) MUST
  ship in v0.1.

---

## 8. Platform requirements

### Android
- Kotlin-first, Java-compatible API.
- `minSdk 23`, target latest stable.
- ABIs: `arm64-v8a` (required), `x86_64` (emulator), `armeabi-v7a` (optional).
- No external storage permission. Works under R8/ProGuard (consumer rules shipped).
- Distribution: Maven Central, `io.logpouch:logpouch-android`, AAR bundling native
  libs.

### iOS
- Swift-first; Objective-C compatibility where practical.
- `minIOS 13.0`. Arch: `arm64` device, `arm64`/`x86_64` simulator.
- No private Apple APIs. No Rust toolchain required by consumers.
- Distribution: SwiftPM first (binary `XCFramework`), CocoaPods optional later.

### Shared core
- No unwinding across the FFI boundary; logging never panics the app.
- Deterministic file behavior; FFI-safe error mapping.

---

## 9. Scope by milestone

### v0.1 (MVP) — must ship
Android SDK · iOS SDK · Rust core · JSONL logs · size-based rotation · max-files &
max-total-size retention · durable mmap-journal staging + crash recovery · async
writes · manual flush · native console mirroring · `mobileSafe` redaction ·
support-bundle creation · Android + iOS example apps · docs · CI builds.

### v0.2 — fast follow
CocoaPods · time-based rotation · custom redactors · support-bundle encryption ·
HTTP upload helper · breadcrumb ring buffer GA · dup-filter GA · richer session
lifecycle events · Obj-C / Java API polish.

### v1.0 — hardening
Stable Android & Swift APIs · frozen log + bundle schema · documented binary-size &
performance benchmarks · complete security/privacy docs · migration guides ·
full CI release automation.

> **Note on the durable journal:** the mmap-journal staging + crash recovery
> (FR-DUR-1..4) is treated as **core in v0.1**, since the "logs around a crash"
> guarantee is a primary differentiator. The breadcrumb ring buffer and dup-filter
> (borrowed from spdlog) are **optional**, defaulting off, GA in v0.2.

---

## 10. Success criteria (v0.1)

- Android dev installs from Maven Central; iOS dev installs from SwiftPM.
- Both configure logging in **under 5 minutes**, no Rust toolchain.
- Logs written to private app storage; files rotate at the size cap.
- Old logs deleted per retention; total storage never exceeds the ceiling.
- A support bundle can be created and exported.
- Logging a disabled level is effectively free; enabled logging never blocks the UI.
- A simulated crash leaves the lead-up logs recoverable on next launch.
- APIs read as idiomatic to native Android / iOS reviewers.

---

## 11. Metrics to track (published at v1.0)

Log-call overhead (enabled/disabled), throughput (events/sec), rotation time,
bundle generation time, recovery time on launch, binary-size impact per ABI,
steady-state memory, dropped-log rate under sustained load.

Target guardrails (validated by benchmark, not guessed): a disabled log call is a
single level comparison; an enabled call returns in microseconds (enqueue only);
1,000 sustained events neither crash nor grow memory unbounded.

---

## 12. Risks & open questions

| # | Risk / question | Impact | Current resolution |
| --- | --- | --- | --- |
| R1 | `panic=abort` contradicts "never crash the app" | App crash on internal bug | Compile FFI cdylib `panic="unwind"`, wrap every entry in `catch_unwind`; no `unwrap`/`expect` in core (clippy-enforced). See tech design. |
| R2 | UniFFI Kotlin bindings pull in JNA (size + startup) | Binary size, cold start | Accept for v0.1; evaluate direct-JNI (as cm-logger does) for v0.2. |
| R3 | `regex` crate binary size on mobile | APK/IPA bloat | Track binary size as a metric; consider `regex-lite`/curated matchers if over budget. |
| R4 | mmap-journal complexity & fixed buffer size | Maintenance, edge cases | Justified by crash-safety value; buffer size configurable; thorough recovery tests. |
| R5 | Redaction false-negatives (PII slips through) | Privacy incident | Value-tagging is the primary mechanism; regex is best-effort defense-in-depth, documented as such. |
| R6 | Stable log/bundle schema commitment | Breaking downstream tooling | Schema versioned from v0.1; frozen at v1.0; golden-file tests guard it. |
| Q1 | Should `private` default to redaction or stable hash? | Debuggability vs privacy | Default `<redacted>`; stable-hash opt-in via config. |
| Q2 | Per-logger sink/level overrides in v1 or v0.2? | API surface | Lean v0.2; v1 keeps a single global sink set. |

---

## 13. Licensing & naming

- **License:** Apache-2.0 (patent grant, enterprise-friendly).
- GitHub org/repo `logpouch/logpouch` · Rust crate `logpouch-core` (`logpouch_core`)
  · Android `io.logpouch:logpouch-android` · Swift module `LogPouch` · pod
  `LogPouch` · docs `logpouch.dev`.
- One synchronized version across all deliverables, starting `0.1.0`.
